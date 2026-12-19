// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The routes and the matches source, against a stand-in server and a stand-in MusicBrainz.

use super::util::{DISC, Fake, REL, Stub, releases};
use crate::{
    lookup::Client,
    routes::{self, State, do_cover, do_get, do_identify, do_identify_command, do_matches, do_put_settings, do_settings, do_source},
};
use serde_json::{Value, json};
use std::sync::Arc;
use witty::module::SourceRequest;

/// A release whose "cover" is a web page.
const NOT_A_PICTURE: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
/// A release with no cover.
const NO_COVER: &str = "66666666-7777-8888-9999-000000000000";

/// A state whose lookups go to a stand-in MusicBrainz that knows the disc as one release.
fn state() -> (Arc<State>, Stub) {
    let toc = {
        // The disc of util::CUE, as the module will work out its id.
        let dir = tempfile::tempdir().unwrap();
        let cue = super::util::write_disc(dir.path(), false);
        witty_disc_image::Disc::open(Arc::new(witty_disc_image::fs::StdFs), &cue).unwrap().toc()
    };
    let id = toc.music_brainz_id();
    let stub = Stub::start(move |t| {
        if t.starts_with("/ws/2/discid/") {
            (200, "application/json", releases(&id))
        } else if t.starts_with(&format!("/ws/2/release/{REL}")) {
            (200, "application/json", serde_json::to_vec(&serde_json::from_slice::<Value>(&releases(&id)).unwrap()["releases"][0]).unwrap())
        } else if t.starts_with(&format!("/cover/release/{REL}/front-250")) {
            (200, "image/jpeg", vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])
        } else if t.starts_with(&format!("/cover/release/{NOT_A_PICTURE}/front-250")) {
            (200, "image/jpeg", b"<html>a page, not a picture</html>".to_vec())
        } else {
            (404, "text/plain", vec![])
        }
    });
    let st = State {
        lookup: Client {
            base: Some(format!("{}/ws/2", stub.base)),
            cover_base: Some(format!("{}/cover", stub.base)),
            unpaced: true,
            ..Client::default()
        },
        ..State::default()
    };
    (Arc::new(st), stub)
}

fn problem_of<T: std::fmt::Debug>(r: Result<T, witty::Problem>) -> witty::Problem {
    r.expect_err("it should have been refused")
}

/// The routes answer as documented: matches, identify, the server's refusals passed on, and what is checked here too.
#[tokio::test]
async fn routes() {
    let (st, _stub) = state();
    let s = Fake::with_disc(1, true);

    let m = do_matches(&s, &st, DISC).await.unwrap();
    assert_eq!(m["matches"][0]["releaseId"], REL, "{m}");
    assert_eq!(m["itemId"], DISC);
    assert_eq!(m["sameAlbum"], true, "one exact match is one album");
    assert!(m["attribution"].as_str().unwrap().contains("MusicBrainz"));

    let v = do_identify(&s, &st, DISC, json!({"releaseId": REL}).to_string().as_bytes()).await.unwrap();
    assert_eq!(v.title, "Album");
    assert_eq!(v.artist, "Band");
    assert_eq!(v.year, Some(1999));
    let last = s.asked().into_iter().rfind(|a| a.starts_with("update")).unwrap();
    assert!(last.starts_with("update 5 {\"title\":\"Album\",\"year\":1999,"), "asked the server {last:?}");
    assert!(last.contains(&format!("\"wittycd.releaseId\":\"{REL}\"")), "{last}");
    assert!(last.contains("\"wittycd.source\":\"musicbrainz\""), "{last}");

    // The server's refusals pass on as they are.
    let p = problem_of(do_matches(&s, &st, "9").await);
    assert_eq!((p.status, p.detail.as_str()), (404, "no such disc"));
    let mut refused = Fake::with_disc(2, true);
    refused.refuse = true;
    assert_eq!(problem_of(do_matches(&refused, &st, DISC).await).status, 403, "someone the server says no to");

    // Checked here too: only an administrator, and a body that says which release.
    let user = Fake::with_disc(1, false);
    assert_eq!(problem_of(do_matches(&user, &st, DISC).await).status, 403, "not an administrator");
    assert_eq!(problem_of(do_identify(&user, &st, DISC, b"{}").await).status, 403);
    assert_eq!(problem_of(do_cover(&user, &st, DISC, REL).await).status, 403);
    assert_eq!(problem_of(do_identify(&s, &st, DISC, b"nonsense").await).status, 400, "an unreadable body");
    assert_eq!(problem_of(do_identify(&s, &st, DISC, &[b' '; 5000]).await).status, 400, "a body that is too long");
    assert_eq!(problem_of(do_matches(&s, &st, "x/../y").await).status, 404, "not an id");
    assert_eq!(problem_of(do_matches(&s, &st, "").await).status, 404, "not an id");
    assert_eq!(problem_of(do_matches(&s, &st, &"a".repeat(65)).await).status, 404, "not an id");
}

