// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the tests share: a stand-in for the server, a stand-in for MusicBrainz, and a disc.

use crate::{
    host::Server,
    itemfs::{Foreign, ReadFile},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};
use witty::{
    Problem,
    host::{HistoryPut, Item, ItemFile, ItemPatch},
    module::Person,
};

/// A MusicBrainz release ID.
pub const REL: &str = "11111111-2222-3333-4444-555555555555";

/// The disc's item in the stand-in server.
pub const DISC: &str = "5";

/// Sectors of continuous tone starting at sample `start`: a join that loses or repeats a sample shows.
pub fn tone(start: i64, sectors: i64) -> Vec<u8> {
    let mut out = vec![0u8; (sectors * 2352) as usize];
    for i in 0..(sectors * 588) as usize {
        let at = (start + i as i64) as f64 / 44100.0;
        let l = (9000.0 * (2.0 * std::f64::consts::PI * 440.0 * at).sin()) as i16;
        let r = (9000.0 * (2.0 * std::f64::consts::PI * 440.0 * at).cos()) as i16;
        out[i * 4..i * 4 + 2].copy_from_slice(&l.to_le_bytes());
        out[i * 4 + 2..i * 4 + 4].copy_from_slice(&r.to_le_bytes());
    }
    out
}

/// The sheet of a disc of three tracks, as `Album.bin` holds them.
pub const CUE: &str = "PERFORMER \"The Generators\"\nTITLE \"Test Pressing\"\nFILE \"Album.bin\" BINARY\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 01 00:08:00\n  TRACK 03 AUDIO\n    TITLE \"Three\"\n    INDEX 01 00:15:00\n";

/// How many sectors of audio `Album.bin` holds.
pub const SECTORS: i64 = 1500;

/// A disc of three tracks of one unbroken tone, written into `dir`. Answers the sheet's path.
pub fn write_disc(dir: &Path, silent: bool) -> PathBuf {
    let pcm = if silent { vec![0u8; (SECTORS * 2352) as usize] } else { tone(0, SECTORS) };
    std::fs::write(dir.join("Album.bin"), pcm).unwrap();
    std::fs::write(dir.join("Album.cue"), CUE).unwrap();
    dir.join("Album.cue")
}

/// Files kept in memory, read as the host's `readItemFile` is.
#[derive(Default)]
pub struct Mem {
    /// The file at each index.
    pub files: Vec<(String, Vec<u8>)>,
    /// How many reads were made.
    pub reads: AtomicUsize,
    /// The longest read asked for.
    pub longest: AtomicUsize,
}

impl ReadFile for Mem {
    fn read(&self, index: i64, off: u64, len: u64) -> io::Result<Vec<u8>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.longest.fetch_max(len as usize, Ordering::SeqCst);
        let (_, b) = self.files.get(index as usize).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such file"))?;
        let off = (off as usize).min(b.len());
        Ok(b[off..(off + len as usize).min(b.len())].to_vec())
    }
}

/// The item of a disc, and what its files hold.
pub fn disc_item(id: &str, silent: bool) -> (Item, Arc<Mem>) {
    disc_item_with(id, silent, vec![])
}

/// The item of a disc with more files beside its sheet and image.
pub fn disc_item_with(id: &str, silent: bool, more: Vec<(String, Vec<u8>)>) -> (Item, Arc<Mem>) {
    let mut files = vec![
        ("Album.cue".to_string(), CUE.as_bytes().to_vec()),
        ("Album.bin".to_string(), if silent { vec![0u8; (SECTORS * 2352) as usize] } else { tone(0, SECTORS) }),
    ];
    files.extend(more);
    let mem = Arc::new(Mem { files, ..Mem::default() });
    let files = mem
        .files
        .iter()
        .enumerate()
        .map(|(i, (n, b))| ItemFile {
            index: i as i64,
            name: n.rsplit('/').next().unwrap_or(n).to_string(),
            path: n.clone(),
            size: b.len() as i64,
            ..ItemFile::default()
        })
        .collect();
    (Item { id: id.into(), library: "1".into(), kind: "movie".into(), title: "Test Pressing".into(), files, ..Item::default() }, mem)
}

