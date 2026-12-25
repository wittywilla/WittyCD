// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The module's own routes (api.json). The player view calls them through the view bridge as the
//! person looking; the host checks `x-witty-auth` first, and each route checks again here.

use crate::{
    discs::Discs,
    host::{CxServer, Server},
};
use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State as St},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use base64::prelude::{BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, mpsc};
use witty::{
    Answer, Cx, Problem,
    host::{HistoryPut, Item, ItemPatch},
    module::{CommandRequest, Described, SourceAnswer, SourceRequest},
    web::{Json, Router},
};
use witty_disc_image::{
    Disc, ErrorKind, SAMPLE_BYTES, SAMPLE_RATE, Severity, Stream, Toc,
    ripsum::{TrackSums, Verdict},
};
use wittycd_lookup::{self as lookup, ATTRIBUTION, Match};

/// The module's id, which namespaces its fields on items.
pub const MODULE: &str = "wittycd";
/// The media kind of an audio CD.
pub const KIND: &str = "cd";
/// The SDUI source of matches, as the module registers it (the page calls it `wittycd.matches`).
pub const SOURCE: &str = "matches";
/// The page command the matches' rows run, as the module registers it.
pub const IDENTIFY: &str = "identify";
/// The same command as a page names it: `<module>:<name>`.
pub const IDENTIFY_OP: &str = "wittycd:identify";
/// The administrator's check of the open discs, as `witty.json` lists it.
pub const CHECK: &str = "discs";
/// How long finding an album may take, as before.
pub const LOOKUP_TIME: Duration = Duration::from_secs(45);
/// How long a scan waits for one disc's lookup.
pub const SCAN_LOOKUP_TIME: Duration = Duration::from_secs(15);
/// How long a scan goes on without asking after a lookup failed, so a server with no internet
/// doesn't wait for every disc.
pub const LOOKUP_PAUSE: Duration = Duration::from_secs(600);
/// The largest identify body.
pub const MAX_IDENTIFY_BODY: usize = 4 << 10;
/// The most sectors of CD+G one call reads: ten minutes.
pub const MAX_GRAPHICS_SECTORS: i64 = 45000;
/// Lossless streams at once. The encoder is light, but one runs per listener.
pub const STREAM_SLOTS: usize = 16;

/// What every route shares.
pub struct State {
    /// The open discs.
    pub discs: Discs,
    /// Asks MusicBrainz.
    pub lookup: lookup::Client,
    /// When a scan's lookup last failed.
    pub lookup_failed: Mutex<Option<Instant>>,
    /// Lossless streams at once.
    pub slots: Arc<Semaphore>,
    /// The module's data folder, when it has one.
    pub data: Option<PathBuf>,
    /// The plays going on, which the server counts as people's music.
    pub plays: Arc<crate::plays::Plays>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            discs: Discs::default(),
            lookup: crate::lookup_client(),
            lookup_failed: Mutex::default(),
            slots: Arc::new(Semaphore::new(STREAM_SLOTS)),
            data: witty::data(),
            plays: Arc::default(),
        }
    }
}

fn problem(status: u16, detail: impl Into<String>) -> Problem {
    let title = match status {
        400 => "The request can't be used",
        403 => "Not for this account",
        404 => "Not found",
        422 => "This disc can't be played",
        502 => "MusicBrainz didn't answer",
        503 => "Busy",
        _ => "Something went wrong",
    };
    Problem::new(status, &format!("WITTYCD{status}"), title, detail)
}

fn admin<S: Server>(s: &S) -> Result<(), Problem> {
    match s.person() {
        Some(p) if p.admin => Ok(()),
        _ => Err(problem(403, "Only an administrator can do that.")),
    }
}

/// The disc item the person asks about, if they may see it and it is an audio CD.
pub async fn cd_item<S: Server>(s: &S, id: &str) -> Result<Item, Problem> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(problem(404, "no such disc"));
    }
    let it = s.item(id).await?;
    // The host keeps a kind of its own for a claimed item ("movie"), and says which module claimed it and that
    // module's own word for it. A disc of an older scan has no word yet; WittyCD claims nothing but audio CDs.
    if it.module.as_deref() != Some(MODULE) || it.module_kind.as_deref().is_some_and(|k| k != KIND) {
        return Err(problem(404, "no such disc"));
    }
    Ok(it)
}

/// Words a failure to open an image for whoever is looking, without saying where it is.
pub fn open_error(e: &witty_disc_image::Error) -> Problem {
    match e.kind() {
        ErrorKind::NoAudio | ErrorKind::NotCd | ErrorKind::Unsupported => problem(422, e.to_string()),
        ErrorKind::Missing => problem(404, "This disc's image is no longer where it was. A scan of its library will tidy it away."),
        _ => problem(422, "This disc's image can't be read. It may be damaged."),
    }
    .fix(e.kind().code())
}

/// Opens the disc of an item, on a worker thread.
pub async fn open<S: Server>(s: &S, st: &Arc<State>, it: &Item) -> Result<Arc<Disc>, Problem> {
    let (reader, foreign, item, st2) = (s.reader(&it.id), s.foreign(&it.id), it.clone(), st.clone());
    let data = st.data.clone();
    blocking(move || st2.discs.open(&item, reader, foreign, data)).await?.map_err(|e| open_error(&e))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Problem> {
    tokio::task::spawn_blocking(f).await.map_err(|_| Problem::new(500, "WM3004", "Something went wrong", "the disc's reader stopped"))
}

// ---------------------------------------------------------------- the disc

/// One track as players use it. Positions are in sectors from the start of the disc.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackView {
    /// 1 to 99.
    pub number: i64,
    /// The track's own item, where it has one; empty for none.
    pub item_id: String,
    /// Its name.
    pub title: String,
    /// Its artist, when it isn't the album's.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub artist: String,
    /// False for a data track.
    pub audio: bool,
    /// Where index 0 starts.
    pub pregap: i64,
    /// Where index 1 starts.
    pub start: i64,
    /// Where the next track's pregap starts.
    pub end: i64,
    /// Indexes above 1.
    pub indexes: Vec<witty_disc_image::Index>,
    /// Mastered with pre-emphasis.
    pub pre_emphasis: bool,
    /// Its ISRC.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub isrc: String,
}

