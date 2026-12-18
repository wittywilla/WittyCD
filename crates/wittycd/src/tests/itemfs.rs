// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! An item's files read in blocks through a bounded cache, and the discs kept open.

use super::util::{Fake, Mem, SECTORS, disc_item};
use crate::{
    discs::{Discs, MAX_OPEN, image_of},
    itemfs::{BLOCK, CACHED_BLOCKS, File, ItemFs, ROOT},
};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};
use witty_disc_image::fs::Fs;

fn fs_of(mem: &Arc<Mem>) -> ItemFs {
    let files = mem.files.iter().enumerate().map(|(i, (n, b))| File { index: i as i64, name: n.clone(), size: b.len() as u64 }).collect();
    ItemFs::new(files, mem.clone(), None, None)
}

#[test]
fn files_are_read_in_blocks_through_a_bounded_cache() {
    let (_, mem) = disc_item("5", false);
    let fs = fs_of(&mem);
    let f = fs.open(&ItemFs::path_of("Album.bin")).unwrap();
    let mut got = vec![0u8; 100];
    // Small reads inside one block make one request.
    for off in [0u64, 1000, 5000, 100_000] {
        assert_eq!(f.read_at(&mut got, off).unwrap(), 100);
        assert_eq!(&got[..], &mem.files[1].1[off as usize..off as usize + 100]);
    }
    assert_eq!(mem.reads.load(Ordering::SeqCst), 1);
    // A read over a block's edge takes both, and never more than a block at once.
    assert_eq!(f.read_at(&mut got, BLOCK - 50).unwrap(), 100);
    assert_eq!(&got[..], &mem.files[1].1[(BLOCK - 50) as usize..(BLOCK + 50) as usize]);
    assert_eq!(mem.reads.load(Ordering::SeqCst), 2);
    assert!(mem.longest.load(Ordering::SeqCst) as u64 <= BLOCK);
    // Reading the whole file keeps only a few blocks, and the end is a short read.
    let size = mem.files[1].1.len() as u64;
    let mut all = vec![0u8; 64 << 10];
    let mut off = 0;
    while off < size {
        let n = f.read_at(&mut all, off).unwrap();
        assert!(n > 0);
        off += n as u64;
    }
    assert_eq!(f.read_at(&mut all, size).unwrap(), 0, "nothing past the end");
    assert_eq!(f.read_at(&mut all, size - 10).unwrap(), 10);
    // A block read lately is not asked for again, one read long ago is.
    let before = mem.reads.load(Ordering::SeqCst);
    f.read_at(&mut got, size - 10).unwrap();
    assert_eq!(mem.reads.load(Ordering::SeqCst), before, "the last block is still held");
    f.read_at(&mut got, 0).unwrap();
    assert_eq!(mem.reads.load(Ordering::SeqCst), before + 1, "the first was let go of: at most {CACHED_BLOCKS} blocks are held");
}

#[test]
fn the_item_is_a_folder_with_nothing_outside_it() {
    let (_, mem) = disc_item("5", false);
    let fs = fs_of(&mem);
    assert!(fs.stat(Path::new(ROOT)).unwrap().is_dir);
    assert!(fs.stat(&ItemFs::path_of("Album.cue")).unwrap().is_file);
    let names: Vec<String> = fs.read_dir(Path::new(ROOT)).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["Album.bin", "Album.cue"]);
    for outside in ["/etc/passwd", "/item/../etc/passwd", "/item/nothing", "relative.cue"] {
        assert!(fs.open(Path::new(outside)).is_err(), "{outside}");
    }
}

#[test]
fn the_image_of_an_item() {
    let f = |n: &str| File { index: 0, name: n.into(), size: 1 };
    assert_eq!(image_of(&[f("a.bin"), f("a.cue")]).unwrap().name, "a.cue", "the sheet over the raw image");
    assert_eq!(image_of(&[f("readme.txt"), f("a.bin")]).unwrap().name, "a.bin");
    assert_eq!(image_of(&[f("x.dat")]).unwrap().name, "x.dat");
    assert!(image_of(&[]).is_none());
}

