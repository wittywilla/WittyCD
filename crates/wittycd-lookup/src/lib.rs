// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Finds out what an audio CD is, from MusicBrainz and the Cover Art Archive, using nothing but its
//! table of contents: no names, no audio, and nothing about the person or their files. No key is
//! needed.
//!
//! The services ask for a client that names itself and for at most one request a second. Every
//! [`Client`] in the program shares one gate, so that holds however many there are. Their data is
//! CC0; cover pictures belong to their owners. Show [`ATTRIBUTION`] wherever their data is used.
//!
//! It also asks the public databases of other people's copies, again with the table of contents
//! alone. A program asks them only when its user has turned that on: nothing here asks by itself.
//!
//! The crate knows no server and no player. Whoever uses it says what the program is called, which
//! proxy its requests go through and which hosts it may reach, in [`Client::new`]. An address that
//! isn't on that list is never asked, and neither is one that an answer redirects to.

use serde::{Deserialize, Serialize};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use witty_disc_image::{
    ACCURATE_RIP_HOST, CTDB_HOST, Toc,
    ripsum::{self, Known, RipToc},
};

/// What to show wherever their data is used.
pub const ATTRIBUTION: &str = "Album data from MusicBrainz (CC0). Covers from the Cover Art Archive.";

/// The hosts everything here reaches, for [`Client::new`]. A cover's address on coverartarchive.org
/// redirects to the Internet Archive, which holds the pictures.
pub const HOSTS: &[&str] = &["musicbrainz.org", "coverartarchive.org", "archive.org", "*.archive.org", ACCURATE_RIP_HOST, CTDB_HOST];

/// Whether an address is on one of `hosts`: `https`, and the name as listed, or under a listed
/// `*.` name. A login or a port in the address is refused.
pub fn host_allowed(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    if host.contains(['@', ':', '\\', ' ']) {
        return false;
    }
    hosts.iter().any(|h| match h.strip_prefix("*.") {
        Some(base) => host.strip_suffix(base).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')),
        None => host == *h,
    })
}

/// The start of an address, up to its path.
fn origin(url: &str) -> &str {
    let from = url.find("://").map_or(0, |i| i + 3);
    url[from..].find(['/', '?', '#']).map_or(url, |i| &url[..from + i])
}

/// Why a lookup failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The service asked to slow down or can't be reached. Try again later.
    Busy(String),
    /// Anything else, with its sentence.
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy(d) => write!(f, "MusicBrainz can't be reached just now: {d}"),
            Self::Other(d) => f.write_str(d),
        }
    }
}

impl std::error::Error for Error {}

/// The gate that keeps the whole program to one request a second.
static GATE: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits for this request's turn, at most `most`.
fn wait(most: Duration) -> Result<(), Error> {
    let at = {
        let mut next = GATE.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let at = next.filter(|t| *t > now).unwrap_or(now);
        *next = Some(at + Duration::from_millis(1100));
        at
    };
    let d = at.saturating_duration_since(Instant::now());
    if d > most {
        return Err(Error::Busy("too many lookups are waiting".into()));
    }
    std::thread::sleep(d);
    Ok(())
}

/// One release a disc could be.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    /// The MusicBrainz release.
    pub release_id: String,
    /// Its title.
    pub title: String,
    /// Its artist, as credited.
    pub artist: String,
    /// When it came out.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    /// Where.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub country: String,
    /// Its barcode.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub barcode: String,
    /// Its label.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Which disc of the release this one is, of `discs`.
    pub disc: i64,
    /// How many discs the release has.
    pub discs: i64,
    /// The release lists this very disc ID. Otherwise its track lengths are only close, so it could
    /// be another pressing, or a different album.
    pub exact: bool,
    /// The Cover Art Archive has its front.
    pub has_cover: bool,
    /// The names of this disc's tracks.
    pub tracks: Vec<TrackName>,
    /// The release group's primary type.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// Its page on MusicBrainz.
    pub url: String,
}

impl Match {
    /// The year of a match, or 0 when it doesn't say.
    pub fn year(&self) -> i64 {
        match self.date.get(..4).and_then(|y| y.parse::<i64>().ok()) {
            Some(y) if y >= 1000 => y,
            _ => 0,
        }
    }
}