/// Identify with an empty release goes back to the disc's own names; a bad release is refused.
#[tokio::test]
async fn identify_goes_back_to_the_discs_own_names() {
    let (st, _stub) = state();
    let s = Fake::with_disc(1, true);
    let v = do_identify(&s, &st, DISC, json!({"releaseId": ""}).to_string().as_bytes()).await.unwrap();
    assert_eq!((v.title.as_str(), v.artist.as_str()), ("Test Pressing", "The Generators"));
    assert_eq!(v.lookup, "");
    let p = problem_of(do_identify(&s, &st, DISC, json!({"releaseId": "nonsense"}).to_string().as_bytes()).await);
    assert_eq!(p.status, 502, "{p:?}");
}

/// The page command: the disc takes a release's names and the page refreshes; a release that isn't
/// an id is the field's error (200, the form stays open); only an administrator, and only for a
/// disc.
#[tokio::test]
async fn the_identify_command_answers_as_a_page_command_does() {
    let (st, _stub) = state();
    let s = Fake::with_disc(1, true);
    let ask = |item: Option<&str>, release: Value| witty::module::CommandRequest {
        screen: "wittycd-identify".into(),
        section: Some("matches".into()),
        item: item.map(str::to_string),
        params: [("release".to_string(), release)].into(),
    };
    let a = do_identify_command(&s, &st, &ask(Some(DISC), json!(REL))).await.unwrap();
    assert_eq!(serde_json::to_value(&a).unwrap(), json!({"refresh": true}));
    let last = s.asked().into_iter().rfind(|a| a.starts_with("update")).unwrap();
    assert!(last.contains(&format!("\"wittycd.releaseId\":\"{REL}\"")), "{last}");
    let back = do_identify_command(&s, &st, &ask(Some(DISC), json!(""))).await.unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), json!({"refresh": true}));
    for bad in [json!("nonsense"), json!(7)] {
        let a = do_identify_command(&s, &st, &ask(Some(DISC), bad)).await.unwrap();
        assert_eq!(serde_json::to_value(&a).unwrap(), json!({"errors": {"release": "That isn't a MusicBrainz release."}}));
    }
    assert_eq!(problem_of(do_identify_command(&s, &st, &ask(None, json!(REL))).await).status, 400, "no disc");
    let user = Fake::with_disc(1, false);
    assert_eq!(problem_of(do_identify_command(&user, &st, &ask(Some(DISC), json!(REL))).await).status, 403);
}

/// The cover route sends only a picture, and only for a release id.
#[tokio::test]
async fn cover_is_a_picture_for_a_release() {
    let (st, stub) = state();
    let s = Fake::with_disc(1, true);
    let r = do_cover(&s, &st, DISC, REL).await.unwrap();
    assert_eq!(r.headers()["content-type"], "image/jpeg");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    let before = stub.count();
    assert_eq!(problem_of(do_cover(&s, &st, DISC, "../../etc").await).status, 404);
    assert_eq!(stub.count(), before, "a bad id never reaches the network");
    for release in [NOT_A_PICTURE, NO_COVER] {
        let p = problem_of(do_cover(&s, &st, DISC, release).await);
        assert_eq!((p.status, p.detail.as_str()), (404, "no cover"), "{release}");
    }
    assert!(stub.count() > before, "those were asked for");
}

