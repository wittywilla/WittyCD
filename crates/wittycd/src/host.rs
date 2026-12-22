// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the module asks of the server. Items, settings and changes go as the person asking, so the
//! server's own checks decide what they may see and do; the bytes of a disc's files are read as the
//! module (capability `media.read`), and only after the person's own `getItem` has answered.

use crate::itemfs::{Foreign, ReadFile};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use witty::{
    Cx, Problem,
    host::{GetItemParams, HistoryPut, HostClient, Item, ItemPatch, PersonSettings},
    module::Person,
    web::{HeaderMap, header},
};
use witty_disc_image::fs::range::{RANGE_PART, RangePart, RangeSource};

/// The server, as the person who is asking.
pub trait Server: Send + Sync {
    /// Who is asking.
    fn person(&self) -> Option<Person>;
    /// An item, if the person may see it.
    fn item(&self, id: &str) -> impl Future<Output = Result<Item, Problem>> + Send;
    /// Changes an item's names and the module's fields on it.
    fn update_item(&self, id: &str, patch: ItemPatch) -> impl Future<Output = Result<Item, Problem>> + Send;
    /// Gives an item the module claimed its poster. The host refuses (409) when an administrator chose one by hand.
    fn put_poster(&self, id: &str, content_type: &str, data: Vec<u8>) -> impl Future<Output = Result<(), Problem>> + Send;
    /// Takes away the poster the module gave.
    fn delete_poster(&self, id: &str) -> impl Future<Output = Result<(), Problem>> + Send;
    /// What the person has set for themselves, with the defaults filled in.
    fn my_settings(&self) -> impl Future<Output = Result<BTreeMap<String, Value>, Problem>> + Send;
    /// Sets the person's own settings.
    fn put_my_settings(&self, values: BTreeMap<String, Value>) -> impl Future<Output = Result<(), Problem>> + Send;
    /// Whether the administrator lets the module look albums up by itself (the setting `findAlbums`).
    fn finds_albums(&self) -> impl Future<Output = bool> + Send;
    /// Asks the host for a stream (the Host API's `transcode`), as JSON both ways.
    fn transcode(&self, request: Value) -> impl Future<Output = Result<Value, Problem>> + Send;
    /// Whether the module was granted a capability.
    fn granted(&self, capability: &str) -> impl Future<Output = bool> + Send;
    /// Reads an item's files, as the module.
    fn reader(&self, item: &str) -> Arc<dyn ReadFile>;
    /// Makes FLAC of a sheet's sound file the engine can't read, when the module can.
    fn foreign(&self, item: &str) -> Option<Arc<dyn Foreign>>;
    /// Starts a play session of a disc for a person (`startSession`, music): its id, and how to
    /// end it. The server refuses one the person may not have now (screen time, the kind off).
    fn start_play(&self, it: &Item, person: &str) -> impl Future<Output = Result<(String, crate::plays::End), Problem>> + Send;
    /// Whether an administrator lets a check compare a disc with other people's copies.
    fn compares_copies(&self) -> impl Future<Output = bool> + Send;
    /// How far into an item a person got, in seconds; 0 when the server keeps no places for this
    /// module.
    fn position(&self, id: &str, person: &str) -> impl Future<Output = f64> + Send;
    /// Keeps how far into an item a person got.
    fn save_position(&self, id: &str, put: HistoryPut) -> impl Future<Output = Result<(), Problem>> + Send;
}

/// The server, from inside a route.
pub struct CxServer<'a>(pub &'a Cx);