/// A disc for a player: `GET /cds/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CdView {
    /// The item.
    pub id: String,
    /// Its library.
    pub library_id: String,
    /// The album's name.
    pub title: String,
    /// The album's artist.
    pub artist: String,
    /// Its year; left out when it isn't known.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub year: Option<i64>,
    /// The item's poster picture id (`getPicture`, or /api/v2/pictures/<id> in an app); empty for none.
    pub poster: String,
    /// cue, toc, ccd, nrg, chd or raw.
    pub format: String,
    /// The MusicBrainz disc ID.
    pub disc_id: String,
    /// The older CDDB ID.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub cddb_id: String,
    /// The lookup string of the table of contents.
    pub toc: String,
    /// The size of the image's files.
    pub size_bytes: i64,
    /// 2 for a CD-Extra.
    pub sessions: i64,
    /// Samples of the whole-disc stream.
    pub samples: i64,
    /// How long it plays.
    pub duration_sec: f64,
    /// Where this person left the disc, in seconds into the whole-disc stream.
    pub position_sec: f64,
    /// Every track, data tracks too.
    pub tracks: Vec<TrackView>,
    /// Audio in track 1's pregap, which plays as track 0.
    pub hidden_track: bool,
    /// CD+G pictures.
    pub has_graphics: bool,
    /// dts or noise when the audio wouldn't sound like music.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub problem: String,
    /// What is worth telling.
    pub warnings: Vec<witty_disc_image::Warning>,
    /// What `cdStream` (and `cdCompressed`, for aac) can give, best first.
    pub formats: Vec<String>,
    /// The one to start with.
    pub suggested: String,
    /// "" not asked, matched, ask, unknown, failed.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub lookup: String,
    /// How many matches there were to choose from.
    #[serde(skip_serializing_if = "is_zero", default)]
    pub matches: i64,
    /// Where the names came from: musicbrainz, sheet or file.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub source: String,
    /// The MusicBrainz release in use.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub release_id: String,
    /// The release in use has a front cover, which `cdCover` gives.
    pub has_cover: bool,
    /// The credit to show with names from MusicBrainz.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub attribution: String,
    /// The disc goes in with an animation.
    pub insert_effect: bool,
    /// And with the drive's sound.
    pub insert_sound: bool,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

fn field<'a>(it: &'a Item, name: &str) -> Option<&'a Value> {
    it.fields.get(&format!("{MODULE}.{name}"))
}

fn text(it: &Item, name: &str) -> String {
    field(it, name).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// What a disc is for a player: the item's names over the disc's own.
pub fn view_of(it: &Item, d: &Arc<Disc>, aac: bool, settings: &BTreeMap<String, Value>) -> Result<CdView, Problem> {
    let toc = d.toc();
    let st = Stream::new(d.clone(), None, 1, false).map_err(|e| open_error(&e))?;
    let names: Vec<lookup::TrackName> = field(it, "tracks").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    let artist = text(it, "artist");
    let source = text(it, "source");
    let mut formats = vec!["flac".to_string(), "wav".into(), "pcm".into()];
    if aac {
        formats.push("aac".into());
    }
    let mut v = CdView {
        id: it.id.clone(),
        library_id: it.library.clone(),
        title: it.title.clone(),
        artist: artist.clone(),
        year: it.year,
        poster: it.pictures.as_ref().and_then(|p| p.poster.clone()).unwrap_or_default(),
        format: d.format.clone(),
        disc_id: toc.music_brainz_id(),
        cddb_id: toc.cddb_id(),
        toc: toc.lookup_string(),
        size_bytes: d.total_bytes(),
        sessions: d.sessions,
        samples: st.samples(),
        duration_sec: d.duration_sec(),
        position_sec: 0.0,
        tracks: vec![],
        hidden_track: d.hidden_track,
        has_graphics: d.has_graphics,
        problem: d.problem.clone(),
        warnings: d.warnings.clone(),
        formats,
        suggested: "flac".into(),
        lookup: text(it, "lookup"),
        matches: field(it, "matches").and_then(Value::as_i64).unwrap_or(0),
        attribution: if source == "musicbrainz" { ATTRIBUTION.into() } else { String::new() },
        source,
        release_id: text(it, "releaseId"),
        has_cover: field(it, "cover").and_then(Value::as_bool).unwrap_or(false),
        insert_effect: settings.get("insertEffect").and_then(Value::as_bool).unwrap_or(true),
        insert_sound: settings.get("insertSound").and_then(Value::as_bool).unwrap_or(true),
    };
    for t in &d.tracks {
        let n = names.iter().find(|n| n.number == t.number);
        let mut title = n.map(|n| n.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| t.text.title.clone());
        if title.is_empty() && !t.audio {
            title = "Data track".into();
        }
        if title.is_empty() {
            title = format!("Track {:02}", t.number);
        }
        let mut a = n.map(|n| n.artist.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| t.text.performer.clone());
        if a == artist {
            a.clear();
        }
        v.tracks.push(TrackView {
            number: t.number,
            item_id: String::new(),
            title,
            artist: a,
            audio: t.audio,
            pregap: t.pregap,
            start: t.start,
            end: t.end,
            indexes: t.indexes.clone(),
            pre_emphasis: t.pre_emphasis,
            isrc: t.isrc.clone(),
        });
    }
    Ok(v)
}

/// GET /cds/{id}
pub async fn do_get<S: Server>(s: &S, st: &Arc<State>, id: &str) -> Result<CdView, Problem> {
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let settings = s.my_settings().await.unwrap_or_default();
    let mut v = view_of(&it, &d, s.granted("transcode").await, &settings)?;
    if let Some(p) = s.person() {
        let length = v.samples as f64 / SAMPLE_RATE as f64;
        // A place at the very end is a disc that was played to it: it starts over.
        v.position_sec =
            Some(s.position(&it.id, &p.id).await).filter(|at| at.is_finite() && *at > 0.0 && *at < length - 5.0).unwrap_or(0.0);
    }
    Ok(v)
}

/// The body of `saveCdPosition`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PositionBody {
    /// Seconds into the whole-disc stream; 0 forgets the place.
    #[serde(rename = "positionSec")]
    pub position_sec: f64,
    /// The disc played to its end.
    #[serde(default)]
    pub done: Option<bool>,
}

