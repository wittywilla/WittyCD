// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The library scan through a real host: the module, run as the host runs it, reads a sheetless
//! image's bytes with `readScanFile` to say whether it is an audio CD (LIB-022).

use std::{collections::BTreeMap, path::Path};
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

/// The module's own manifest and documents, in a folder of their own, so the host writes nothing
/// into the source tree.
fn module_dir() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("docs")).unwrap();
    for f in ["witty.json", "api.json", "settings.json", "screens.json", "docs/description.md"] {
        std::fs::copy(root.join(f), dir.path().join(f)).unwrap();
    }
    let view = dir.path().join("web/dist/player");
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
    assert_eq!(found[0].group, found[4].group, "the image and its sheet are one item");

    // In another kind of library nothing is read or claimed.
    let movies = h.scan_identify("2", "movies", &[("film.iso", &audio)]).await.unwrap();
    assert!(!movies[0].claim);
    h.stop().await;
}