/// The server, as one person.
#[derive(Default)]
pub struct Fake {
    /// Who is asking.
    pub person: Option<Person>,
    /// The items the server has, by id.
    pub items: Mutex<BTreeMap<String, Item>>,
    /// What their files hold.
    pub mem: Option<Arc<Mem>>,
    /// The server says no to this person for everything.
    pub refuse: bool,
    /// Capabilities granted.
    pub grants: Vec<String>,
    /// What was asked, in order.
    pub asked: Mutex<Vec<String>>,
    /// The `transcode` requests.
    pub transcodes: Mutex<Vec<Value>>,
    /// Play sessions started and ended: `start <session> <item> <person>`, `end <session>`.
    pub plays: Arc<Mutex<Vec<String>>>,
    /// The server refuses to start a play, as when the person's screen time is used up.
    pub no_play: bool,
    /// The administrator has turned looking albums up off.
    pub no_lookup: bool,
    /// An administrator chose the disc's poster by hand.
    pub own_poster: bool,
    /// The administrator lets a check compare discs with other people's copies.
    pub compares: bool,
    /// How far people got, as saved.
    pub places: Mutex<Vec<HistoryPut>>,
    /// This person's settings for the module, as saved.
    pub settings: Mutex<BTreeMap<String, Value>>,
}

impl Fake {
    /// A server with the test disc, as this person.
    pub fn with_disc(id: i64, admin: bool) -> Self {
        Self::with_item(id, admin, disc_item(DISC, false))
    }

    /// A server with this disc, as this person.
    pub fn with_item(id: i64, admin: bool, (item, mem): (Item, Arc<Mem>)) -> Self {
        Self {
            person: Some(Person { id: id.to_string(), name: format!("user {id}"), admin, ..Person::default() }),
            items: Mutex::new(BTreeMap::from([(DISC.to_string(), item)])),
            mem: Some(mem),
            ..Self::default()
        }
    }

    /// What was asked of the server.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Server for Fake {
    fn person(&self) -> Option<Person> {
        self.person.clone()
    }

    async fn item(&self, id: &str) -> Result<Item, Problem> {
        self.asked.lock().unwrap().push(format!("get {id}"));
        if self.refuse {
            return Err(Problem::new(403, "WM4003", "Not for this account", "no"));
        }
        self.items.lock().unwrap().get(id).cloned().ok_or_else(|| Problem::new(404, "WM4004", "Not found", "no such disc"))
    }

    async fn update_item(&self, id: &str, patch: ItemPatch) -> Result<Item, Problem> {
        self.asked.lock().unwrap().push(format!("update {id} {}", serde_json::to_string(&patch).unwrap()));
        let mut items = self.items.lock().unwrap();
        let it = items.get_mut(id).ok_or_else(|| Problem::new(404, "WM4004", "Not found", "no such disc"))?;
        if let Some(t) = patch.title {
            it.title = t;
        }
        if patch.year.is_some() {
            it.year = patch.year;
        }
        it.fields.extend(patch.fields);
        Ok(it.clone())
    }

    async fn my_settings(&self) -> Result<BTreeMap<String, Value>, Problem> {
        Ok(self.settings.lock().unwrap().clone())
    }

    async fn put_my_settings(&self, values: BTreeMap<String, Value>) -> Result<(), Problem> {
        self.asked.lock().unwrap().push(format!("settings {}", serde_json::to_string(&values).unwrap()));
        self.settings.lock().unwrap().extend(values);
        Ok(())
    }

    async fn put_poster(&self, id: &str, content_type: &str, data: Vec<u8>) -> Result<(), Problem> {
        self.asked.lock().unwrap().push(format!("poster {id} {content_type} {}", data.len()));
        if self.own_poster {
            return Err(Problem::new(409, "WM4025", "An administrator's picture stays", "set by hand"));
        }
        let mut items = self.items.lock().unwrap();
        items.get_mut(id).unwrap().pictures.get_or_insert_with(Default::default).poster = Some("p1".into());
        Ok(())
    }