/// PUT /cds/{id}/position: keeps where the person asking has got to. The place is kept for nobody
/// else, whatever the body says.
pub async fn do_position<S: Server>(s: &S, id: &str, b: &PositionBody) -> Result<(), Problem> {
    let person = s.person().ok_or_else(|| problem(403, "Only a person has a place on a disc."))?;
    if !b.position_sec.is_finite() || b.position_sec < 0.0 {
        return Err(problem(400, "positionSec is seconds, 0 or more"));
    }
    let it = cd_item(s, id).await?;
    if !s.granted("history.write").await {
        return Ok(());
    }
    let put = HistoryPut { person: person.id, position: Some(b.position_sec), done: b.done };
    s.save_position(&it.id, put).await
}

// ---------------------------------------------------------------- the stream

/// What `cdStream` is asked.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StreamQuery {
    /// Track numbers in the order to play (0 is the hidden track), separated by commas; the whole disc as laid out when
    /// left out.
    pub tracks: String,
    /// How many times round.
    pub loops: String,
    /// "0" turns pre-emphasis correction off.
    pub deemphasis: String,
    /// flac, wav (the default: what the app's own player gets) or pcm.
    pub format: String,
    /// The sample to start at.
    pub start: String,
}

/// A program, as asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// None: the whole disc.
    pub tracks: Option<Vec<i64>>,
    /// Times round.
    pub loops: i64,
    /// Correct pre-emphasis.
    pub deemphasis: bool,
    /// The format.
    pub format: Format,
    /// The first sample.
    pub start: i64,
}

/// What a stream is sent as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// FLAC, from `start`, with no byte ranges.
    Flac,
    /// A WAV file, with byte ranges.
    Wav,
    /// Plain little-endian samples, with byte ranges.
    Pcm,
}

impl StreamQuery {
    /// Reads the query as the old server did.
    pub fn program(&self) -> Result<Program, Problem> {
        let tracks = if self.tracks.is_empty() {
            None
        } else {
            let mut v = vec![];
            for p in self.tracks.split(',') {
                v.push(p.trim().parse::<i64>().map_err(|_| problem(400, "tracks is a list of track numbers"))?);
            }
            Some(v)
        };
        let loops = self.loops.parse().unwrap_or(1);
        let start = if self.start.is_empty() {
            0
        } else {
            match self.start.parse::<i64>() {
                Ok(n) if n >= 0 => n,
                _ => return Err(problem(400, "start is a sample number")),
            }
        };
        let format = match self.format.as_str() {
            "flac" => Format::Flac,
            // The app's own player asks with no format, and seeks with Range: WAV answers it.
            "" | "wav" => Format::Wav,
            "pcm" => Format::Pcm,
            _ => return Err(problem(400, "format is flac, wav or pcm")),
        };
        Ok(Program { tracks, loops, deemphasis: self.deemphasis != "0", format, start })
    }
}

/// A byte range asked for: `bytes=a-b`, `bytes=a-` or `bytes=-n`. `Err` when it can't be served.
pub fn range(h: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = h else { return Ok(None) };
    let Some(spec) = h.trim().strip_prefix("bytes=") else { return Ok(None) };
    if spec.contains(',') {
        return Ok(None);
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (a, b) = (a.trim(), b.trim());
    let r = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (size.saturating_sub(n), size.saturating_sub(1))
    } else {
        let a: u64 = a.parse().map_err(|_| ())?;
        let b: u64 = if b.is_empty() { size.saturating_sub(1) } else { b.parse::<u64>().map_err(|_| ())?.min(size.saturating_sub(1)) };
        (a, b)
    };
    if size == 0 || r.0 > r.1 || r.0 >= size {
        return Err(());
    }
    Ok(Some(r))
}

type Chunk = Result<Bytes, io::Error>;

/// A body made on a worker thread, a chunk at a time, that stops when nobody reads it.
fn produced(f: impl FnOnce(mpsc::Sender<Chunk>) + Send + 'static) -> Body {
    let (tx, rx) = mpsc::channel::<Chunk>(4);
    tokio::task::spawn_blocking(move || f(tx));
    Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx))
}

/// Sends `[from, to]` of something read at offsets.
fn ranged(read: impl Fn(&mut [u8], i64) -> io::Result<usize> + Send + 'static, from: u64, to: u64) -> Body {
    produced(move |tx| {
        let mut at = from;
        let mut buf = vec![0u8; 256 << 10];
        while at <= to {
            let want = usize::try_from((to - at + 1).min(buf.len() as u64)).unwrap_or(buf.len());
            match read(&mut buf[..want], at as i64) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.blocking_send(Ok(Bytes::copy_from_slice(&buf[..n]))).is_err() {
                        return;
                    }
                    at += n as u64;
                }
                Err(e) => {
                    let _ = tx.blocking_send(Err(e));
                    return;
                }
            }
        }
    })
}

/// Hands what an encoder writes to a body.
struct ToBody {
    tx: mpsc::Sender<Chunk>,
    buf: Vec<u8>,
}

impl io::Write for ToBody {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(b);
        if self.buf.len() >= 64 << 10 {
            self.flush()?;
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let b = Bytes::from(std::mem::take(&mut self.buf));
        self.tx.blocking_send(Ok(b)).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "nobody is listening"))
    }
}

fn with(mut r: Response, h: &[(header::HeaderName, String)]) -> Response {
    for (k, v) in h {
        if let Ok(v) = HeaderValue::from_str(v) {
            r.headers_mut().insert(k.clone(), v);
        }
    }
    r
}

/// Reads a stream at an offset.
type ReadAtFn = Box<dyn Fn(&mut [u8], i64) -> io::Result<usize> + Send>;