#[test]
fn discs_stay_open_a_few_at_a_time() {
    let discs = Discs::default();
    assert!(discs.is_empty());
    let s = Fake::with_disc(1, false);
    let mem = s.mem.clone().unwrap();
    let mut first = None;
    for n in 0..=MAX_OPEN {
        let (item, _) = disc_item(&format!("d{n}"), false);
        let d = discs.open(&item, mem.clone(), None, None).unwrap();
        assert_eq!(d.audio_tracks().len(), 3);
        first.get_or_insert(d);
        assert!(discs.len() <= MAX_OPEN, "at most {MAX_OPEN} are open");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(discs.len(), MAX_OPEN);
    assert!(!discs.all().iter().any(|(id, _)| id == "d0"), "the one unused longest was let go of");
    // The one let go of is still alive for whoever holds it.
    assert_eq!(first.unwrap().audio_tracks().len(), 3);
    // The same item again is the same disc, as long as its files are as they were.
    let (item, _) = disc_item("d3", false);
    let a = discs.open(&item, mem.clone(), None, None).unwrap();
    let b = discs.open(&item, mem.clone(), None, None).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    let mut changed = item.clone();
    changed.files[1].size -= 2352;
    let c = discs.open(&changed, mem, None, None).unwrap();
    assert!(!Arc::ptr_eq(&a, &c), "a disc whose files changed is read afresh");
    assert_eq!(discs.sweep(), MAX_OPEN);
}

#[tokio::test]
async fn the_check_of_open_discs() {
    let st = Arc::new(crate::routes::State::default());
    let none = crate::routes::run_discs_check(&st).await;
    assert!(none.ok && none.detail.unwrap().contains("No audio CD is open"));
    let s = Fake::with_disc(1, false);
    crate::routes::do_get(&s, &st, "5").await.unwrap();
    let r = crate::routes::run_discs_check(&st).await;
    assert!(r.ok, "{r:?}");
    assert!(r.detail.unwrap().contains("(1)"));
    // A silent image is a problem, and the answer names the disc.
    let (item, mem) = disc_item("quiet", true);
    st.discs.open(&item, mem, None, None).unwrap();
    let r = crate::routes::run_discs_check(&st).await;
    assert!(!r.ok);
    assert!(r.detail.unwrap().starts_with("quiet: "));
    assert!(r.fix.is_some());
    let _ = SECTORS;
}

#[tokio::test]
async fn scan_identify_and_describe() {
    use crate::scan::{describe, group_of, identify};
    use witty::module::Identify;
    let i = |path: &str, kind: &str| {
        identify(&Identify { library: "1".into(), kind: kind.into(), path: path.into(), ..Default::default() }, None)
    };
    let a = i("Band/Band - Album.cue", "music");
    assert!(a.claim);
    assert_eq!((a.kind.as_deref(), a.title.as_deref()), (Some("cd"), Some("Album")));
    assert_eq!(a.group, Some(group_of("Band/Band - Album.bin")), "a sheet and its image are one item");
    assert!(i("x/a.CHD", "discs").claim && i("x/a.nrg", "").claim && i("x/a.bin", "music").claim);
    assert!(!i("x/a.iso", "music").claim, "a .iso that can't be read is left to the host");
    assert!(i("x/a.img", "music").claim, "a .img that can't be read is taken by its name");
    assert!(!i("x/._a.cue", "music").claim, "a resource fork isn't a disc");
    assert!(!i("x/a.cue", "movies").claim, "another kind of library");
    assert!(!i("x/a.txt", "music").claim);
    let (item, mem) = disc_item("5", false);
    let d = Discs::default().open(&item, mem, None, None).unwrap();
    let described = describe(&d);
    assert_eq!(described.title.as_deref(), Some("Test Pressing"));
    assert_eq!(described.fields["wittycd.audioTracks"], 3);
    assert_eq!(described.fields["wittycd.artist"], "The Generators");
    assert_eq!(described.fields["wittycd.format"], "cue");
}