/// GET /cds/{id}/graphics (RT1-043): a karaoke disc's CD+G packets, 96 bytes a sector, the six
/// low bits of each byte; from sector 0 and 7500 sectors when not said; 400 outside 0.. and
/// 1..=45000; 404 for a disc with no graphics; base64 JSON for the view.
#[tokio::test]
async fn graphics_are_a_karaoke_discs_packets() {
    use axum::body::to_bytes;
    use routes::{GraphicsQuery, do_graphics};
    let (st, _stub) = state();
    let cdg: Vec<u8> = (0..super::util::SECTORS * 96).map(|i| (i % 251) as u8).collect();
    let s = Fake::with_item(1, false, super::util::disc_item_with(DISC, false, vec![("Album.cdg".into(), cdg.clone())]));
    let q = |from: Option<&str>, sectors: Option<&str>, encoding: &str| GraphicsQuery {
        from: from.map(str::to_string),
        sectors: sectors.map(str::to_string),
        encoding: encoding.into(),
    };
    let r = do_graphics(&s, &st, DISC, &q(Some("10"), Some("5"), "")).await.unwrap();
    assert_eq!(r.headers()["content-type"], "application/octet-stream");
    let b = to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let want: Vec<u8> = cdg[10 * 96..15 * 96].iter().map(|b| b & 0x3f).collect();
    assert_eq!(b[..], want[..]);
    let all = do_graphics(&s, &st, DISC, &q(None, None, "base64")).await.unwrap();
    let v: Value = serde_json::from_slice(&to_bytes(all.into_body(), 4 << 20).await.unwrap()).unwrap();
    assert_eq!((v["from"].clone(), v["sectors"].clone()), (json!(0), json!(7500)), "the defaults");
    use base64::prelude::{BASE64_STANDARD, Engine};
    let data = BASE64_STANDARD.decode(v["data"].as_str().unwrap()).unwrap();
    assert_eq!(data.len(), 7500 * 96);
    assert_eq!(data[..96], cdg[..96].iter().map(|b| b & 0x3f).collect::<Vec<_>>()[..]);
    for (from, sectors) in [(Some("-1"), None), (None, Some("0")), (None, Some("45001"))] {
        assert_eq!(problem_of(do_graphics(&s, &st, DISC, &q(from, sectors, "")).await).status, 400, "{from:?} {sectors:?}");
    }
    assert!(do_graphics(&s, &st, DISC, &q(None, Some("45000"), "")).await.is_ok(), "45000 is allowed");
    let plain = Fake::with_disc(1, false);
    assert_eq!(problem_of(do_graphics(&plain, &st, DISC, &q(None, None, "")).await).status, 404, "no graphics on this disc");
}