/// A track's name. `artist` is empty when it is the album's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackName {
    /// Its number on the disc.
    pub number: i64,
    /// Its title.
    pub title: String,
    /// Its artist, when it isn't the album's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub artist: String,
}

/// Whether matches all name one album with the same tracks, as the many pressings of a disc do, so
/// any of them will do without asking anyone.
pub fn same_album(ms: &[Match]) -> bool {
    let Some(first) = ms.first() else { return false };
    let norm = |s: &str| s.trim().to_lowercase();
    ms.iter().all(|m| {
        m.exact
            && norm(&m.title) == norm(&first.title)
            && norm(&m.artist) == norm(&first.artist)
            && m.tracks.len() == first.tracks.len()
            && m.tracks.iter().zip(&first.tracks).all(|(a, b)| norm(&a.title) == norm(&b.title))
    })
}

/// What a lookup sends of a disc: its MusicBrainz disc ID and its table of contents. Only a disc's
/// numbers fit in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    id: String,
    toc: String,
    tracks: usize,
}

impl Query {
    /// From the disc ID, the table of contents as MusicBrainz takes it (`1+12+198592+150+...`) and
    /// how many tracks the disc has, for a program that reads the disc somewhere else.
    pub fn new(disc_id: &str, toc: &str, tracks: usize) -> Result<Self, Error> {
        let id = (1..=64).contains(&disc_id.len()) && disc_id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'));
        let numbers = (1..=1024).contains(&toc.len()) && toc.bytes().all(|c| c.is_ascii_digit() || c == b'+');
        if id && numbers { Ok(Self { id: disc_id.into(), toc: toc.into(), tracks }) } else { Err(not_a_toc()) }
    }

    /// Of a disc that is open here.
    pub fn of(toc: &Toc) -> Result<Self, Error> {
        Self::new(&toc.music_brainz_id(), &toc.lookup_string(), toc.offsets.len())
    }
}

fn not_a_toc() -> Error {
    Error::Other("that isn't a disc's table of contents".into())
}

/// Whether this is the path AccurateRip keeps a disc at, and so holds nothing but the disc's numbers.
fn is_accurate_rip_path(path: &str) -> bool {
    let Some((folders, name)) =
        path.strip_prefix("/accuraterip/").and_then(|p| p.strip_suffix(".bin")).and_then(|p| p.split_once("/dBAR-"))
    else {
        return false;
    };
    let shaped = |s: &str, by: char, lens: &[usize]| {
        s.split(by).map(str::len).eq(lens.iter().copied()) && s.split(by).all(|p| p.bytes().all(|c| c.is_ascii_hexdigit()))
    };
    shaped(folders, '/', &[1, 1, 1]) && shaped(name, '-', &[3, 8, 8, 8])
}

/// Whether this is the path the CUETools database answers for a disc at, with nothing more in it.
fn is_ctdb_path(path: &str) -> bool {
    path.strip_prefix("/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=")
        .is_some_and(|t| (1..=1024).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b':' | b'-')))
}

/// Whether this is a MusicBrainz release ID.
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        })
}

/// The way out to the internet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Proxy {
    /// Whatever `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` say, if they do.
    #[default]
    Environment,
    /// Straight out.
    Direct,
    /// Through this one. An address that can't be read is an error, never a way around it.
    Address(String),
}

/// Asks the services.
#[derive(Debug, Clone)]
pub struct Client {
    /// The client name the services are sent: the program, its version and where to find it, such
    /// as `Name/1.0 ( https://example.org )`. Never a person's email.
    pub user_agent: String,
    /// The way out.
    pub proxy: Proxy,
    /// The only hosts it may reach, as [`host_allowed`] reads them.
    pub hosts: &'static [&'static str],
    /// Replaces MusicBrainz's address (`https://musicbrainz.org/ws/2`) in tests.
    pub base: Option<String>,
    /// Replaces the Cover Art Archive's address in tests.
    pub cover_base: Option<String>,
    /// Replaces the address of both databases of other people's copies in tests.
    pub copies_base: Option<String>,
    /// Skips the wait that keeps the program to a request a second. For tests against a stand-in
    /// on this computer only.
    pub unpaced: bool,
}