/// Serves a program in the format asked for.
pub fn serve_stream(st: &Arc<State>, d: Arc<Disc>, p: &Program, headers: &HeaderMap) -> Result<Response, Problem> {
    let s = Stream::new(d, p.tracks.as_deref(), p.loops, p.deemphasis).map_err(|e| problem(400, e.to_string()))?;
    let start = p.start.min(s.samples());
    let samples = [(header::HeaderName::from_static("x-wms-samples"), (s.samples() - start).to_string())];
    let asked = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (size, kind, read): (u64, &str, ReadAtFn) = match p.format {
        Format::Flac => {
            let permit = st
                .slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| problem(503, "the server is busy with other streams").fix("Try again in a few seconds."))?;
            let body = produced(move |tx| {
                let _permit = permit;
                let mut w = ToBody { tx, buf: Vec::new() };
                if s.write_flac(&mut w, start).is_ok() {
                    let _ = io::Write::flush(&mut w);
                }
            });
            let r = (StatusCode::OK, body).into_response();
            let h = [
                (header::CONTENT_TYPE, "audio/flac".to_string()),
                (header::CACHE_CONTROL, "no-store".into()),
                (header::ACCEPT_RANGES, "none".into()),
            ];
            return Ok(with(with(r, &h), &samples));
        }
        Format::Wav => {
            let w = s.wav(start);
            (u64::try_from(w.size()).unwrap_or(0), "audio/wav", Box::new(move |b, o| w.read_at(b, o)))
        }
        Format::Pcm => {
            let base = start * SAMPLE_BYTES;
            let size = u64::try_from(s.size() - base).unwrap_or(0);
            (size, "application/octet-stream", Box::new(move |b, o| s.read_at(b, base + o)))
        }
    };
    let mut h = vec![
        (header::CONTENT_TYPE, kind.to_string()),
        (header::CACHE_CONTROL, "private, max-age=3600".into()),
        (header::ACCEPT_RANGES, "bytes".into()),
    ];
    let r = match range(asked, size) {
        Err(()) => {
            h.push((header::CONTENT_RANGE, format!("bytes */{size}")));
            (StatusCode::RANGE_NOT_SATISFIABLE, Body::empty()).into_response()
        }
        Ok(None) => {
            h.push((header::CONTENT_LENGTH, size.to_string()));
            let body = if size == 0 { Body::empty() } else { ranged(read, 0, size - 1) };
            (StatusCode::OK, body).into_response()
        }
        Ok(Some((a, b))) => {
            h.push((header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}")));
            h.push((header::CONTENT_LENGTH, (b - a + 1).to_string()));
            (StatusCode::PARTIAL_CONTENT, ranged(read, a, b)).into_response()
        }
    };
    Ok(with(with(r, &h), &samples))
}

/// GET /cds/{id}/stream
pub async fn do_stream<S: Server>(s: &S, st: &Arc<State>, id: &str, q: &StreamQuery, headers: &HeaderMap) -> Result<Response, Problem> {
    let p = q.program()?;
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let playing = playing(s, st, &it).await?;
    Ok(crate::plays::guard(serve_stream(st, d, &p, headers)?, playing))
}

/// The request's part in the person's play of the disc, started at the server when it is the
/// first. The host reading for a compressed stream keeps every play of the disc going.
async fn playing<S: Server>(s: &S, st: &Arc<State>, it: &Item) -> Result<crate::plays::Playing, Problem> {
    match s.person() {
        Some(person) => st.plays.join(&it.id, &person.id, || s.start_play(it, &person.id)).await,
        None => Ok(st.plays.host_read(&it.id)),
    }
}

/// What `cdCompressed` is asked.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct CompressedBody {
    /// The program; the whole disc when left out.
    pub tracks: Option<Vec<i64>>,
    /// Times round.
    pub loops: Option<i64>,
    /// The sample to start at.
    pub start: Option<i64>,
    /// "0" turns pre-emphasis correction off.
    pub deemphasis: Option<String>,
}

/// The host's request for a compressed stream of a program: HLS with AAC, made from this
/// module's own stream route as WAV.
pub fn compressed_request(id: &str, b: &CompressedBody) -> Value {
    use witty::host::{RouteSource, TranscodeRequest, TranscodeRequestProfile};
    let mut query = std::collections::BTreeMap::new();
    query.insert("format".to_string(), "wav".to_string());
    if let Some(t) = &b.tracks {
        query.insert("tracks".into(), t.iter().map(i64::to_string).collect::<Vec<_>>().join(","));
    }
    if let Some(l) = b.loops {
        query.insert("loops".into(), l.to_string());
    }
    if let Some(d) = &b.deemphasis {
        query.insert("deemphasis".into(), d.to_string());
    }
    let r = TranscodeRequest {
        route: Some(RouteSource { operation_id: "cdStream".into(), path: [("item".to_string(), id.to_string())].into(), query }),
        profile: TranscodeRequestProfile::AudioHls,
        start: b.start.filter(|s| *s > 0).map(|s| s as f64 / SAMPLE_RATE as f64),
        ..Default::default()
    };
    serde_json::to_value(r).unwrap_or(Value::Null)
}

/// POST /cds/{id}/compressed: an HLS address of the program as AAC, which the host makes from
/// the stream route (the Host API's `transcode` with `route`).
pub async fn do_compressed<S: Server>(s: &S, st: &Arc<State>, id: &str, b: &CompressedBody) -> Result<Value, Problem> {
    let it = cd_item(s, id).await?;
    // The play starts now; the host's reads of the stream route keep it going.
    drop(playing(s, st, &it).await?);
    let a = s.transcode(compressed_request(&it.id, b)).await?;
    let url = a.get("url").and_then(Value::as_str).ok_or_else(|| problem(502, "the server's answer has no address"))?;
    let mut out = json!({ "url": url });
    if let Some(session) = a.get("session").and_then(Value::as_str) {
        out["session"] = json!(session);
    }
    Ok(out)
}

// ---------------------------------------------------------------- CD+G

/// What `cdGraphics` is asked.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GraphicsQuery {
    /// The first sector.
    pub from: Option<String>,
    /// How many, at most 45000.
    pub sectors: Option<String>,
    /// base64 answers JSON, for the view.
    pub encoding: String,
}