/// The matches source lists the albums a disc may be, for the screen that picks one.
#[tokio::test]
async fn items() {
    let (st, _stub) = state();
    let s = Fake::with_disc(1, true);
    let req = SourceRequest { params: [("item".to_string(), json!("5"))].into(), limit: Some(50), ..Default::default() };
    let ans = do_source(&s, &st, &req).await.unwrap();
    assert_eq!(ans.items.len(), 2, "{ans:?}");
    let m = &ans.items[0];
    assert_eq!(m["title"], "Album");
    assert_eq!(m["subtitle"], "Band · 1999 · disc 1 of 2");
    assert_eq!(m["badges"], json!(["Exact"]));
    assert_eq!(m["action"]["op"], "wittycd:identify");
    assert_eq!(m["action"]["item"], "5");
    assert_eq!(m["action"]["params"]["release"], REL);
    assert_eq!(ans.items[1]["action"]["params"]["release"], "", "the disc's own names");

    // A number is an item too, as the SDUI's sources are sent.
    let numeric = SourceRequest { params: [("item".to_string(), json!(5))].into(), limit: Some(10), ..Default::default() };
    assert_eq!(do_source(&s, &st, &numeric).await.unwrap().items.len(), 2);
    // Paged.
    let page = SourceRequest { limit: Some(1), ..req.clone() };
    let a = do_source(&s, &st, &page).await.unwrap();
    assert_eq!((a.items.len(), a.next.as_deref()), (1, Some("1")));
    let b = do_source(&s, &st, &SourceRequest { cursor: a.next, ..page }).await.unwrap();
    assert_eq!((b.items.len(), b.items[0]["id"].as_str()), (1, Some("own")));

    // Nobody but an administrator, and nothing for another item.
    let user = Fake::with_disc(1, false);
    assert!(do_source(&user, &st, &req).await.unwrap().items.is_empty(), "for someone not an administrator");
    let mut refused = Fake::with_disc(2, true);
    refused.refuse = true;
    assert!(do_source(&refused, &st, &req).await.unwrap().items.is_empty(), "the server refused");
    let none = SourceRequest { params: Default::default(), ..req };
    assert!(do_source(&s, &st, &none).await.unwrap().items.is_empty(), "no item asked about");
}

/// A disc as a player gets it, with the item's names over the disc's own.
#[tokio::test]
async fn the_disc_for_a_player() {
    let (st, _stub) = state();
    let mut s = Fake::with_disc(1, false);
    s.grants = vec!["transcode".into()];
    let v = do_get(&s, &st, DISC).await.unwrap();
    assert_eq!((v.format.as_str(), v.tracks.len(), v.samples), ("cue", 3, 1500 * 588));
    assert_eq!(v.formats, ["flac", "wav", "pcm", "aac"]);
    assert_eq!(v.tracks[1].title, "Two");
    assert!(v.insert_effect && v.insert_sound);
    // Another kind of item is not a disc.
    s.items.lock().unwrap().get_mut(DISC).unwrap().kind = "movie".into();
    assert_eq!(problem_of(do_get(&s, &st, DISC).await).status, 404);
}

/// The insert sound and effect a player is told of follow the person's settings: on by default,
/// off once turned off, on again once turned back on.
#[tokio::test]
async fn insert_sound_follows_the_setting() {
    let (st, _stub) = state();
    let s = Fake::with_disc(1, false);
    let v = do_get(&s, &st, DISC).await.unwrap();
    assert!(v.insert_sound && v.insert_effect, "on by default");
    do_put_settings(&s, &json!({"values": {"insertSound": false}})).await.unwrap();
    let v = do_get(&s, &st, DISC).await.unwrap();
    assert!(!v.insert_sound, "off once turned off");
    assert!(v.insert_effect, "the effect is its own setting");
    do_put_settings(&s, &json!({"values": {"insertSound": true, "insertEffect": false}})).await.unwrap();
    let v = do_get(&s, &st, DISC).await.unwrap();
    assert!(v.insert_sound && !v.insert_effect, "each follows its own value");
    let json = serde_json::to_value(&v).unwrap();
    assert_eq!((json["insertSound"].clone(), json["insertEffect"].clone()), (json!(true), json!(false)), "as the player reads them");
}

/// Settings go to the server as they came.
#[tokio::test]
async fn settings_pass_through() {
    let s = Fake::with_disc(1, false);
    assert_eq!(do_settings(&s).await.unwrap(), json!({"values": {}}));
    do_put_settings(&s, &json!({"values": {"insertSound": false}})).await.unwrap();
    assert_eq!(s.asked(), ["settings {\"insertSound\":false}"]);
    assert_eq!(problem_of(do_put_settings(&s, &json!({"nope": 1})).await).status, 400);
}