#[derive(Deserialize, Default)]
struct Credit {
    #[serde(default)]
    name: String,
    #[serde(default)]
    joinphrase: String,
}

fn credit_text(a: &[Credit]) -> String {
    a.iter().map(|c| format!("{}{}", c.name, c.joinphrase)).collect()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Release {
    id: String,
    title: String,
    date: String,
    country: String,
    barcode: Option<String>,
    #[serde(rename = "artist-credit")]
    artist_credit: Vec<Credit>,
    #[serde(rename = "label-info")]
    label_info: Vec<LabelInfo>,
    #[serde(rename = "release-group")]
    release_group: Option<Group>,
    #[serde(rename = "cover-art-archive")]
    cover_art: CoverArt,
    media: Vec<Medium>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LabelInfo {
    label: Option<Label>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Label {
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Group {
    #[serde(rename = "primary-type")]
    primary_type: Option<String>,
    #[serde(rename = "first-release-date")]
    first_date: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CoverArt {
    front: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Medium {
    position: i64,
    discs: Vec<DiscRef>,
    #[serde(rename = "track-count")]
    track_count: i64,
    tracks: Vec<MediumTrack>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct DiscRef {
    id: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MediumTrack {
    position: i64,
    title: String,
    #[serde(rename = "artist-credit")]
    artist_credit: Vec<Credit>,
}

impl Release {
    /// Reads one release for this disc: which of its discs this is, and the names of that disc's
    /// tracks.
    fn to_match(&self, disc_id: &str, tracks: usize) -> Option<Match> {
        if !valid_id(&self.id) {
            return None;
        }
        let exact = self.media.iter().position(|m| m.discs.iter().any(|d| d.id == disc_id));
        let pick = exact
            .or_else(|| self.media.iter().position(|m| usize::try_from(m.track_count).ok() == Some(tracks) || m.tracks.len() == tracks))?;
        let med = &self.media[pick];
        let album = credit_text(&self.artist_credit);
        let mut m = Match {
            release_id: self.id.clone(),
            title: self.title.clone(),
            artist: album.clone(),
            date: self.date.clone(),
            country: self.country.clone(),
            barcode: self.barcode.clone().unwrap_or_default(),
            disc: med.position,
            discs: self.media.len() as i64,
            exact: exact.is_some(),
            has_cover: self.cover_art.front,
            url: format!("https://musicbrainz.org/release/{}", self.id),
            ..Match::default()
        };
        if m.disc == 0 {
            m.disc = pick as i64 + 1;
        }
        if let Some(g) = &self.release_group {
            m.group = g.primary_type.clone().unwrap_or_default();
            if m.date.is_empty() {
                m.date = g.first_date.clone();
            }
        }
        if let Some(l) = self.label_info.first().and_then(|l| l.label.as_ref()) {
            m.label = l.name.clone();
        }
        for t in &med.tracks {
            let mut artist = credit_text(&t.artist_credit);
            if artist == album {
                artist.clear();
            }
            m.tracks.push(TrackName { number: t.position, title: t.title.clone(), artist });
        }
        Some(m)
    }
}

/// Writes text so that it can stand in a path or a query.
fn escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// How many redirects are followed: a cover's address takes two.
const MAX_REDIRECTS: usize = 5;
/// The largest answer to a lookup.
const MAX_JSON: u64 = 8 << 20;
/// The largest cover.
const MAX_COVER: u64 = 20 << 20;

impl Client {
    /// Asks the real services, as the program `user_agent` names, through `proxy`, and only at
    /// `hosts` ([`HOSTS`] for all of it).
    pub fn new(user_agent: impl Into<String>, proxy: Proxy, hosts: &'static [&'static str]) -> Self {
        Self { user_agent: user_agent.into(), proxy, hosts, base: None, cover_base: None, copies_base: None, unpaced: false }
    }

    fn agent(&self) -> Result<ureq::Agent, String> {
        // A stand-in on this computer is asked directly, never through the proxy.
        let proxy = if self.base.is_some() || self.cover_base.is_some() || self.copies_base.is_some() {
            None
        } else {
            match &self.proxy {
                Proxy::Direct => None,
                Proxy::Environment => ureq::Proxy::try_from_env(),
                Proxy::Address(a) => Some(ureq::Proxy::new(a).map_err(|_| "the proxy's address can't be read")?),
            }
        };
        Ok(ureq::Agent::config_builder()
            .http_status_as_error(false)
            // Followed in `fetch`, which checks where each one goes.
            .max_redirects(0)
            .user_agent(self.user_agent.as_str())
            .proxy(proxy)
            // TLS through aws-lc-rs, post-quantum key exchange first.
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::Rustls)
                    .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                    .build(),
            )
            .build()
            .into())
    }

    fn base(&self) -> &str {
        self.base.as_deref().unwrap_or("https://musicbrainz.org/ws/2")
    }

    fn cover_base(&self) -> &str {
        self.cover_base.as_deref().unwrap_or("https://coverartarchive.org")
    }

    /// Whether an address may be asked: it is on one of the hosts, or, in tests, at the stand-in.
    fn allowed(&self, url: &str, stand_in: Option<&str>) -> bool {
        host_allowed(url, self.hosts) || stand_in.is_some_and(|s| origin(s) == origin(url))
    }

    /// The one place bytes come off the network: the status and the body, at most `limit` bytes of
    /// it, all within `most`. The address, and each one it redirects to, has to be allowed.
    fn fetch(&self, url: &str, accept: &str, limit: u64, most: Duration, stand_in: Option<&str>) -> Result<(u16, Vec<u8>), String> {
        const ELSEWHERE: &str = "that address isn't one this program may reach";
        let agent = self.agent()?;
        let end = Instant::now() + most;
        let mut url = url.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            if !self.allowed(&url, stand_in) {
                return Err(ELSEWHERE.into());
            }
            let left = end.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            let req = agent.get(&url).header("Accept", accept).config().timeout_global(Some(left)).build();
            let mut res = req.call().map_err(|e| e.to_string())?;
            let status = res.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let to = res.headers().get("Location").and_then(|v| v.to_str().ok()).ok_or(ELSEWHERE)?;
                // On the same host, or a whole address.
                url = if to.starts_with('/') && !to.starts_with("//") { format!("{}{to}", origin(&url)) } else { to.to_owned() };
                continue;
            }
            let body = res.body_mut().with_config().limit(limit).read_to_vec().map_err(|_| "its answer can't be read")?;
            return Ok((status, body));
        }
        Err("it redirects too often".into())
    }

    /// Asks for JSON. `Ok(None)` is a 404.
    fn get<T: for<'a> Deserialize<'a>>(&self, url: &str, most: Duration) -> Result<Option<T>, Error> {
        if !self.unpaced {
            wait(most)?;
        }
        let (status, body) =
            self.fetch(url, "application/json", MAX_JSON, Duration::from_secs(20), self.base.as_deref()).map_err(Error::Busy)?;
        match status {
            404 => Ok(None),
            200 => serde_json::from_slice(&body).map(Some).map_err(|_| Error::Busy("its answer can't be read".into())),
            s => Err(Error::Busy(format!("it answered {s}"))),
        }
    }

    /// The releases a disc could be, the likeliest first: those listing its disc ID, or, when none
    /// does, those whose track lengths match. An empty answer means nobody knows the disc yet.
    pub fn find(&self, disc: &Query, most: Duration) -> Result<Vec<Match>, Error> {
        // toc= keeps its + signs, as the service expects.
        let url = format!(
            "{}/discid/{}?cdstubs=no&fmt=json&inc={}&toc={}",
            self.base(),
            escape(&disc.id),
            escape("artist-credits recordings release-groups labels"),
            disc.toc
        );
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Body {
            releases: Vec<Release>,
        }
        let Some(body) = self.get::<Body>(&url, most)? else { return Ok(vec![]) };
        let mut out: Vec<Match> = body.releases.iter().filter_map(|r| r.to_match(&disc.id, disc.tracks)).collect();
        let rank = |m: &Match| i32::from(!m.exact) * 2 + i32::from(!m.has_cover);
        out.sort_by_key(rank);
        out.truncate(25);
        Ok(out)
    }

    /// What one of the public databases answers at a path. `Ok(None)` is a disc it doesn't know.
    fn copies_at(&self, host: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
        let known = match host {
            ACCURATE_RIP_HOST => is_accurate_rip_path(path),
            CTDB_HOST => is_ctdb_path(path),
            _ => false,
        };
        if !known {
            return Err(not_a_toc().to_string());
        }
        let url = match &self.copies_base {
            Some(base) => format!("{base}{path}"),
            None => format!("https://{host}{path}"),
        };
        let most = Duration::from_secs(20);
        match self.fetch(&url, "*/*", ripsum::MAX_ANSWER as u64, most, self.copies_base.as_deref()) {
            Ok((200, body)) => Ok(Some(body)),
            Ok((404, _)) => Ok(None),
            Ok((s, _)) => Err(format!("{host} answered {s}")),
            Err(e) => Err(format!("{host}: {e}")),
        }
    }

    /// What the public databases know of other people's copies of a disc. No checksum is sent: they
    /// are compared here ([`Known::compare`]).
    pub fn copies(&self, toc: &RipToc) -> Result<Known, String> {
        ripsum::look_up(toc, &mut |host, path| self.copies_at(host, path))
    }

    /// The same, as the two databases answered it, for a program that reads the disc somewhere else:
    /// AccurateRip and then the CUETools database, asked at the paths [`RipToc`] gives. Each is the
    /// body, `None` when it doesn't know the disc, or why there is no answer. Paths that hold more
    /// than a disc's numbers are refused before anything is asked.
    pub fn copies_raw(&self, accurate_rip: &str, ctdb: &str) -> Result<[Result<Option<Vec<u8>>, String>; 2], Error> {
        if !is_accurate_rip_path(accurate_rip) || !is_ctdb_path(ctdb) {
            return Err(not_a_toc());
        }
        Ok([self.copies_at(ACCURATE_RIP_HOST, accurate_rip), self.copies_at(CTDB_HOST, ctdb)])
    }

    /// One release by its ID, for when a person picked it.
    pub fn release(&self, release_id: &str, toc: &Toc, most: Duration) -> Result<Match, Error> {
        if !valid_id(release_id) {
            return Err(Error::Other("not a release ID".into()));
        }
        let url = format!(
            "{}/release/{release_id}?fmt=json&inc={}",
            self.base(),
            escape("artist-credits recordings release-groups labels discids")
        );
        let r = self.get::<Release>(&url, most)?.ok_or_else(|| Error::Other("MusicBrainz has no such release".into()))?;
        r.to_match(&toc.music_brainz_id(), toc.offsets.len())
            .ok_or_else(|| Error::Other("that release doesn't have a disc with this many tracks".into()))
    }

    /// A release's front cover, 250, 500 or 1200 pixels across.
    pub fn cover(&self, release_id: &str, size: u32) -> Result<Vec<u8>, Error> {
        if !valid_id(release_id) {
            return Err(Error::Other("not a release ID".into()));
        }
        let url = format!("{}/release/{release_id}/front-{size}", self.cover_base());
        let most = Duration::from_secs(30);
        match self.fetch(&url, "image/*", MAX_COVER, most, self.cover_base.as_deref()).map_err(Error::Busy)? {
            (200, picture) => Ok(picture),
            _ => Err(Error::Other("no cover for this release".into())),
        }
    }
}

/// The content type of a picture a library takes (JPEG, PNG or WebP), by its first bytes.
pub fn poster_type(b: &[u8]) -> Option<&'static str> {
    match b {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        _ if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" => Some("image/webp"),
        _ => None,
    }
}

/// Whether bytes are a picture a browser shows: JPEG, PNG, GIF or WebP.
pub fn is_picture(b: &[u8]) -> bool {
    b.starts_with(&[0xff, 0xd8, 0xff])
        || b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"GIF8")
        || (b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