/// GET /cds/{id}/graphics: CD+G packets, 96 bytes a sector.
pub async fn do_graphics<S: Server>(s: &S, st: &Arc<State>, id: &str, q: &GraphicsQuery) -> Result<Response, Problem> {
    let int = |v: &Option<String>, d: i64| v.as_deref().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (from, sectors) = (int(&q.from, 0), int(&q.sectors, 7500));
    if from < 0 || !(1..=MAX_GRAPHICS_SECTORS).contains(&sectors) {
        return Err(problem(400, "from is a sector, sectors at most 45000"));
    }
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let b = blocking(move || d.read_graphics(from, sectors)).await?.map_err(|e| problem(404, e.to_string()))?;
    if q.encoding == "base64" {
        return Ok(Json(json!({ "from": from, "sectors": sectors, "data": BASE64_STANDARD.encode(&b) })).into_response());
    }
    let h = [(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CACHE_CONTROL, "private, max-age=3600".into())];
    Ok(with((StatusCode::OK, b).into_response(), &h))
}

// ---------------------------------------------------------------- which album

/// GET /cds/{id}/matches: what MusicBrainz knows this disc could be. Only the disc's table of
/// contents is sent.
pub async fn do_matches<S: Server>(s: &S, st: &Arc<State>, id: &str) -> Result<Value, Problem> {
    admin(s)?;
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let toc = d.toc();
    let c = st.lookup.clone();
    // A disc with no tracks to look up is one nobody knows.
    let disc = lookup::Query::of(&toc).ok();
    let ms = tokio::time::timeout(LOOKUP_TIME, blocking(move || disc.map_or(Ok(vec![]), |d| c.find(&d, LOOKUP_TIME))))
        .await
        .map_err(|_| problem(502, "MusicBrainz took too long to answer"))??
        .map_err(|e| problem(502, e.to_string()))?;
    // Several pressings of one album need no asking: any of them will do.
    Ok(
        json!({ "itemId": it.id, "discId": toc.music_brainz_id(), "matches": ms, "sameAlbum": lookup::same_album(&ms), "attribution": ATTRIBUTION }),
    )
}

/// The fields and names a disc's own text gives it, going back from a release.
pub fn own_names(it: &Item, d: &Disc) -> ItemPatch {
    let mut source = "file";
    let mut tracks = vec![];
    for t in d.audio_tracks() {
        if !t.text.title.is_empty() {
            source = "sheet";
        }
        tracks.push(lookup::TrackName { number: t.number, title: t.text.title.clone(), artist: t.text.performer.clone() });
    }
    let title = if d.text.title.is_empty() { names_from_file(it).0 } else { d.text.title.clone() };
    let artist = if d.text.performer.is_empty() { names_from_file(it).1 } else { d.text.performer.clone() };
    let mut f = BTreeMap::new();
    for (k, v) in [
        ("artist", json!(artist)),
        ("lookup", json!("")),
        ("matches", json!(0)),
        ("releaseId", json!("")),
        ("disc", json!(0)),
        ("source", json!(source)),
        ("tracks", json!(tracks)),
        ("cover", json!(false)),
    ] {
        f.insert(format!("{MODULE}.{k}"), v);
    }
    ItemPatch { title: Some(title), year: None, fields: f, kind: None, rating: None }
}

/// A release's names for a disc.
pub fn release_names(m: &Match) -> ItemPatch {
    let mut f = BTreeMap::new();
    for (k, v) in [
        ("artist", json!(m.artist)),
        ("lookup", json!("matched")),
        ("matches", json!(0)),
        ("releaseId", json!(m.release_id)),
        ("disc", json!(m.disc)),
        ("source", json!("musicbrainz")),
        ("tracks", json!(m.tracks)),
        ("cover", json!(m.has_cover)),
    ] {
        f.insert(format!("{MODULE}.{k}"), v);
    }
    ItemPatch { title: Some(m.title.clone()), year: Some(m.year()).filter(|y| *y > 0), fields: f, kind: None, rating: None }
}

/// Album and artist from where a disc is kept, for a disc that says nothing about itself: the
/// image's name, "Artist - Album" split. (The library's folders aren't known here.)
pub fn names_from_file(it: &Item) -> (String, String) {
    let name = crate::discs::image_of(&crate::discs::files_of(it)).map(|f| f.name.clone()).unwrap_or_else(|| it.title.clone());
    let base = name.rsplit('/').next().unwrap_or(&name);
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    match stem.split_once(" - ") {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => (b.trim().to_string(), a.trim().to_string()),
        _ => (if it.title.is_empty() { stem.to_string() } else { it.title.clone() }, String::new()),
    }
}

/// The identify body.
#[derive(Debug, Deserialize)]
pub struct IdentifyBody {
    /// The release to use; "" goes back to the disc's own names.
    #[serde(rename = "releaseId")]
    pub release_id: String,
}

/// POST /cds/{id}/identify: use a release's names; "" goes back to the disc's own. Answers the
/// disc as `getCd` does.
pub async fn do_identify<S: Server>(s: &S, st: &Arc<State>, id: &str, body: &[u8]) -> Result<CdView, Problem> {
    admin(s)?;
    if body.len() > MAX_IDENTIFY_BODY {
        return Err(problem(400, "expected a JSON body with releaseId"));
    }
    let b: IdentifyBody = serde_json::from_slice(body).map_err(|_| problem(400, "expected a JSON body with releaseId"))?;
    let (it, d) = use_names(s, st, id, &b.release_id).await?;
    let settings = s.my_settings().await.unwrap_or_default();
    view_of(&it, &d, s.granted("transcode").await, &settings)
}

/// The page command `wittycd:identify`, which the matches' rows run: the disc (the item) takes a
/// release's names (`params.release`), or its own with "". Answers a refresh, so the page shows
/// the disc's new names; a release that isn't a MusicBrainz id is the field's error.
pub async fn do_identify_command<S: Server>(s: &S, st: &Arc<State>, q: &CommandRequest) -> Result<Answer, Problem> {
    admin(s)?;
    let Some(id) = q.item.as_deref().filter(|i| !i.is_empty()) else {
        return Err(problem(400, "expected the disc as the item"));
    };
    let release = match q.params.get("release") {
        None => "",
        Some(Value::String(r)) if r.is_empty() || lookup::valid_id(r) => r.as_str(),
        Some(_) => {
            return Ok(Answer::errors([("release", "That isn't a MusicBrainz release.")]));
        }
    };
    use_names(s, st, id, release).await?;
    Ok(Answer::refresh())
}

