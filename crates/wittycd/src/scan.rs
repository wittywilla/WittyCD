// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The library scan: which files are audio CD images (`scanIdentify`), and what a disc says about
//! itself (`scanDescribe`).

use std::{path::Path, sync::Arc};
use witty::module::{Artwork, Described, Identified, Identify};
use witty_disc_image::{
    Disc, MAX_SECTORS, SECTOR_BYTES,
    fs::range::{RangeFs, RangeSource, relative},
    sheet_files,
};

/// File name endings a scan sends here, as `witty.json` lists them.
pub const EXTENSIONS: &[&str] = &[".cue", ".toc", ".ccd", ".mds", ".nrg", ".chd", ".iso", ".img", ".bin"];

/// The most files a claim may list beside the one sent, as the host takes them.
pub const MAX_FILES: usize = 64;

/// Images that are one file of sectors with no sheet: a sheet's data file, or a disc of its own.
const BARE: &[&str] = &[".iso", ".img", ".bin"];

/// Whether a file is named like a disc image or its sheet.
pub fn is_image(path: &str) -> bool {
    EXTENSIONS.contains(&extension(path).as_str())
}

fn extension(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
    name.rfind('.').map_or(String::new(), |i| name[i..].to_string())
}

/// The kinds of library a scan of which looks for audio CDs, as `witty.json` lists them. A CD image among films is
/// music too: one nobody claims the server names itself, and then it plays as a song instead of in the CD player.
pub const LIBRARY_KINDS: &[&str] = &["music", "discs", "movies", "shows", "anime", "videos"];

/// Whether a file of this library is one to look at.
pub fn wanted(i: &Identify) -> bool {
    let name = Path::new(&i.path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    (i.kind.is_empty() || LIBRARY_KINDS.contains(&i.kind.as_str())) && !name.starts_with("._") && is_image(&i.path)
}

/// Whether a file is an audio CD, judged by what it holds (LIB-022). `src` reads the library's
/// files by range: the host's `readScanFile`, which serves the file sent and the files beside it.
///
/// - A sheet or container (.cue .toc .ccd .mds .nrg .chd) is opened as a disc, reading the sheet
///   and as little of its data files as that takes. It is claimed when it plays as an audio CD: a
///   DVD's or a data disc's sheet is left to the other disc modules, and a cue sheet over separate
///   compressed songs is a rip's notes, whose songs the host scans as songs. A claim lists the
///   data files the sheet names (`files`, as the sheet spells them, beside it, at most
///   [`MAX_FILES`]), so the host makes one item of them, the sheet first, and doesn't scan them on
///   their own.
/// - A `.iso`, `.img` or `.bin` sent on its own is claimed only when it holds CD audio and nothing
///   else, read as an image with no sheet. A file that can't be whole sectors of CD audio isn't
///   read at all, so a DVD or Blu-ray costs the scan nothing. One a sheet names comes with the
///   sheet's claim.
///
/// A file that can't be read isn't claimed.
pub fn identify(i: &Identify, src: Arc<dyn RangeSource>) -> Identified {
    if !wanted(i) {
        return Identified::default();
    }
    let Some(rel) = relative(&RangeFs::path_of(&i.path)) else {
        return Identified::default();
    };
    let fs = Arc::new(RangeFs::new(src.clone()));
    let path = RangeFs::path_of(&rel);
    let files = if BARE.contains(&extension(&rel).as_str()) {
        let fits = i.size.is_some_and(|n| n > 0 && n % SECTOR_BYTES == 0 && n <= MAX_SECTORS * SECTOR_BYTES);
        if !fits || !Disc::open(fs, &path).is_ok_and(|d| !d.tracks.is_empty() && d.tracks.iter().all(|t| t.audio)) {
            return Identified::default();
        }
        Vec::new()
    } else {
        let (names, is_image) = sheet_files(fs.as_ref(), &path);
        if !is_image || Disc::open_audio(fs.clone(), &path).is_err() {
            return Identified::default();
        }
        let folder = Path::new(&rel).parent().map(Path::to_path_buf).unwrap_or_default();
        let mut files: Vec<String> = Vec::new();
        for f in names.iter().filter_map(|p| relative(p)) {
            let beside = Path::new(&f).parent().is_some_and(|p| p == folder);
            if beside && f != rel && !files.contains(&f) && files.len() < MAX_FILES {
                files.push(f);
            }
        }
        files
    };
    let name = Path::new(&rel).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let title = match stem.split_once(" - ") {
        Some((_, b)) if !b.trim().is_empty() => b.trim().to_string(),
        _ => stem.to_string(),
    };
    let artwork = cover_beside(src.as_ref(), &rel, stem).map(|poster| Artwork { poster: Some(poster), ..Artwork::default() });
    let kind = Some(crate::routes::KIND.to_string());
    Identified { claim: true, kind: kind.clone(), module_kind: kind, title: Some(title), group: None, files, artwork }
}

/// The name of the cover picture beside a disc, if there is one: named after the disc, else as covers
/// usually are. Only a picture's first bytes are read.
fn cover_beside(src: &dyn RangeSource, rel: &str, stem: &str) -> Option<String> {
    [stem, "cover", "folder", "front"].iter().flat_map(|name| [".jpg", ".png"].map(|end| format!("{name}{end}"))).find(|name| {
        // The host's paths are written with "/" on every system.
        let path = rel.rsplit_once('/').map_or_else(|| name.clone(), |(folder, _)| format!("{folder}/{name}"));
        src.read_range(&path, 0, 12).is_ok_and(|r| wittycd_lookup::poster_type(&r.bytes).is_some())
    })
}

/// What a disc says about itself, for the library.
pub fn describe(d: &witty_disc_image::Disc) -> Described {
    let mut fields = std::collections::BTreeMap::new();
    let toc = d.toc();
    fields.insert("wittycd.discId".into(), serde_json::json!(toc.music_brainz_id()));
    fields.insert("wittycd.cddbId".into(), serde_json::json!(toc.cddb_id()));
    fields.insert("wittycd.format".into(), serde_json::json!(d.format));
    fields.insert("wittycd.audioTracks".into(), serde_json::json!(d.audio_tracks().len()));
    fields.insert("wittycd.durationSec".into(), serde_json::json!(d.duration_sec()));
    if !d.text.performer.is_empty() {
        fields.insert("wittycd.artist".into(), serde_json::json!(d.text.performer));
    }
    let year = d.date.get(..4).and_then(|y| y.parse::<i64>().ok()).filter(|y| *y >= 1000);
    Described { title: Some(d.text.title.clone()).filter(|t| !t.is_empty()), year, fields }
}
