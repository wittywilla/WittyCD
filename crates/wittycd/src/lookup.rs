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
//! It also asks the public databases of other people's copies, when an administrator has turned
//! that on or `wittycd check --compare` is used: again with the table of contents alone.
//!
//! This is the module's only network code (the engine crate has none). Requests go out through the
//! host's egress proxy, which the host gives as `HTTPS_PROXY` / `HTTP_PROXY`.

use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};
use witty_disc_image::{
    ACCURATE_RIP_HOST, CTDB_HOST, Toc,
    ripsum::{self, Known, RipToc},
};

/// What to show wherever their data is used.
pub const ATTRIBUTION: &str = "Album data from MusicBrainz (CC0). Covers from the Cover Art Archive.";

/// The client name the services are sent: the program, its version and where to find it. Never
/// the person's email.
pub fn user_agent() -> String {
    format!("WittyCD/{} ( https://github.com/wittywilla/WittyCD )", env!("CARGO_PKG_VERSION"))
}

/// The hosts a lookup reaches, as `witty.json`'s `network` permission lists them. A cover's
/// address on coverartarchive.org redirects to the Internet Archive, which holds the pictures.
pub const HOSTS: &[&str] = &["musicbrainz.org", "coverartarchive.org", "archive.org", "*.archive.org", ACCURATE_RIP_HOST, CTDB_HOST];

/// Whether an address is on one of [`HOSTS`]: `https`, and the name as listed, or under a listed
/// `*.` name. Nothing else is asked, whatever an identifier or a redirect says.
pub fn host_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.contains('@') || host.contains(':') {
        return false;
    }
    HOSTS.iter().any(|h| match h.strip_prefix("*.") {
        Some(base) => host.len() > base.len() + 1 && host.ends_with(base) && host.as_bytes()[host.len() - base.len() - 1] == b'.',
        None => host == *h,
    })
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

/// Whether this is a MusicBrainz release ID.
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        })
}

/// Asks the services. [`Client::default`] asks the real ones.
#[derive(Debug, Clone, Default)]
pub struct Client {
    /// Replaces MusicBrainz's address (`https://musicbrainz.org/ws/2`) in tests.
    pub base: Option<String>,
    /// Replaces the Cover Art Archive's address in tests.
    pub cover_base: Option<String>,
    /// Replaces the address of both databases of other people's copies in tests.
    pub copies_base: Option<String>,
    /// Replaces the client name sent.
    pub user_agent: Option<String>,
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

impl Client {
    fn agent(&self, timeout: Duration) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .user_agent(self.user_agent.clone().unwrap_or_else(user_agent))
            // A stand-in on this computer is asked directly, never through the proxy.
            .proxy(if self.base.is_some() || self.cover_base.is_some() || self.copies_base.is_some() {
                None
            } else {
                ureq::Proxy::try_from_env()
            })
            // TLS through aws-lc-rs, post-quantum key exchange first. Every request goes through the
            // host's egress proxy (`HTTPS_PROXY`), which allows only the manifest's network hosts.
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::Rustls)
                    .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                    .build(),
            )
            .build()
            .into()
    }

    fn base(&self) -> &str {
        self.base.as_deref().unwrap_or("https://musicbrainz.org/ws/2")
    }

    fn cover_base(&self) -> &str {
        self.cover_base.as_deref().unwrap_or("https://coverartarchive.org")
    }

    /// Refuses an address the module has no permission to reach, whatever it was built from. A
    /// client with a stand-in's address (tests) is not held to the list.
    pub(crate) fn allowed(&self, url: &str, overridden: bool) -> Result<(), Error> {
        if overridden || host_allowed(url) { Ok(()) } else { Err(Error::Other("that address isn't one the module may reach".into())) }
    }

    /// Asks for JSON. `Ok(None)` is a 404.
    fn get<T: for<'a> Deserialize<'a>>(&self, url: &str, most: Duration) -> Result<Option<T>, Error> {
        self.allowed(url, self.base.is_some())?;
        if !self.unpaced {
            wait(most)?;
        }
        let res = self.agent(Duration::from_secs(20)).get(url).header("Accept", "application/json").call();
        let mut res = res.map_err(|e| Error::Busy(e.to_string()))?;
        match res.status().as_u16() {
            404 => return Ok(None),
            200 => {}
            s => return Err(Error::Busy(format!("it answered {s}"))),
        }
        let body = res.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(|_| Error::Busy("its answer can't be read".into()))?;
        serde_json::from_slice(&body).map(Some).map_err(|_| Error::Busy("its answer can't be read".into()))
    }

    /// The releases a disc could be, the likeliest first: those listing its disc ID, or, when none
    /// does, those whose track lengths match. An empty answer means nobody knows the disc yet.
    pub fn find(&self, toc: &Toc, most: Duration) -> Result<Vec<Match>, Error> {
        let id = toc.music_brainz_id();
        // toc= keeps its + signs, as the service expects.
        let url = format!(
            "{}/discid/{}?cdstubs=no&fmt=json&inc={}&toc={}",
            self.base(),
            escape(&id),
            escape("artist-credits recordings release-groups labels"),
            toc.lookup_string()
        );
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Body {
            releases: Vec<Release>,
        }
        let Some(body) = self.get::<Body>(&url, most)? else { return Ok(vec![]) };
        let mut out: Vec<Match> = body.releases.iter().filter_map(|r| r.to_match(&id, toc.offsets.len())).collect();
        let rank = |m: &Match| i32::from(!m.exact) * 2 + i32::from(!m.has_cover);
        out.sort_by_key(rank);
        out.truncate(25);
        Ok(out)
    }

    /// What the public databases know of other people's copies of a disc.
    pub fn copies(&self, toc: &RipToc) -> Result<Known, String> {
        let agent = self.agent(Duration::from_secs(20));
        ripsum::look_up(toc, &mut |host, path| {
            let url = match &self.copies_base {
                Some(base) => format!("{base}{path}"),
                None => format!("https://{host}{path}"),
            };
            self.allowed(&url, self.copies_base.is_some()).map_err(|e| e.to_string())?;
            let mut res = agent.get(&url).call().map_err(|e| e.to_string())?;
            match res.status().as_u16() {
                404 => return Ok(None),
                200 => {}
                s => return Err(format!("{host} answered {s}")),
            }
            let body = res.body_mut().with_config().limit(ripsum::MAX_ANSWER as u64).read_to_vec();
            body.map(Some).map_err(|_| format!("{host}'s answer can't be read"))
        })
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
        self.allowed(&url, self.cover_base.is_some())?;
        let mut res = self.agent(Duration::from_secs(30)).get(&url).call().map_err(|e| Error::Busy(e.to_string()))?;
        if res.status().as_u16() != 200 {
            return Err(Error::Other("no cover for this release".into()));
        }
        let mut out = Vec::new();
        res.body_mut().as_reader().take(20 << 20).read_to_end(&mut out).map_err(|e| Error::Busy(e.to_string()))?;
        Ok(out)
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