/// What a scan learns about a disc: what it says about itself and, unless the administrator turned
/// that off (`findAlbums`), the album it is, found by its table of contents alone. One album is used
/// straight away. Several are left for an administrator to choose between (`lookup` "ask"), with
/// the disc's own names until then. Names that were found or chosen before are left as they are.
pub async fn do_describe<S: Server>(s: &S, st: &Arc<State>, it: &Item, d: &Disc) -> Described {
    let mut out = crate::scan::describe(d);
    if !text(it, "source").is_empty() {
        out.title = None;
        out.year = None;
        out.fields.remove(&format!("{MODULE}.artist"));
        return out;
    }
    let (state, matches) = if s.finds_albums().await {
        match scan_lookup(st, d.toc()).await {
            None => ("failed", 0),
            Some(ms) if ms.is_empty() => ("unknown", 0),
            Some(ms) if lookup::same_album(&ms) => {
                let best = ms.iter().find(|m| m.has_cover).unwrap_or(&ms[0]);
                let names = release_names(best);
                out.title = names.title;
                out.year = names.year.or(out.year);
                out.fields.extend(names.fields);
                let shown = set_poster(s, st, it, &best.release_id).await;
                out.fields.insert(format!("{MODULE}.poster"), json!(shown));
                return out;
            }
            Some(ms) => ("ask", ms.len()),
        }
    } else {
        ("off", 0)
    };
    out.fields.insert(format!("{MODULE}.lookup"), json!(state));
    out.fields.insert(format!("{MODULE}.matches"), json!(matches));
    out
}

/// Gives the disc a release's front cover as its poster in the library, or takes away the one it was
/// given before when the release has none (or is ""). A picture that came from the disc's folder or an
/// administrator stays. Says whether the poster is the module's own (the field `wittycd.poster`).
async fn set_poster<S: Server>(s: &S, st: &Arc<State>, it: &Item, release: &str) -> bool {
    let ours = field(it, "poster").and_then(Value::as_bool).unwrap_or(false);
    if !ours && it.pictures.as_ref().is_some_and(|p| p.poster.is_some()) {
        return false;
    }
    let cover = if lookup::valid_id(release) {
        let (c, rel, kept) = (st.lookup.clone(), release.to_string(), cover_file(st, release));
        let got = tokio::time::timeout(SCAN_LOOKUP_TIME, blocking(move || kept_cover(&c, &rel, kept.as_deref()))).await;
        got.ok().and_then(Result::ok).unwrap_or_default()
    } else {
        Vec::new()
    };
    match lookup::poster_type(&cover) {
        Some(kind) => match s.put_poster(&it.id, kind, cover).await {
            Ok(()) => true,
            Err(p) => ours && p.status != 409,
        },
        None => ours && s.delete_poster(&it.id).await.is_err_and(|p| p.status != 409),
    }
}

/// Where the cover of a release in use is kept.
fn cover_file(st: &State, release: &str) -> Option<PathBuf> {
    st.data.as_ref().map(|d| d.join("covers").join(format!("{release}.img")))
}

/// The albums a disc could be, or `None` when they can't be asked for now.
async fn scan_lookup(st: &Arc<State>, toc: Toc) -> Option<Vec<Match>> {
    let failed = || st.lookup_failed.lock().unwrap_or_else(PoisonError::into_inner);
    if failed().is_some_and(|at| at.elapsed() < LOOKUP_PAUSE) {
        return None;
    }
    let Ok(disc) = lookup::Query::of(&toc) else { return Some(vec![]) };
    let c = st.lookup.clone();
    let found = tokio::time::timeout(SCAN_LOOKUP_TIME, blocking(move || c.find(&disc, SCAN_LOOKUP_TIME))).await;
    let found = found.ok().and_then(Result::ok).and_then(Result::ok);
    *failed() = found.is_none().then(Instant::now);
    found
}

/// The disc takes a release's names, or its own with "".
async fn use_names<S: Server>(s: &S, st: &Arc<State>, id: &str, release: &str) -> Result<(Item, Arc<Disc>), Problem> {
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let mut patch = if release.is_empty() {
        own_names(&it, &d)
    } else {
        let (c, toc, rel) = (st.lookup.clone(), d.toc(), release.to_string());
        let m = tokio::time::timeout(LOOKUP_TIME, blocking(move || c.release(&rel, &toc, LOOKUP_TIME)))
            .await
            .map_err(|_| problem(502, "MusicBrainz took too long to answer"))??
            .map_err(|e| problem(502, e.to_string()))?;
        release_names(&m)
    };
    let shown = set_poster(s, st, &it, release).await;
    patch.fields.insert(format!("{MODULE}.poster"), json!(shown));
    Ok((s.update_item(&it.id, patch).await?, d))
}

/// GET /cds/{id}/cover?release=: a release's cover, so the app needn't ask another site for it:
/// the one the disc's names came from for whoever may see the disc, kept once fetched, and small
/// ones for an administrator choosing between matches.
pub async fn do_cover<S: Server>(s: &S, st: &Arc<State>, id: &str, release: &str) -> Result<Response, Problem> {
    if !lookup::valid_id(release) {
        return Err(problem(404, "no cover"));
    }
    let it = cd_item(s, id).await?;
    let (c, rel) = (st.lookup.clone(), release.to_string());
    let b = if text(&it, "releaseId") == release {
        let kept = cover_file(st, release);
        blocking(move || kept_cover(&c, &rel, kept.as_deref())).await?
    } else {
        admin(s)?;
        blocking(move || c.cover(&rel, 250)).await?.map_err(|_| problem(404, "no cover"))?
    };
    if !lookup::is_picture(&b) {
        return Err(problem(404, "no cover"));
    }
    let h = [
        (header::CONTENT_TYPE, "image/jpeg".to_string()),
        (header::CACHE_CONTROL, "private, max-age=86400".into()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
    ];
    Ok(with((StatusCode::OK, b).into_response(), &h))
}

/// The cover of a release in use, 500 pixels across: the kept file, else fetched and kept. Empty when
/// there is none.
fn kept_cover(c: &lookup::Client, release: &str, kept: Option<&std::path::Path>) -> Vec<u8> {
    if let Some(b) = kept.and_then(|p| std::fs::read(p).ok()).filter(|b| lookup::is_picture(b)) {
        return b;
    }
    let b = c.cover(release, 500).unwrap_or_default();
    if let Some(p) = kept.filter(|_| lookup::is_picture(&b)) {
        // Written beside and moved, so a cover is never half there. One that can't be kept is fetched again.
        let new = p.with_extension("new");
        let made = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&new, &b));
        let _ = made.and_then(|()| std::fs::rename(&new, p));
    }
    b
}

