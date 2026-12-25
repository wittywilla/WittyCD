// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The library scan through a real host: the module, run as the host runs it, reads a file's bytes
//! with `readScanFile` to say whether it is an audio CD (LIB-022), a sheet's image beside it
//! included; the item the host makes of a sheet and its image plays; the page command answers.

use axum::{body::Body, http::Request};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
use witty::module::CommandRequest;
use witty_host::{Options, WittyHost};

/// Sectors of a steady tone, as CD audio.
fn tone(sectors: usize) -> Vec<u8> {
    let mut out = vec![0u8; sectors * 2352];
    for i in 0..sectors * 588 {
        let at = i as f64 / 44100.0;
        let l = (9000.0 * (2.0 * std::f64::consts::PI * 440.0 * at).sin()) as i16;
        let r = (9000.0 * (2.0 * std::f64::consts::PI * 440.0 * at).cos()) as i16;
        out[i * 4..i * 4 + 2].copy_from_slice(&l.to_le_bytes());
        out[i * 4 + 2..i * 4 + 4].copy_from_slice(&r.to_le_bytes());
    }
    out
}

/// Sectors of 2048 bytes with an ISO 9660 volume descriptor at sector 16.
fn file_system(sectors: usize) -> Vec<u8> {
    let mut b = vec![0u8; sectors * 2048];
    b[16 * 2048] = 1;
    b[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
    b
}

/// Raw Mode 1 data sectors of 2352 bytes.
fn raw_data(sectors: usize) -> Vec<u8> {
    let mut b = vec![0u8; sectors * 2352];
    for s in 0..sectors {
        b[s * 2352 + 1..s * 2352 + 11].fill(0xff);
        b[s * 2352 + 15] = 1;
    }
    b
}

/// The module's own manifest and documents, in a folder of their own, so the host writes nothing
/// into the source tree.
fn module_dir() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("docs")).unwrap();
    std::fs::create_dir_all(dir.path().join("licenses")).unwrap();
    for f in ["witty.json", "api.json", "settings.json", "screens.json", "docs/description.md", "icon.svg", "licenses/react.txt"] {
        std::fs::copy(root.join(f), dir.path().join(f)).unwrap();
    }
    let view = dir.path().join("web/built/player");
    std::fs::create_dir_all(&view).unwrap();
    std::fs::write(view.join("index.html"), "<!doctype html>").unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sheetless_image_is_read_through_the_host_to_tell_an_audio_cd() {
    let dir = module_dir();
    let c = witty_manifest::check(dir.path(), None);
    assert!(c.found.is_empty(), "{}", c.found.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "));
    let commands = BTreeMap::from([("main".to_owned(), vec![env!("CARGO_BIN_EXE_wittycd").to_owned()])]);
    let h = WittyHost::start(Options::new(dir.path(), c.manifest.unwrap(), c.routes, commands)).unwrap();

    let audio = tone(600);
    let data = file_system(400);
    let sheet = b"FILE \"Band - Album.bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n".to_vec();
    h.scan_folder_file("1", "Band/Band - Album.bin", &audio);
    let files: [(&str, &[u8]); 5] = [
        ("Band/Band - Album.iso", &audio),
        ("Band/Band - Album.img", &audio),
        ("Data/disc.iso", &data),
        ("Data/disc.img", &data),
        ("Band/Band - Album.cue", &sheet),
    ];
    let found = h.scan_identify("1", "music", &files).await.unwrap();
    let claims: Vec<(&str, bool)> = files.iter().zip(&found).map(|((p, _), f)| (*p, f.claim)).collect();
    assert_eq!(
        claims,
        [
            ("Band/Band - Album.iso", true),
            ("Band/Band - Album.img", true),
            ("Data/disc.iso", false),
            ("Data/disc.img", false),
            ("Band/Band - Album.cue", true),
        ]
    );
    assert_eq!((found[0].title.as_deref(), found[0].kind.as_deref()), (Some("Album"), Some("cd")));
    assert_eq!(found[4].files, ["Band/Band - Album.bin"], "the sheet lists its image");

    // A CD image kept with films is a CD too; in a kind of library that isn't listed nothing is claimed.
    let movies = h.scan_identify("2", "movies", &[("film.iso", &audio)]).await.unwrap();
    assert!(movies[0].claim);
    let photos = h.scan_identify("2", "photos", &[("film.iso", &audio)]).await.unwrap();
    assert!(!photos[0].claim);
    h.stop().await;
}

/// A sheet sent with its image beside it, named in another case: the sheet claims it as it spells
/// it. The item the host makes of them, the sheet first, plays as a disc of two tracks, and the
/// page command gives it its own names back.
#[tokio::test(flavor = "multi_thread")]
async fn a_sheet_and_its_image_are_one_disc_that_plays() {
    let dir = module_dir();
    let c = witty_manifest::check(dir.path(), None);
    assert!(c.found.is_empty(), "{}", c.found.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "));
    let commands = BTreeMap::from([("main".to_owned(), vec![env!("CARGO_BIN_EXE_wittycd").to_owned()])]);
    let audio = tone(600);
    let sheet =
        b"TITLE \"Album\"\nFILE \"ALBUM.BIN\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    INDEX 01 00:04:00\n"
            .to_vec();
    let item = vec![("Band/Band - Album.cue".to_owned(), sheet.clone()), ("Band/album.bin".to_owned(), audio.clone())];
    // An id of its own: item_files gives a made-up item that is there only new files.
    let o = Options::new(dir.path(), c.manifest.unwrap(), c.routes, commands)
        .item_files("cd-album", "1", "cd", "Album", item)
        // As an item the scan claimed is kept: with the module, and its word for it.
        .identified_as("cd-album", "cd");
    let h = WittyHost::start(o).unwrap();

    h.scan_folder_file("1", "Band/album.bin", &audio);
    let data_sheet = b"FILE \"game.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n".to_vec();
    h.scan_folder_file("1", "Game/game.bin", &raw_data(300));
    let found = h.scan_identify("1", "music", &[("Band/Band - Album.cue", &sheet), ("Game/game.cue", &data_sheet)]).await.unwrap();
    assert!(found[0].claim, "{:?}", found[0]);
    assert_eq!(found[0].files, ["Band/ALBUM.BIN"], "as the sheet spells it");
    assert!(!found[1].claim, "a data disc's sheet is for the other disc modules");

    let admin = &witty_host::people()[0];
    let r = h.request(Some(admin), Request::get("/cds/cd-album").body(Body::empty()).unwrap()).await.unwrap();
    let status = r.status();
    let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["tracks"].as_array().map(Vec::len), Some(2), "{v}");

    let ask = CommandRequest {
        screen: "wittycd-identify".into(),
        section: Some("matches".into()),
        item: Some("cd-album".into()),
        params: [("release".to_owned(), json!(""))].into(),
    };
    let a = h.command(Some(admin), "identify", &ask).await.unwrap();
    assert_eq!(serde_json::to_value(&a).unwrap(), json!({"refresh": true}));

    // Robin has an hour of screen time. Playing the disc is a play session of theirs at the
    // server; when the hour is used up the server ends it, and asking again is refused.
    let robin = &witty_host::people()[2];
    let stream = || Request::get("/cds/cd-album/stream?format=pcm").body(Body::empty()).unwrap();
    let r = h.request(Some(robin), stream()).await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(h.plays().iter().any(|p| p.1 == robin.id), "a play of Robin's: {:?}", h.plays());
    drop(r);
    h.spend_screen_time(&robin.id, 3600.0);
    let mut status = 200;
    for _ in 0..50 {
        // The server tells the module with session.stopped, which arrives on its own time.
        status = match h.request(Some(robin), stream()).await {
            Ok(r) => r.status().as_u16(),
            Err(p) => p.status,
        };
        if status == 403 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(status, 403, "no screen time left");
    assert!(!h.plays().iter().any(|p| p.1 == robin.id));
    h.stop().await;
}