impl Server for CxServer<'_> {
    fn person(&self) -> Option<Person> {
        self.0.person().cloned()
    }

    async fn item(&self, id: &str) -> Result<Item, Problem> {
        self.0.host().get_item(id, &Default::default()).await
    }

    async fn update_item(&self, id: &str, patch: ItemPatch) -> Result<Item, Problem> {
        self.0.host().update_item(id, &patch).await
    }

    async fn my_settings(&self) -> Result<BTreeMap<String, Value>, Problem> {
        Ok(self.0.host().get_settings().await?.person)
    }

    async fn put_my_settings(&self, values: BTreeMap<String, Value>) -> Result<(), Problem> {
        self.0.host().put_my_settings(&PersonSettings { values }).await
    }

    async fn put_poster(&self, id: &str, content_type: &str, data: Vec<u8>) -> Result<(), Problem> {
        self.0.host_as_module().put_item_picture(id, "poster", content_type, data).await.map(|_| ())
    }

    async fn delete_poster(&self, id: &str) -> Result<(), Problem> {
        self.0.host_as_module().delete_item_picture(id, "poster").await
    }

    async fn finds_albums(&self) -> bool {
        match self.0.host_as_module().get_settings().await {
            Ok(s) => s.values.get("findAlbums").and_then(Value::as_bool).unwrap_or(true),
            // Nothing is sent to anyone unless the setting is known to allow it.
            Err(_) => false,
        }
    }

    async fn compares_copies(&self) -> bool {
        match self.0.host_as_module().get_settings().await {
            Ok(s) => s.values.get("compareCopies").and_then(Value::as_bool).unwrap_or(false),
            Err(_) => false,
        }
    }

    async fn position(&self, id: &str, person: &str) -> f64 {
        let q = GetItemParams { watched_by: Some(person.to_string()), ..Default::default() };
        let Ok(it) = self.0.host_as_module().get_item(id, &q).await else { return 0.0 };
        it.watched.iter().find(|w| w.person == person).and_then(|w| w.position).unwrap_or(0.0)
    }

    async fn save_position(&self, id: &str, put: HistoryPut) -> Result<(), Problem> {
        self.0.host_as_module().put_history(id, &put).await
    }

    async fn transcode(&self, request: Value) -> Result<Value, Problem> {
        transcode(self.0.host(), request).await
    }

    async fn granted(&self, capability: &str) -> bool {
        match self.0.host_as_module().grants().await {
            Ok(g) => g.grants.iter().any(|x| x.capability == capability && x.granted),
            Err(_) => false,
        }
    }

    fn reader(&self, item: &str) -> Arc<dyn ReadFile> {
        Arc::new(HostReader { host: self.0.host_as_module().clone(), item: item.into(), rt: tokio::runtime::Handle::current() })
    }

    async fn start_play(&self, it: &Item, person: &str) -> Result<(String, crate::plays::End), Problem> {
        use witty::host::{PlayStart, PlayStartKind};
        let host = self.0.host_as_module().clone();
        let title = if it.title.trim().is_empty() { "Audio CD".to_string() } else { it.title.clone() };
        let s =
            host.start_session(&PlayStart { kind: PlayStartKind::Music, item: Some(it.id.clone()), title, person: person.into() }).await?;
        let id = s.session.clone();
        let rt = tokio::runtime::Handle::current();
        let end: crate::plays::End = Box::new(move || {
            rt.spawn(async move {
                let _ = host.end_session(&id).await;
            });
        });
        Ok((s.session, end))
    }

    fn foreign(&self, item: &str) -> Option<Arc<dyn Foreign>> {
        let data = witty::data()?;
        Some(Arc::new(HostForeign {
            host: self.0.host_as_module().clone(),
            item: item.into(),
            data,
            rt: tokio::runtime::Handle::current(),
        }))
    }
}

/// The Host API's `transcode`. Requests are built as the SDK's typed [`TranscodeRequest`]
/// (`witty::host`), so their shape is checked when the module is built, and sent as JSON so the answer
/// can be passed on as the host gave it.
pub async fn transcode(host: &HostClient, request: Value) -> Result<Value, Problem> {
    host.0.call(&witty::host::TRANSCODE, &[]).json(Some(&request)).await
}

/// Reads an item's files through `readItemFile`. It runs on the engine's worker threads (in
/// `spawn_blocking`), so it waits on the runtime with `Handle::block_on`.
struct HostReader {
    host: HostClient,
    item: String,
    rt: tokio::runtime::Handle,
}

impl ReadFile for HostReader {
    fn read(&self, index: i64, off: u64, len: u64) -> io::Result<Vec<u8>> {
        if len == 0 {
            return Ok(vec![]);
        }
        let mut h = HeaderMap::new();
        let range = format!("bytes={off}-{}", off + len - 1);
        h.insert(header::RANGE, range.parse().map_err(io::Error::other)?);
        self.rt.block_on(async {
            let r = self.host.read_item_file(&self.item, index, &Default::default(), h).await.map_err(|p| {
                let kind = match p.status {
                    404 => io::ErrorKind::NotFound,
                    401 | 403 => io::ErrorKind::PermissionDenied,
                    _ => io::ErrorKind::Other,
                };
                io::Error::new(kind, p.to_string())
            })?;
            // A host that ignores Range answers 200 with the whole file: take only what was asked.
            let whole = r.status().as_u16() == 200;
            let limit = if whole { usize::try_from(off + len).unwrap_or(usize::MAX) } else { usize::try_from(len).unwrap_or(usize::MAX) };
            let b = read_limited(r.into_body(), limit).await?;
            Ok(if whole { b.get(usize::try_from(off).unwrap_or(usize::MAX)..).map(<[u8]>::to_vec).unwrap_or_default() } else { b })
        })
    }
}