/// The compressed stream is asked of the host from this module's own stream route.
#[tokio::test]
async fn compressed_is_made_from_the_stream_route() {
    let s = Fake::with_disc(1, false);
    let b = routes::CompressedBody { tracks: Some(vec![2, 3]), loops: Some(2), start: Some(44100), deemphasis: Some("0".into()) };
    let a = routes::do_compressed(&s, &Arc::new(State::default()), DISC, &b).await.unwrap();
    assert_eq!(a, json!({"url": "/hls/x/index.m3u8", "session": "s1"}));
    let sent = s.transcodes.lock().unwrap()[0].clone();
    assert_eq!(sent["route"]["operationId"], "cdStream");
    assert_eq!(sent["route"]["path"], json!({"item": DISC}), "the stream route's item, as the app's player fills it");
    assert_eq!(sent["route"]["query"], json!({"format": "wav", "tracks": "2,3", "loops": "2", "deemphasis": "0"}));
    assert_eq!(sent["profile"], "audio-hls");
    assert_eq!(sent["start"], json!(1.0));
}

/// One program is the module and the command-line tool. With arguments it is the
/// tool, and never starts the module; with none it is the module.
#[test]
fn dual() {
    let (mut out, mut err) = (vec![], vec![]);
    assert_eq!(crate::cli::main(&[], &mut out, &mut err), None, "no arguments: the module");
    assert_eq!(crate::cli::main(&["--version".into()], &mut out, &mut err), Some(0));
    assert!(String::from_utf8_lossy(&out).starts_with(&format!("wittycd {}", env!("CARGO_PKG_VERSION"))));
    assert_eq!(crate::cli::main(&["nope".into()], &mut out, &mut err), Some(2), "anything it doesn't know prints the usage");
    assert!(String::from_utf8_lossy(&err).contains("Usage: wittycd"));
    // The module builds, with its routes, and answers its source and check.
    let module = crate::module(Arc::new(State::default()));
    drop(module);
    let _ = routes::router(Arc::new(State::default()));
}

/// BIM-238: a sheet's sound file the engine can't read (MP3 and so on) is made into FLAC of CD audio
/// by the host, from that one file of the item, into the module's data folder.
#[test]
fn foreign_audio_is_asked_for_as_cd_flac_in_the_data_folder() {
    let rel = crate::host::foreign_name("7", 1, "Album.mp3");
    let sent = serde_json::to_value(crate::host::foreign_request("7", 1, &rel)).unwrap();
    assert_eq!(sent["item"], "7");
    assert_eq!(sent["file"], 1);
    assert_eq!(sent["profile"], "audio-file");
    assert_eq!(sent["output"], json!({"format": "flac", "sampleRate": 44100, "bits": 16, "channels": 2, "to": format!("data:{rel}")}));
    assert!(rel.starts_with("cuesheets/") && rel.ends_with(".flac"), "{rel}");
    assert_ne!(rel, crate::host::foreign_name("7", 2, "Album.mp3"), "each file has its own FLAC");
}

/// A sheet whose audio is in a folder of its own opens by the item files' paths.
#[test]
fn a_sheets_audio_in_a_folder_is_found_by_its_path() {
    let (mut item, _) = super::util::disc_item("9", false);
    let cue = super::util::CUE.replace("FILE \"Album.bin\"", "FILE \"audio/Album.bin\"");
    let bin = super::util::tone(0, super::util::SECTORS);
    let mem = Arc::new(super::util::Mem {
        files: vec![("Album.cue".into(), cue.into_bytes()), ("audio/Album.bin".into(), bin)],
        ..Default::default()
    });
    item.files[1].path = "audio/Album.bin".into();
    item.files[1].size = mem.files[1].1.len() as i64;
    item.files[0].size = mem.files[0].1.len() as i64;
    assert_eq!(crate::discs::files_of(&item)[1].name, "audio/Album.bin");
    let disc = crate::discs::Discs::default().open(&item, mem, None, None).unwrap();
    assert_eq!(disc.audio_tracks().len(), 3);
}
