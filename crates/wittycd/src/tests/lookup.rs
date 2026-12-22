// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Finding an album, against a stand-in MusicBrainz on this computer.

use super::util::{REL, Stub, releases};
use crate::lookup::{self, Client, Match, TrackName, host_allowed, same_album};
use std::time::{Duration, Instant};
use witty_disc_image::Toc;

const MOST: Duration = Duration::from_secs(5);

fn client(base: &str) -> Client {
    Client { base: Some(base.into()), cover_base: Some(base.into()), unpaced: true, ..Client::default() }
}

/// A lookup sends the disc's table of contents and fixed parameters, nothing else, and reads the
/// release, its artists and its disc number from the answer.
#[test]
fn find_sends_only_the_table_of_contents() {
    let toc = Toc { first: 1, last: 2, lead_out: 600, offsets: vec![150, 375] };
    let id = toc.music_brainz_id();
    let stub = Stub::start(move |_| (200, "application/json", releases(&id)));
    let c = Client { user_agent: Some("Test/1.0 ( https://example.org )".into()), ..client(&stub.base) };
    let ms = c.find(&toc, MOST).unwrap();
    assert_eq!(ms.len(), 1, "{ms:?}");
    let m = &ms[0];
    assert!(m.exact && m.title == "Album" && m.year() == 1999 && m.tracks[0].artist.is_empty() && m.tracks[1].artist == "Guest", "{m:?}");
    assert_eq!((m.disc, m.discs, m.release_id.as_str()), (1, 2, REL));
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].user_agent, "Test/1.0 ( https://example.org )");
    assert!(asked[0].target.contains("toc=1+2+600+150+375"), "asked {asked:?}");
    assert!(asked[0].target.contains(&toc.music_brainz_id()), "asked {asked:?}");
    // The table of contents and the fixed parameters, and nothing else.
    let query = asked[0].target.split_once('?').unwrap().1;
    let mut keys: Vec<&str> = query.split('&').map(|p| p.split('=').next().unwrap()).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["cdstubs", "fmt", "inc", "toc"]);
}

/// A disc MusicBrainz doesn't know is no match, and a busy service is a "busy" error naming its status.
#[test]
fn unknown_disc_and_a_busy_service() {
    let code = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(404));
    let c2 = code.clone();
    let stub = Stub::start(move |_| (c2.load(std::sync::atomic::Ordering::SeqCst), "text/plain", vec![]));
    let c = client(&stub.base);
    let toc = Toc { first: 1, last: 1, lead_out: 600, offsets: vec![150] };
    assert_eq!(c.find(&toc, MOST), Ok(vec![]));
    code.store(503, std::sync::atomic::Ordering::SeqCst);
    let e = c.find(&toc, MOST).unwrap_err();
    assert!(e.to_string().contains("503"), "err = {e}");
    assert!(matches!(e, lookup::Error::Busy(_)));
}

/// Matches that are all the same album, exact and with the same tracks, need no asking which;
/// a close match, different tracks or no match at all do.
#[test]
fn same_album_needs_no_asking() {
    let a = Match {
        title: "Same".into(),
        artist: "Band".into(),
        exact: true,
        tracks: vec![TrackName { number: 1, title: "One".into(), artist: String::new() }],
        ..Match::default()
    };
    let b = a.clone();
    assert!(same_album(&[a.clone(), b]), "two pressings of one album should need no asking");
    let c = Match { exact: false, ..a.clone() };
    assert!(!same_album(&[a.clone(), c]), "a close match isn't good enough");
    let d = Match { tracks: vec![TrackName { number: 1, title: "Different".into(), artist: String::new() }], ..a.clone() };
    assert!(!same_album(&[a, d]), "different tracks are a different album");
    assert!(!same_album(&[]), "nothing isn't an album");
}

/// A malformed release or disc id is refused before anything reaches the network.
#[test]
fn bad_ids() {
    let stub = Stub::start(|_| (200, "text/plain", vec![]));
    let c = client(&stub.base);
    assert!(c.cover("../../etc", 250).is_err(), "a bad ID should never reach the network");
    assert!(c.release("x", &Toc::default(), MOST).is_err(), "a bad ID should never reach the network");
    assert!(lookup::valid_id("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"));
    assert!(!lookup::valid_id("AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE"), "release ids are lower case");
    assert!(lookup::valid_id(REL));
    assert_eq!(stub.count(), 0);
}

/// The whole lookup of a release and a cover, as the routes make it.
#[test]
fn lookup_release_and_cover() {
    let toc = Toc { first: 1, last: 2, lead_out: 600, offsets: vec![150, 375] };
    let id = toc.music_brainz_id();
    let stub = Stub::start(move |t| {
        if t.contains("/front-") {
            (200, "image/png", b"\x89PNG\r\n\x1a\nxx".to_vec())
        } else {
            (
                200,
                "application/json",
                serde_json::to_vec(&serde_json::from_slice::<serde_json::Value>(&releases(&id)).unwrap()["releases"][0]).unwrap(),
            )
        }
    });
    let c = client(&stub.base);
    let m = c.release(REL, &toc, MOST).unwrap();
    assert!(m.exact && m.has_cover && m.url == format!("https://musicbrainz.org/release/{REL}"));
    let pic = c.cover(REL, 250).unwrap();
    assert!(lookup::is_picture(&pic));
    assert!(!lookup::is_picture(b"<html>"));
    assert!(stub.asked.lock().unwrap().iter().any(|r| r.target == format!("/release/{REL}/front-250")));
}

/// The services' rule: at most one request a second from the whole program.
#[test]
fn lookups_keep_to_one_request_a_second() {
    let stub = Stub::start(|_| (404, "text/plain", vec![]));
    let c = Client { unpaced: false, ..client(&stub.base) };
    let toc = Toc { first: 1, last: 1, lead_out: 600, offsets: vec![150] };
    let t = Instant::now();
    c.find(&toc, Duration::from_secs(30)).unwrap();
    c.find(&toc, Duration::from_secs(30)).unwrap();
    assert!(t.elapsed() >= Duration::from_millis(1000), "two requests went out within {:?}", t.elapsed());
    // And a queue that would wait longer than asked is refused, not left waiting.
    let busy = c.find(&toc, Duration::from_millis(1));
    assert!(matches!(busy, Err(lookup::Error::Busy(_))), "{busy:?}");
}

/// The hosts a lookup may reach are the ones `witty.json` asks the network permission for, and an
/// address elsewhere is refused before anything is sent.
#[test]
fn only_the_listed_hosts_are_reached() {
    assert!(host_allowed("https://musicbrainz.org/ws/2/discid/x"));
    assert!(host_allowed("https://coverartarchive.org/release/x/front-250"));
    assert!(host_allowed("https://ia800000.us.archive.org/1/items/x.jpg"));
    assert!(host_allowed("https://archive.org/x"));
    assert!(!host_allowed("http://musicbrainz.org/ws/2"), "https only");
    assert!(!host_allowed("https://evilarchive.org/x"), "a name that only ends the same");
    assert!(!host_allowed("https://musicbrainz.org.example.net/x"));
    assert!(!host_allowed("https://musicbrainz.org@example.net/x"), "a login in the address");
    assert!(!host_allowed("https://127.0.0.1/x"));
    // The real client refuses an address that isn't on the list; a stand-in's isn't held to it.
    let c = Client::default();
    assert!(c.allowed("https://example.net/", false).is_err());
    assert!(c.allowed("https://musicbrainz.org/ws/2", false).is_ok());
}
