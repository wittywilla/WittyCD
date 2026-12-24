// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The scan's claim (LIB-022): every file judged by what it holds, read by range as through the
//! host's `readScanFile`, which serves the file sent and the plain files beside it.

use super::util::tone;
use crate::scan::identify;
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use witty::module::{Identified, Identify};
use witty_disc_image::fs::range::{RANGE_PART, RangePart, RangeSource};

/// A library folder in memory, served as the host serves a scan: the file sent and the files
/// directly beside it, a name matched exactly or else by the one file that differs only in ASCII
/// case, at most 1 MiB a call. It counts the bytes it gave.
#[derive(Default)]
struct Folder {
    files: BTreeMap<String, Vec<u8>>,
    sent: String,
    read: AtomicU64,
    broken: bool,
}

impl Folder {
    fn find(&self, path: &str) -> Option<&Vec<u8>> {
        let folder = |p: &str| Path::new(p).parent().map(Path::to_path_buf);
        if folder(path) != folder(&self.sent) {
            return None;
        }
        if let Some(b) = self.files.get(path) {
            return Some(b);
        }
        let mut same = self.files.iter().filter(|(k, _)| folder(k) == folder(path) && k.eq_ignore_ascii_case(path));
        match (same.next(), same.next()) {
            (Some((_, b)), None) => Some(b),
            _ => None,
        }
    }
}

impl RangeSource for Folder {
    fn read_range(&self, path: &str, off: u64, len: u64) -> io::Result<RangePart> {
        assert!(len <= RANGE_PART, "asked for {len} bytes in one part");
        if self.broken {
            return Err(io::Error::other("the host said no"));
        }
        let b = self.find(path).ok_or(io::ErrorKind::NotFound)?;
        let from = (off as usize).min(b.len());
        let to = (from + len as usize).min(b.len());
        self.read.fetch_add((to - from) as u64, Ordering::Relaxed);
        Ok(RangePart { bytes: b[from..to].to_vec(), total: b.len() as u64 })
    }
}

/// What the scan answers for `sent` in a folder of `files`, and how many bytes it read to say so.
fn scan(kind: &str, sent: &str, files: &[(&str, Vec<u8>)]) -> (Identified, u64) {
    let folder =
        Arc::new(Folder { files: files.iter().map(|(n, b)| (n.to_string(), b.clone())).collect(), sent: sent.into(), ..Folder::default() });
    let size = folder.find(sent).map(|b| b.len() as i64);
    let i = Identify { library: "1".into(), kind: kind.into(), path: sent.into(), size, ..Default::default() };
    let got = identify(&i, folder.clone());
    (got, folder.read.load(Ordering::Relaxed))
}

fn claims(sent: &str, files: &[(&str, Vec<u8>)]) -> bool {
    scan("music", sent, files).0.claim
}

