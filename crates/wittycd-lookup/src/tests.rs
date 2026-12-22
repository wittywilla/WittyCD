// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Finding an album, against a stand-in MusicBrainz on this computer.

use crate::{
    Client, Error, HOSTS, Match, Proxy, Query, TrackName, host_allowed, is_picture, same_album,
    stand_in::{REL, Stub, releases},
    valid_id,
};
use std::time::{Duration, Instant};
use witty_disc_image::{Toc, ripsum::RipToc};

const MOST: Duration = Duration::from_secs(5);

fn real() -> Client {
    Client::new("Test/1.0 ( https://example.org )", Proxy::Direct, HOSTS)
}

fn client(base: &str) -> Client {
    Client { base: Some(base.into()), cover_base: Some(base.into()), unpaced: true, ..real() }
}

fn q(toc: &Toc) -> Query {
    Query::of(toc).unwrap()
}

/// A lookup sends the disc's table of contents and fixed parameters, nothing else, and reads the
/// release, its artists and its disc number from the answer.
#[test]
fn find_sends_only_the_table_of_contents() {
    let toc = Toc { first: 1, last: 2, lead_out: 600, offsets: vec![150, 375] };
    let id = toc.music_brainz_id();
    let stub = Stub::start(move |_| (200, "application/json", releases(&id)));
    let c = client(&stub.base);
    let ms = c.find(&q(&toc), MOST).unwrap();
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
    assert_eq!(c.find(&q(&toc), MOST), Ok(vec![]));
    code.store(503, std::sync::atomic::Ordering::SeqCst);
    let e = c.find(&q(&toc), MOST).unwrap_err();
    assert!(e.to_string().contains("503"), "err = {e}");
    assert!(matches!(e, Error::Busy(_)));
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
    assert!(valid_id("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"));
    assert!(!valid_id("AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE"), "release ids are lower case");
    assert!(valid_id(REL));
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
    assert!(is_picture(&pic));
    assert!(!is_picture(b"<html>"));
    assert!(stub.asked.lock().unwrap().iter().any(|r| r.target == format!("/release/{REL}/front-250")));
}

/// The services' rule: at most one request a second from the whole program.
#[test]
fn lookups_keep_to_one_request_a_second() {
    let stub = Stub::start(|_| (404, "text/plain", vec![]));
    let c = Client { unpaced: false, ..client(&stub.base) };
    let toc = Toc { first: 1, last: 1, lead_out: 600, offsets: vec![150] };
    let t = Instant::now();
    c.find(&q(&toc), Duration::from_secs(30)).unwrap();
    c.find(&q(&toc), Duration::from_secs(30)).unwrap();
    assert!(t.elapsed() >= Duration::from_millis(1000), "two requests went out within {:?}", t.elapsed());
    // And a queue that would wait longer than asked is refused, not left waiting.
    let busy = c.find(&q(&toc), Duration::from_millis(1));
    assert!(matches!(busy, Err(Error::Busy(_))), "{busy:?}");
}

/// An address that isn't on the caller's list is refused before anything is sent.
#[test]
fn only_the_listed_hosts_are_reached() {
    let ok = |u| host_allowed(u, HOSTS);
    assert!(ok("https://musicbrainz.org/ws/2/discid/x"));
    assert!(ok("https://coverartarchive.org/release/x/front-250"));
    assert!(ok("https://ia800000.us.archive.org/1/items/x.jpg"));
    assert!(ok("https://archive.org/x"));
    assert!(!ok("http://musicbrainz.org/ws/2"), "https only");
    assert!(!ok("https://evilarchive.org/x"), "a name that only ends the same");
    assert!(!ok("https://.archive.org/x"));
    assert!(!ok("https://musicbrainz.org.example.net/x"));
    assert!(!ok("https://musicbrainz.org@example.net/x"), "a login in the address");
    assert!(!ok("https://musicbrainz.org:8443/x"), "another port");
    assert!(!ok("https://127.0.0.1/x"));
    let c = real();
    assert!(!c.allowed("https://example.net/", None));
    assert!(c.allowed("https://musicbrainz.org/ws/2", None));
    // The list is the caller's: with none, nothing is asked at all.
    let none = Client { hosts: &[], unpaced: true, ..real() };
    let toc = Toc { first: 1, last: 1, lead_out: 600, offsets: vec![150] };
    let e = none.find(&q(&toc), MOST).unwrap_err();
    assert!(e.to_string().contains("may reach"), "{e}");
    assert!(none.cover(REL, 250).is_err());
}

