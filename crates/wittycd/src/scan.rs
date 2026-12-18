// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The library scan: which files are audio CD images (`scanIdentify`), and what a disc says about
//! itself (`scanDescribe`).

use std::path::Path;
use witty::module::{Described, Identified, Identify};

/// File name endings a scan sends here, as `witty.json` lists them.
pub const EXTENSIONS: &[&str] = &[".cue", ".toc", ".ccd", ".nrg", ".chd", ".iso", ".img", ".bin"];

/// The group of a file: its folder and name without the ending, so that a sheet and the image of
/// the same name become one item.
pub fn group_of(path: &str) -> String {
    let p = Path::new(path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
    let dir = p.parent().and_then(|d| d.to_str()).unwrap_or_default();
    format!("cd:{dir}/{stem}")
}

/// Whether a file is a disc, and which.
///
/// A sheet or container (.cue .toc .ccd .nrg .chd) is a disc. A raw `.img` or `.bin` is taken in the
/// same group as a sheet of its name, so the two are one item. A `.iso` is left to the host and the
/// other disc modules, as it is far more often a DVD or a data disc.
///
/// An answer may also claim the files a sheet names (`files`, at most 64), but the identify call
/// doesn't let a module read the sheet, so which those are isn't known here: the group joins a sheet
/// and its image of the same name instead, and a cue sheet's per-track WAV files are scanned as songs,
/// as the host would anyway.
pub fn identify(i: &Identify) -> Identified {
    let name = Path::new(&i.path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.starts_with("._") {
        return Identified::default();
    }
    let lower = name.to_lowercase();
    let ext = lower.rfind('.').map_or("", |i| &lower[i..]);
    // A .iso is listed for the scan to send, but left to the host and the other disc modules.
    let claim = ext != ".iso" && EXTENSIONS.contains(&ext);
    if !claim || !matches!(i.kind.as_str(), "music" | "discs" | "") {
        return Identified::default();
    }
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let title = match stem.split_once(" - ") {
        Some((_, b)) if !b.trim().is_empty() => b.trim().to_string(),
        _ => stem.to_string(),
    };
    Identified {
        claim: true,
        kind: Some(crate::routes::KIND.into()),
        title: Some(title),
        group: Some(group_of(&i.path)),
        files: Vec::new(),
    }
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