/// The SDUI source `wittycd.matches`: the matches for a disc (item), each choosing its names with
/// the command `wittycd:identify`, and a row going back to the disc's own names. Only for an
/// administrator; empty for anyone else and when the server says no.
pub async fn do_source<S: Server>(s: &S, st: &Arc<State>, req: &SourceRequest) -> Result<SourceAnswer, Problem> {
    let item = match req.params.get("item") {
        Some(Value::String(v)) => v.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Ok(SourceAnswer::default()),
    };
    if !s.person().is_some_and(|p| p.admin) || item.is_empty() {
        return Ok(SourceAnswer::default());
    }
    let got = match do_matches(s, st, &item).await {
        Ok(v) => v,
        Err(p) if p.status == 403 || p.status == 404 => return Ok(SourceAnswer::default()),
        Err(p) => return Err(p),
    };
    let ms: Vec<Match> = serde_json::from_value(got["matches"].clone()).unwrap_or_default();
    let mut rows: Vec<BTreeMap<String, Value>> = vec![];
    let row = |v: Value| -> BTreeMap<String, Value> { serde_json::from_value(v).unwrap_or_default() };
    for m in &ms {
        let disc = if m.discs > 1 { format!("disc {} of {}", m.disc, m.discs) } else { String::new() };
        let year = m.date.get(..4).unwrap_or_default().to_string();
        let subtitle = [m.artist.as_str(), &year, &m.country, &m.label, &disc]
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let mut r = json!({
            "id": format!("release-{}", m.release_id), "kind": "view", "title": m.title, "icon": "disc", "subtitle": subtitle,
            "action": {"type": "command", "op": IDENTIFY_OP, "item": item, "params": {"release": m.release_id}},
        });
        if m.exact {
            r["badges"] = json!(["Exact"]);
        }
        rows.push(row(r));
    }
    if !rows.is_empty() {
        rows.push(row(json!({
            "id": "own", "kind": "view", "title": "Use the disc's own names", "icon": "disc",
            "subtitle": "What the disc and its sheet say, from the next scan.",
            "action": {"type": "command", "op": IDENTIFY_OP, "item": item, "params": {"release": ""}},
        })));
    }
    let offset = req.cursor.as_deref().and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
    let mut rows: Vec<_> = rows.into_iter().skip(offset).collect();
    let mut next = None;
    if let Some(l) = req.limit.and_then(|l| usize::try_from(l).ok()).filter(|l| *l > 0)
        && rows.len() > l
    {
        rows.truncate(l);
        next = Some((offset + l).to_string());
    }
    Ok(SourceAnswer { items: rows, next, ..Default::default() })
}

// ---------------------------------------------------------------- the check

/// One line of a disc's diagnosis.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diag {
    /// ok, info or problem.
    pub severity: &'static str,
    /// What it is about: the disc, or a track.
    pub title: String,
    /// What was found.
    pub what: String,
}