/// Sectors of 2048 bytes with an ISO 9660 volume descriptor at sector 16.
fn file_system(sectors: usize) -> Vec<u8> {
    let mut b = vec![0u8; sectors * 2048];
    b[16 * 2048] = 1;
    b[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
    b
}

/// Raw Mode 1 sectors of 2352 bytes: sync, header, then user data.
fn raw_data(sectors: usize) -> Vec<u8> {
    let mut b = vec![0u8; sectors * 2352];
    for s in 0..sectors {
        let at = s * 2352;
        b[at + 1..at + 11].fill(0xff);
        b[at + 15] = 1;
    }
    b
}

/// A cue sheet of one file and these tracks: (mode, start in sectors).
fn cue(file: &str, tracks: &[(&str, i64)]) -> Vec<u8> {
    let mut s = format!("PERFORMER \"Band\"\nTITLE \"Album\"\nFILE \"{file}\" BINARY\n");
    for (n, (mode, at)) in tracks.iter().enumerate() {
        s += &format!("  TRACK {:02} {mode}\n    INDEX 01 {:02}:{:02}:{:02}\n", n + 1, at / 4500, at / 75 % 60, at % 75);
    }
    s.into_bytes()
}

#[test]
fn a_sheetless_image_of_only_cd_audio_is_an_audio_cd() {
    for name in ["Band - Album.iso", "Band - Album.img", "a/b/LOUD.ISO", "Band - Album.bin"] {
        let (got, read) = scan("music", name, &[(name, tone(0, 600))]);
        assert!(got.claim, "{name}");
        assert!(got.files.is_empty() && got.group.is_none(), "{name}: {got:?}");
        // What it reads doesn't grow with the image: twice the disc costs no more, and a few
        // blocks at its start and end are all it reads.
        let (big, at_big) = scan("music", name, &[(name, tone(0, 6000))]);
        let (bigger, at_bigger) = scan("music", name, &[(name, tone(0, 12000))]);
        assert!(big.claim && bigger.claim, "{name}");
        eprintln!("scan read {name}: {read} bytes of {}, {at_big} of {}, {at_bigger} of {}", 600 * 2352, 6000 * 2352, 12000 * 2352);
        assert!(at_bigger <= at_big && at_bigger < 4 << 20, "{name}: read {at_big} bytes of an image, {at_bigger} of one twice the size");
    }
    let (got, _) = scan("discs", "Band - Album.iso", &[("Band - Album.iso", tone(0, 600))]);
    assert_eq!((got.title.as_deref(), got.kind.as_deref()), (Some("Album"), Some("cd")));
    assert_eq!(got.module_kind.as_deref(), Some("cd"), "WittyCD's own word, which the host keeps");
}

/// The cover beside a disc is its picture: one named after the disc first, and only a real picture.
#[test]
fn the_cover_beside_a_disc_is_its_picture() {
    let poster = |files: &[(&str, Vec<u8>)]| scan("music", "a/Album.iso", files).0.artwork.and_then(|a| a.poster);
    let jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0];
    let disc = ("a/Album.iso", tone(0, 600));
    assert_eq!(poster(std::slice::from_ref(&disc)), None);
    assert_eq!(poster(&[disc.clone(), ("a/cover.jpg", jpg.clone())]).as_deref(), Some("cover.jpg"));
    assert_eq!(poster(&[disc.clone(), ("a/cover.jpg", jpg.clone()), ("a/Album.jpg", jpg.clone())]).as_deref(), Some("Album.jpg"));
    assert_eq!(poster(&[disc.clone(), ("a/cover.jpg", b"<html>not one</html>".to_vec())]), None);
    assert_eq!(poster(&[disc, ("cover.jpg", jpg)]), None, "another folder's");
}

#[test]
fn a_data_or_dvd_image_is_left_to_others() {
    for name in ["data.iso", "data.img", "data.bin"] {
        assert!(!claims(name, &[(name, file_system(400))]), "{name}: a file system");
        assert!(!claims(name, &[(name, raw_data(300))]), "{name}: raw data sectors");
    }
    assert!(!claims("quiet.iso", &[("quiet.iso", vec![0u8; 300 * 2352])]), "silence doesn't sound like audio");
    // Not whole sectors of CD audio: never read.
    let (got, read) = scan("music", "odd.iso", &[("odd.iso", vec![7u8; 300 * 2352 + 5])]);
    assert!(!got.claim && read == 0);
}

#[test]
fn an_image_bigger_than_any_cd_is_not_read() {
    struct Never;
    impl RangeSource for Never {
        fn read_range(&self, _: &str, _: u64, _: u64) -> io::Result<RangePart> {
            panic!("a DVD-sized file was read")
        }
    }
    for path in ["film.iso", "film.img", "film.bin"] {
        let i = Identify { library: "1".into(), kind: "discs".into(), path: path.into(), size: Some(4_700_000_000), ..Default::default() };
        assert!(!identify(&i, Arc::new(Never)).claim, "{path}");
    }
}

