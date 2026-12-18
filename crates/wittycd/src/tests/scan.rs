// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The scan's claim of sheetless `.iso` and `.img` images (LIB-022), read by range as through the
//! host's `readScanFile`.

use super::util::tone;
use crate::scan::{SCAN_READ_MAX, ScanRead, identify};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use witty::module::Identify;

/// A file in memory, counting what was read of it and refusing any part over the host's limit.
struct Mem {
    bytes: Vec<u8>,
    read: AtomicU64,
}

impl ScanRead for Mem {
    fn read(&self, off: u64, len: u64) -> io::Result<Vec<u8>> {
        assert!(len <= SCAN_READ_MAX, "asked for {len} bytes in one part");
        self.read.fetch_add(len, Ordering::Relaxed);
        let from = (off as usize).min(self.bytes.len());
        let to = (from + len as usize).min(self.bytes.len());
        Ok(self.bytes[from..to].to_vec())
    }
}

/// Whether the scan claims `bytes` named `path`, and how many bytes it read to say so.
fn claims(path: &str, bytes: Vec<u8>) -> (bool, u64) {
    let size = bytes.len() as i64;
    let mem = Arc::new(Mem { bytes, read: AtomicU64::new(0) });
    let i = Identify { library: "1".into(), kind: "music".into(), path: path.into(), size: Some(size), ..Default::default() };
    let got = identify(&i, Some(mem.clone()));
    (got.claim, mem.read.load(Ordering::Relaxed))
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
        b[at] = 0;
        b[at + 1..at + 11].fill(0xff);
        b[at + 11] = 0;
        b[at + 15] = 1;
    }
    b
}

#[test]
fn an_iso_or_img_of_only_cd_audio_is_an_audio_cd() {
    for name in ["Band - Album.iso", "Band - Album.img", "a/b/LOUD.ISO"] {
        let (claim, read) = claims(name, tone(0, 600));
        assert!(claim, "{name}");
        assert!(read < 2 << 20, "{name}: read {read} bytes of a {} byte file", 600 * 2352);
    }
    let i = Identify {
        library: "1".into(),
        kind: "music".into(),
        path: "Band - Album.iso".into(),
        size: Some(600 * 2352),
        ..Default::default()
    };
    let mem = Arc::new(Mem { bytes: tone(0, 600), read: AtomicU64::new(0) });
    let got = identify(&i, Some(mem));
    assert_eq!((got.title.as_deref(), got.kind.as_deref()), (Some("Album"), Some("cd")));
}

#[test]
fn a_data_or_dvd_iso_is_left_to_others() {
    // A file system of 2048-byte sectors, the size of a CD or of a DVD.
    assert!(!claims("data.iso", file_system(400)).0);
    assert!(!claims("data.img", file_system(400)).0, "a .img of a file system isn't a CD's");
    // Raw data sectors in a .iso aren't audio.
    assert!(!claims("raw.iso", raw_data(300)).0);
    // Silence or noise that doesn't sound like audio isn't taken as a CD from a .iso.
    assert!(!claims("quiet.iso", vec![0u8; 300 * 2352]).0);
    // Not whole sectors of CD audio: never read.
    let (claim, read) = claims("odd.iso", vec![7u8; 300 * 2352 + 5]);
    assert!(!claim && read == 0);
}

#[test]
fn an_img_of_raw_cd_sectors_stays_with_its_sheet() {
    // A CloneCD .img of a data or mixed disc: raw sectors, kept with its .ccd.
    assert!(claims("Game.img", raw_data(300)).0);
    // One the engine can't make out is still a CD's by its name.
    assert!(claims("quiet.img", vec![0u8; 300 * 2352]).0);
}

#[test]
fn an_image_bigger_than_any_cd_is_not_read() {
    // Bigger than 450000 sectors of 2448 bytes: a DVD or Blu-ray. Only its size is looked at.
    let i = |path: &str| Identify {
        library: "1".into(),
        kind: "discs".into(),
        path: path.into(),
        size: Some(4_700_000_000),
        ..Default::default()
    };
    struct Never;
    impl ScanRead for Never {
        fn read(&self, _: u64, _: u64) -> io::Result<Vec<u8>> {
            panic!("a DVD-sized file was read")
        }
    }
    assert!(!identify(&i("film.iso"), Some(Arc::new(Never))).claim);
    assert!(!identify(&i("film.img"), Some(Arc::new(Never))).claim);
}

#[test]
fn a_bin_and_sheets_are_still_claimed_by_name() {
    struct Never;
    impl ScanRead for Never {
        fn read(&self, _: u64, _: u64) -> io::Result<Vec<u8>> {
            panic!("read a file judged by its name")
        }
    }
    for name in ["a.bin", "a.cue", "a.toc", "a.ccd", "a.nrg", "a.chd"] {
        let i = Identify { library: "1".into(), kind: "music".into(), path: name.into(), size: Some(10), ..Default::default() };
        assert!(identify(&i, Some(Arc::new(Never))).claim, "{name}");
    }
}

#[test]
fn a_failed_read_leaves_an_iso_and_keeps_an_img() {
    struct Broken;
    impl ScanRead for Broken {
        fn read(&self, _: u64, _: u64) -> io::Result<Vec<u8>> {
            Err(io::Error::other("the host said no"))
        }
    }
    let i = |path: &str| Identify {
        library: "1".into(),
        kind: "music".into(),
        path: path.into(),
        size: Some(600 * 2352),
        ..Default::default()
    };
    assert!(!identify(&i("a.iso"), Some(Arc::new(Broken))).claim);
    assert!(identify(&i("a.img"), Some(Arc::new(Broken))).claim);
}

#[test]
fn a_long_read_is_made_of_parts_the_host_allows() {
    use crate::scan::ScanSrc;
    use witty_disc_image::fs::ReadAt;
    let bytes: Vec<u8> = (0..(3 << 20) + 100).map(|i| (i % 251) as u8).collect();
    let mem = Arc::new(Mem { bytes: bytes.clone(), read: AtomicU64::new(0) });
    let src = ScanSrc(mem.clone());
    // Parts of at most 1 MiB (asserted in `Mem`), put back together in order.
    let mut buf = vec![0u8; 3 << 20];
    assert_eq!(src.read_at(&mut buf, 50).unwrap(), 3 << 20);
    assert_eq!(buf[..], bytes[50..50 + (3 << 20)]);
    // At the end, fewer bytes; past it, none.
    assert_eq!(src.read_at(&mut buf, (3 << 20) + 90).unwrap(), 10);
    assert_eq!(src.read_at(&mut buf, 4 << 20).unwrap(), 0);
}