/// The library's files as a scan reads them: the host's `readScanFile`, which serves the file it
/// sent to `scanIdentify` and the plain files beside it, at most 1 MiB a call.
pub struct HostScanReader {
    pub host: HostClient,
    pub library: String,
    /// The file the host sent, and its size as the host said it.
    pub sent: (String, Option<i64>),
    pub rt: tokio::runtime::Handle,
}

impl RangeSource for HostScanReader {
    fn read_range(&self, path: &str, off: u64, len: u64) -> io::Result<RangePart> {
        let len = len.min(RANGE_PART);
        if len == 0 {
            return Ok(RangePart { bytes: vec![], total: self.size(path).unwrap_or(0) });
        }
        let q = witty::host::ReadScanFileParams {
            library: self.library.clone(),
            path: path.to_string(),
            range: format!("bytes={off}-{}", off + len - 1),
        };
        self.rt.block_on(async {
            let r = match self.host.read_scan_file(&q, HeaderMap::new()).await {
                Ok(r) => r,
                // Past the end: nothing more to read, and the size, when the host says it.
                Err(p) if p.status == 416 => return Ok(RangePart { bytes: vec![], total: self.size(path).unwrap_or(off) }),
                Err(p) if p.status == 404 => return Err(io::ErrorKind::NotFound.into()),
                Err(p) => return Err(io::Error::other(p.to_string())),
            };
            let total = r
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit_once('/'))
                .and_then(|(_, t)| t.parse::<u64>().ok());
            let limit = usize::try_from(len).unwrap_or(usize::MAX);
            let bytes = read_limited(r.into_body(), limit).await?;
            let total = total.unwrap_or(off + bytes.len() as u64);
            Ok(RangePart { bytes, total })
        })
    }

    fn size(&self, path: &str) -> Option<u64> {
        (path == self.sent.0).then_some(self.sent.1).flatten().and_then(|n| u64::try_from(n).ok())
    }
}

/// Reads at most `limit` bytes of a body, stopping there.
async fn read_limited(body: axum::body::Body, limit: usize) -> io::Result<Vec<u8>> {
    use tokio_stream::StreamExt;
    let mut s = body.into_data_stream();
    let mut out = Vec::with_capacity(limit.min(crate::itemfs::BLOCK as usize));
    while let Some(c) = s.next().await {
        let c = c.map_err(io::Error::other)?;
        let take = c.len().min(limit - out.len());
        out.extend_from_slice(&c[..take]);
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Makes FLAC of a sheet's sound file through the host's `transcode`, into the data folder, once:
/// the file stays there and is used again.
struct HostForeign {
    host: HostClient,
    item: String,
    data: PathBuf,
    rt: tokio::runtime::Handle,
}

/// The name of the FLAC made for an item's file.
pub fn foreign_name(item: &str, index: i64, name: &str) -> String {
    let safe: String = item.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("cuesheets/{safe}-{index}-{h:016x}.flac")
}

impl Foreign for HostForeign {
    fn flac(&self, index: i64, name: &str) -> Result<PathBuf, String> {
        let rel = foreign_name(&self.item, index, name);
        let out = self.data.join(&rel);
        if std::fs::metadata(&out).is_ok_and(|m| m.len() > 0) {
            return Ok(out);
        }
        let _ = std::fs::create_dir_all(out.parent().unwrap_or(Path::new(".")));
        let req = serde_json::to_value(foreign_request(&self.item, index, &rel)).map_err(|e| e.to_string())?;
        self.rt.block_on(transcode(&self.host, req)).map_err(|p| p.to_string())?;
        // The host writes the file; it is done when its size stops changing.
        let until = Instant::now() + Duration::from_secs(15 * 60);
        let mut last = u64::MAX;
        while Instant::now() < until {
            let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            if size > 0 && size == last {
                return Ok(out);
            }
            last = size;
            std::thread::sleep(Duration::from_millis(500));
        }
        Err("making FLAC of this sound file took too long".into())
    }
}

/// The request that makes FLAC of CD audio (44.1 kHz, 16-bit stereo) from one of an item's files,
/// into the module's data folder at `rel`.
pub fn foreign_request(item: &str, index: i64, rel: &str) -> witty::host::TranscodeRequest {
    use witty::host::{TranscodeOutput, TranscodeOutputFormat, TranscodeRequest, TranscodeRequestProfile};
    TranscodeRequest {
        item: Some(item.into()),
        file: Some(json!(index)),
        profile: TranscodeRequestProfile::AudioFile,
        output: Some(TranscodeOutput {
            format: TranscodeOutputFormat::Flac,
            sample_rate: Some(44100),
            bits: Some(16),
            channels: Some(2),
            to: Some(format!("data:{rel}")),
            append: None,
        }),
        ..Default::default()
    }
}