#[test]
fn a_sheet_of_an_audio_cd_lists_its_image_as_it_spells_it() {
    // The sheet names its image in capitals; the file on the disk is in lower case.
    let files = [("Band/Band - Album.cue", cue("ALBUM.BIN", &[("AUDIO", 0), ("AUDIO", 300)])), ("Band/album.bin", tone(0, 600))];
    let (got, read) = scan("music", "Band/Band - Album.cue", &files);
    assert!(got.claim, "{got:?}");
    assert_eq!((got.kind.as_deref(), got.title.as_deref()), (Some("cd"), Some("Album")));
    assert_eq!(got.files, ["Band/ALBUM.BIN"], "the sheet's spelling, beside it; the host finds the real name");
    assert!(got.group.is_none(), "the files make the item, not a group");
    let (_, at_big) = scan("music", "Band/Band - Album.cue", &[files[0].clone(), ("Band/album.bin", tone(0, 6000))]);
    let (_, at_bigger) = scan("music", "Band/Band - Album.cue", &[files[0].clone(), ("Band/album.bin", tone(0, 12000))]);
    eprintln!("scan read a sheet: {read} bytes with a small image, {at_big} with a big one, {at_bigger} with one twice that");
    assert!(
        at_bigger <= at_big && at_bigger < 4 << 20,
        "read {at_big} bytes to judge a sheet of an image, {at_bigger} of one twice the size"
    );
    // A mixed disc (audio, then data) is still an audio CD.
    let mixed = [("m.cue", cue("m.bin", &[("AUDIO", 0), ("MODE1/2352", 300)])), ("m.bin", [tone(0, 300), raw_data(300)].concat())];
    assert_eq!(scan("music", "m.cue", &mixed).0.files, ["m.bin"]);
}

#[test]
fn a_sheet_of_a_data_disc_or_of_songs_is_not_claimed() {
    // Only data: a CD-ROM's or a game's sheet, for the other disc modules.
    let data = [("g.cue", cue("g.bin", &[("MODE1/2352", 0)])), ("g.bin", raw_data(300))];
    assert!(!claims("g.cue", &data));
    // A rip's notes over separately compressed songs: the host scans the songs as songs.
    let notes =
        "FILE \"01.mp3\" MP3\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\nFILE \"02.mp3\" MP3\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";
    let songs = [("r.cue", notes.as_bytes().to_vec()), ("01.mp3", vec![0xff; 4000]), ("02.mp3", vec![0xff; 4000])];
    assert!(!claims("r.cue", &songs));
    // A sheet whose image isn't there, or two files that differ only in case: nothing to play.
    assert!(!claims("lost.cue", &[("lost.cue", cue("lost.bin", &[("AUDIO", 0)]))]));
    let two = [("x.cue", cue("T.BIN", &[("AUDIO", 0)])), ("t.bin", tone(0, 300)), ("T.bin", tone(0, 300))];
    assert!(!claims("x.cue", &two));
}

#[test]
fn a_file_that_cant_be_read_is_not_claimed() {
    let folder = Arc::new(Folder { sent: "a.cue".into(), broken: true, ..Folder::default() });
    for path in ["a.cue", "a.iso", "a.img", "a.bin", "a.nrg", "a.chd", "a.ccd", "a.toc", "a.mds"] {
        let i = Identify { library: "1".into(), kind: "music".into(), path: path.into(), size: Some(600 * 2352), ..Default::default() };
        assert!(!identify(&i, folder.clone()).claim, "{path}");
    }
}

#[test]
fn only_libraries_that_hold_discs_and_disc_files_are_looked_at() {
    let files = [("a.cue", cue("a.bin", &[("AUDIO", 0)])), ("a.bin", tone(0, 300)), ("._a.cue", vec![0; 10]), ("a.txt", vec![0; 10])];
    assert!(scan("", "a.cue", &files).0.claim);
    assert!(scan("discs", "a.cue", &files).0.claim);
    assert!(scan("movies", "a.cue", &files).0.claim);
    let (got, read) = scan("photos", "a.cue", &files);
    assert!(!got.claim && read == 0, "another kind of library");
    assert!(!claims("._a.cue", &files), "a resource fork isn't a disc");
    assert!(!claims("a.txt", &files));
    assert!(!claims("../a.cue", &files), "outside the library");
}