/// h:mm:ss.
pub fn hms(sec: f64) -> String {
    let s = (sec + 0.5) as i64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// A whole-disc check, worded as the old helper's diagnosis was.
pub fn diagnose(d: &Disc) -> (Vec<Diag>, witty_disc_image::Report) {
    let r = d.check(None);
    let mut out = vec![Diag {
        severity: "ok",
        title: "This is an audio CD image".into(),
        what: format!(
            "{} audio tracks, {} long, in {} form. It belongs in a Music library.",
            d.audio_tracks().len(),
            hms(r.facts.duration_sec),
            d.format
        ),
    }];
    for f in &r.findings {
        let severity = match f.severity {
            Severity::Ok => "ok",
            Severity::Note => "info",
            Severity::Problem => "problem",
        };
        let title = if f.track > 0 { format!("Track {}", f.track) } else { "The disc".into() };
        out.push(Diag { severity, title, what: f.text.clone() });
    }
    (out, r)
}

/// Compares a disc's tracks with other people's copies. The databases are asked first: the disc is
/// read only when one of them knows it. `None` for a disc they couldn't know.
pub fn compare(c: &lookup::Client, d: &Disc) -> Option<Result<Verdict, String>> {
    let toc = d.rip_toc()?;
    let known = match c.copies(&toc) {
        Ok(k) => k,
        Err(e) => return Some(Err(format!("The databases of other people's copies can't be reached just now: {e}"))),
    };
    // Checksums of nothing tell which tracks they know at all.
    let blank = |number| TrackSums { number, accurate_rip_1: 0, accurate_rip_2: 0, ctdb: 0 };
    let blanks: Vec<TrackSums> = toc.spans().iter().map(|t| blank(t.number)).collect();
    let nothing = known.compare(&toc, &blanks);
    if nothing.tracks.iter().all(|t| t.matches().is_none()) {
        return Some(Ok(nothing));
    }
    match d.track_sums(&toc, &mut |_| true) {
        Ok(sums) => Some(Ok(known.compare(&toc, &sums.unwrap_or_default()))),
        Err(e) => Some(Err(format!("The disc couldn't be read to compare it: {e}"))),
    }
}

/// The lines of a comparison: the whole, then each track that differs. A track that differs is no
/// problem by itself: another pressing does too.
pub fn compared(r: &Result<Verdict, String>) -> Vec<Diag> {
    const TITLE: &str = "Other people's copies";
    let line = |severity, title: String, what: String| Diag { severity, title, what };
    match r {
        Err(e) => vec![line("info", TITLE.into(), e.clone())],
        Ok(v) => {
            let all = !v.tracks.is_empty() && v.tracks.iter().all(|t| t.matches() == Some(true));
            let differ = v.tracks.iter().filter(|t| t.matches() == Some(false));
            std::iter::once(line(if all { "ok" } else { "info" }, TITLE.into(), v.summary.clone()))
                .chain(differ.map(|t| line("info", format!("Track {}", t.number), t.text())))
                .collect()
        }
    }
}

/// POST /cds/{item}/check: "Check this disc", for an administrator. Reads every audio sector, and
/// compares the tracks with other people's copies when `compareCopies` is on.
pub async fn do_check<S: Server>(s: &S, st: &Arc<State>, id: &str) -> Result<Value, Problem> {
    admin(s)?;
    let it = cd_item(s, id).await?;
    let d = open(s, st, &it).await?;
    let online = s.compares_copies().await.then(|| st.lookup.clone());
    let (mut diag, r, copies) = blocking(move || {
        let (diag, r) = diagnose(&d);
        let copies = online.and_then(|c| compare(&c, &d));
        (diag, r, copies)
    })
    .await?;
    diag.extend(copies.iter().flat_map(compared));
    let ok = r.worst != Severity::Problem;
    // `message` and `tone` are what a page shows after its "Check this disc".
    let tone = if ok { "success" } else { "warning" };
    let mut out =
        json!({ "label": "Audio CD", "ok": ok, "summary": r.summary, "message": r.summary, "tone": tone, "findings": diag, "report": r });
    if let Some(Ok(v)) = copies {
        out["copies"] = json!(v);
    }
    Ok(out)
}

/// The administrator's diagnostics' check `discs`: every disc open now, read whole.
pub async fn run_discs_check(st: &Arc<State>) -> witty::module::CheckResult {
    if st.discs.is_empty() {
        return witty::module::CheckResult {
            ok: true,
            detail: Some("No audio CD is open just now. Play one, or use Check this disc on it.".into()),
            fix: None,
        };
    }
    let open = st.discs.all();
    let count = open.len();
    let mut bad = vec![];
    for (id, d) in open {
        if let Ok((_, r)) = blocking(move || diagnose(&d)).await
            && r.worst == Severity::Problem
        {
            bad.push(format!("{id}: {}", r.summary));
        }
    }
    if bad.is_empty() {
        witty::module::CheckResult {
            ok: true,
            detail: Some(format!("Every audio CD open now ({count}) reads without a problem.")),
            fix: None,
        }
    } else {
        witty::module::CheckResult {
            ok: false,
            detail: Some(bad.join("\n")),
            fix: Some("Use Check this disc on each for what is wrong. A damaged image needs ripping again.".into()),
        }
    }
}

// ---------------------------------------------------------------- settings

/// GET /preferences/me
pub async fn do_settings<S: Server>(s: &S) -> Result<Value, Problem> {
    Ok(json!({ "values": s.my_settings().await? }))
}

/// PUT /preferences/me
pub async fn do_put_settings<S: Server>(s: &S, body: &Value) -> Result<(), Problem> {
    let values = body.get("values").and_then(Value::as_object).ok_or_else(|| problem(400, "expected a JSON body with values"))?;
    s.put_my_settings(values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).await
}

// ---------------------------------------------------------------- the router

type S = St<Arc<State>>;

/// The routes, as api.json documents them.
pub fn router(state: Arc<State>) -> Router {
    Router::new()
        .route(
            "/cds/{id}",
            get(|cx: Cx, St(st): S, Path(id): Path<String>| async move { do_get(&CxServer(&cx), &st, &id).await.map(Json) }),
        )
        .route(
            "/cds/{id}/position",
            put(|cx: Cx, Path(id): Path<String>, Json(b): Json<PositionBody>| async move {
                do_position(&CxServer(&cx), &id, &b).await.map(|()| StatusCode::NO_CONTENT)
            }),
        )
        .route(
            "/cds/{item}/stream",
            get(|cx: Cx, St(st): S, Path(id): Path<String>, Query(q): Query<StreamQuery>, h: HeaderMap| async move {
                do_stream(&CxServer(&cx), &st, &id, &q, &h).await
            }),
        )
        .route(
            "/cds/{id}/compressed",
            post(|cx: Cx, St(st): S, Path(id): Path<String>, Json(b): Json<CompressedBody>| async move {
                do_compressed(&CxServer(&cx), &st, &id, &b).await.map(Json)
            }),
        )
        .route(
            "/cds/{id}/graphics",
            get(|cx: Cx, St(st): S, Path(id): Path<String>, Query(q): Query<GraphicsQuery>| async move {
                do_graphics(&CxServer(&cx), &st, &id, &q).await
            }),
        )
        .route(
            "/cds/{id}/matches",
            get(|cx: Cx, St(st): S, Path(id): Path<String>| async move { do_matches(&CxServer(&cx), &st, &id).await.map(Json) }),
        )
        .route(
            "/cds/{id}/identify",
            post(|cx: Cx, St(st): S, Path(id): Path<String>, body: Bytes| async move {
                do_identify(&CxServer(&cx), &st, &id, &body).await.map(Json)
            })
            .layer(axum::extract::DefaultBodyLimit::max(MAX_IDENTIFY_BODY)),
        )
        .route(
            "/cds/{id}/cover",
            get(|cx: Cx, St(st): S, Path(id): Path<String>, Query(q): Query<BTreeMap<String, String>>| async move {
                do_cover(&CxServer(&cx), &st, &id, q.get("release").map_or("", String::as_str)).await
            }),
        )
        .route(
            "/cds/{item}/check",
            post(|cx: Cx, St(st): S, Path(id): Path<String>| async move { do_check(&CxServer(&cx), &st, &id).await.map(Json) }),
        )
        .route(
            "/preferences/me",
            get(|cx: Cx| async move { do_settings(&CxServer(&cx)).await.map(Json) }).merge(put(
                |cx: Cx, Json(b): Json<Value>| async move { do_put_settings(&CxServer(&cx), &b).await.map(|()| StatusCode::NO_CONTENT) },
            )),
        )
        .with_state(state)
}