    async fn delete_poster(&self, id: &str) -> Result<(), Problem> {
        self.asked.lock().unwrap().push(format!("no poster {id}"));
        self.items.lock().unwrap().get_mut(id).unwrap().pictures = None;
        Ok(())
    }

    async fn finds_albums(&self) -> bool {
        !self.no_lookup
    }

    async fn compares_copies(&self) -> bool {
        self.compares
    }

    async fn position(&self, _id: &str, person: &str) -> f64 {
        self.places.lock().unwrap().iter().rfind(|p| p.person == person).and_then(|p| p.position).unwrap_or(0.0)
    }

    async fn save_position(&self, _id: &str, put: HistoryPut) -> Result<(), Problem> {
        self.places.lock().unwrap().push(put);
        Ok(())
    }

    async fn transcode(&self, request: Value) -> Result<Value, Problem> {
        self.transcodes.lock().unwrap().push(request);
        Ok(serde_json::json!({"url": "/hls/x/index.m3u8", "session": "s1"}))
    }

    async fn granted(&self, capability: &str) -> bool {
        self.grants.iter().any(|g| g == capability)
    }

    fn reader(&self, _item: &str) -> Arc<dyn ReadFile> {
        self.mem.clone().expect("this fake has files")
    }

    async fn start_play(&self, it: &Item, person: &str) -> Result<(String, crate::plays::End), Problem> {
        if self.no_play {
            return Err(Problem::new(403, "WM4012", "Screen time is used up", "no screen time left today"));
        }
        let mut plays = self.plays.lock().unwrap();
        let id = format!("p{}", plays.len() + 1);
        plays.push(format!("start {id} {} {person}", it.id));
        let (log, ended) = (self.plays.clone(), id.clone());
        Ok((id, Box::new(move || log.lock().unwrap().push(format!("end {ended}")))))
    }

    fn foreign(&self, _item: &str) -> Option<Arc<dyn Foreign>> {
        None
    }
}

/// What a stand-in service was asked.
#[derive(Debug, Clone)]
pub struct Req {
    /// The path and query.
    pub target: String,
    /// The `User-Agent` header.
    pub user_agent: String,
}

/// A service on this computer that answers `(status, content type, body)` to what it is asked, and
/// remembers what that was. It stops with the test process.
pub struct Stub {
    /// Its address, `http://127.0.0.1:port`.
    pub base: String,
    /// What it was asked.
    pub asked: Arc<Mutex<Vec<Req>>>,
}

impl Stub {
    /// Starts a stand-in. `answer` gets the path and query.
    pub fn start(answer: impl Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (log, answer) = (asked.clone(), Arc::new(answer));
        thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let (log, answer) = (log.clone(), answer.clone());
                thread::spawn(move || {
                    let mut r = BufReader::new(conn.try_clone().unwrap());
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let mut user_agent = String::new();
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                            break;
                        }
                        if let Some((k, v)) = h.split_once(':')
                            && k.eq_ignore_ascii_case("user-agent")
                        {
                            user_agent = v.trim().to_string();
                        }
                    }
                    log.lock().unwrap().push(Req { target: target.clone(), user_agent });
                    let (status, kind, body) = answer(&target);
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(&body);
                    let _ = conn.flush();
                    let mut sink = [0u8; 64];
                    let _ = conn.shutdown(std::net::Shutdown::Write);
                    let _ = r.read(&mut sink);
                });
            }
        });
        Stub { base, asked }
    }

    /// How many requests it has had.
    pub fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

/// A MusicBrainz answer with one release for the disc id, and one that isn't a release id.
pub fn releases(disc_id: &str) -> Vec<u8> {
    serde_json::json!({"releases": [
        {"id": REL, "title": "Album", "date": "1999-03-02", "artist-credit": [{"name": "Band"}],
         "cover-art-archive": {"front": true},
         "media": [{"position": 1, "track-count": 2, "discs": [{"id": disc_id}],
            "tracks": [{"position": 1, "title": "One"}, {"position": 2, "title": "Two", "artist-credit": [{"name": "Guest"}]}]},
                   {"position": 2, "track-count": 2, "discs": [], "tracks": []}]},
        {"id": "not an id", "title": "Ignored"}
    ]})
    .to_string()
    .into_bytes()
}