/// A redirect is followed on an allowed host, and never off the list.
#[test]
fn a_redirect_off_the_list_is_refused() {
    let elsewhere = Stub::start(|_| (200, "image/png", b"\x89PNG\r\n\x1a\n".to_vec()));
    let away = format!("{}/x", elsewhere.base);
    let stub = Stub::start(move |t| match t {
        "/picture" => (200, "image/png", b"\x89PNG\r\n\x1a\nxx".to_vec()),
        t if t.ends_with("front-250") => (307, "text/plain", b"/picture".to_vec()),
        t if t.ends_with("front-500") => (307, "text/plain", away.clone().into_bytes()),
        t => (307, "text/plain", t.as_bytes().to_vec()),
    });
    let c = client(&stub.base);
    assert!(is_picture(&c.cover(REL, 250).unwrap()));
    assert!(c.cover(REL, 500).is_err());
    assert_eq!(elsewhere.count(), 0, "nothing was asked elsewhere");
    assert!(c.cover(REL, 1200).unwrap_err().to_string().contains("too often"));
}

/// A proxy that can't be read is an error: the request never goes around it.
#[test]
fn a_bad_proxy_is_no_way_around_it() {
    let c = Client { proxy: Proxy::Address("not a proxy".into()), unpaced: true, ..real() };
    let toc = Toc { first: 1, last: 1, lead_out: 600, offsets: vec![150] };
    let e = c.find(&q(&toc), MOST).unwrap_err();
    assert!(e.to_string().contains("proxy"), "{e}");
}

/// Only a disc's numbers can go out, whatever a program was given as them.
#[test]
fn only_numbers_make_a_query() {
    assert!(Query::new("abc_-.", "1+2+1000+150+500", 2).is_ok());
    for (id, toc) in [("../secret", "1"), ("abc", "1&x=y"), ("abc", "C:/music"), ("", "1"), ("abc", "")] {
        assert!(Query::new(id, toc, 2).is_err(), "{id:?} {toc:?} would go out");
    }
    assert!(Query::of(&Toc::default()).is_err(), "a disc with no tracks");
}

const DISC: &str = "/accuraterip/1/2/3/dBAR-002-00000321-00000fff-1000a002.bin";
const TOC: &str = "/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=0:7500:-30000:45000";

/// The databases of other people's copies are sent a disc's numbers and nothing else, and one that
/// is down is told apart from one that doesn't know the disc.
#[test]
fn only_a_discs_numbers_go_to_the_databases_of_copies() {
    let stub = Stub::start(|t| if t.starts_with("/accuraterip/") { (404, "text/plain", vec![]) } else { (503, "text/plain", vec![]) });
    let c = Client { copies_base: Some(stub.base.clone()), ..real() };
    let [rip, ctdb] = c.copies_raw(DISC, TOC).unwrap();
    assert_eq!(rip, Ok(None));
    assert!(ctdb.unwrap_err().contains("503"));
    assert_eq!(stub.asked.lock().unwrap().iter().map(|r| r.target.clone()).collect::<Vec<_>>(), [DISC, TOC]);
    for (a, b) in [
        ("/etc/passwd", TOC),
        ("/accuraterip/1/2/3/dBAR-002-00000321-00000fff-My name0.bin", TOC),
        ("/accuraterip/../2/3/dBAR-002-00000321-00000fff-1000a002.bin", TOC),
        (DISC, "/lookup2.php?toc=0:1"),
        (DISC, &format!("{TOC}&name=x")),
    ] {
        assert!(c.copies_raw(a, b).is_err(), "{a} {b}");
    }
    assert_eq!(stub.count(), 2, "nothing else was asked");
    // The paths the engine makes of a disc are ones that may go out.
    let toc = RipToc::new(vec![(1, 0, true), (2, 7500, true), (3, 30000, false)], 18600, 45000).unwrap();
    assert!(crate::is_accurate_rip_path(&toc.accurate_rip_path()), "{}", toc.accurate_rip_path());
    assert!(crate::is_ctdb_path(&toc.ctdb_path()), "{}", toc.ctdb_path());
}
