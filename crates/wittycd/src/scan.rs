// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The library scan: which files are audio CD images (`scanIdentify`), and what a disc says about
//! itself (`scanDescribe`).

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};
use witty::module::{Described, Identified, Identify};
use witty_disc_image::{
    Disc, MAX_SECTORS, SECTOR_BYTES,
    fs::{Entry, Fs, Meta, ReadAt, Src},
};

/// File name endings a scan sends here, as `witty.json` lists them.
pub const EXTENSIONS: &[&str] = &[".cue", ".toc", ".ccd", ".nrg", ".chd", ".iso", ".img", ".bin"];

/// The most the host gives in one `readScanFile` answer.
pub const SCAN_READ_MAX: u64 = 1 << 20;

/// The group of a file: its folder and name without the ending, so that a sheet and the image of
/// the same name become one item.
pub fn group_of(path: &str) -> String {
    let p = Path::new(path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
    let dir = p.parent().and_then(|d| d.to_str()).unwrap_or_default();
    format!("cd:{dir}/{stem}")
}

/// Reads the file a scan asked about, by range: the host's `readScanFile`, or memory in tests.
pub trait ScanRead: Send + Sync {
    /// Up to `len` bytes from `off`, at most [`SCAN_READ_MAX`]; fewer only at the file's end.
    fn read(&self, off: u64, len: u64) -> io::Result<Vec<u8>>;
}

/// The largest a CD image can be: every sector with its subchannel.
const CD_IMAGE_MAX: i64 = MAX_SECTORS * 2448;

/// Which files a scan sends need their bytes looked at (LIB-022): a `.iso` or `.img` may be a DVD,
/// a Blu-ray or a data disc as well as a CD. Sheets and containers (.cue .toc .ccd .nrg .chd) and a
/// `.bin` (a sheet's image) are judged by their names.
pub fn needs_reading(i: &Identify) -> bool {
    matches!(extension(&i.path).as_str(), ".iso" | ".img") && wanted_kind(i)
}

fn extension(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
    name.rfind('.').map_or(String::new(), |i| name[i..].to_string())
}

fn wanted_kind(i: &Identify) -> bool {
    matches!(i.kind.as_str(), "music" | "discs" | "")
}

/// Whether a file is a disc, and which.
///
/// - A sheet or container (.cue .toc .ccd .nrg .chd) is a disc, and so is a `.bin`, a sheet's image.
/// - A `.iso` is one only when it holds CD audio and nothing else (LIB-022). Most are DVDs or data
///   discs, which are left to the host and the other disc modules.
/// - A `.img` is one unless it is plainly something else: bigger than any CD, or 2048-byte sectors of
///   a file system (a DVD, or a CD of only data). An image of raw CD sectors is often a sheet's (a
///   CloneCD `.ccd`), so it is kept with its sheet even when it holds data too.
///
/// `read` gives the bytes of a `.iso` or `.img` (`readScanFile`): the engine reads a few small parts
/// of it as a sheetless image. Without it a `.iso` isn't claimed and a `.img` is, by its name. A
/// claimed image joins the sheet of its name in one item, by the group.
///
/// An answer may also claim the files a sheet names (`files`, at most 64); the group joins a sheet
/// and its image of the same name instead, and a cue sheet's per-track WAV files are scanned as
/// songs, as the host would anyway.
pub fn identify(i: &Identify, read: Option<Arc<dyn ScanRead>>) -> Identified {
    let name = Path::new(&i.path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.starts_with("._") || !wanted_kind(i) {
        return Identified::default();
    }
    let ext = extension(&i.path);
    let claim = match ext.as_str() {
        ".iso" => read.is_some_and(|r| holds_only_audio(&i.path, i.size, r)),
        ".img" => read.is_none_or(|r| may_be_cd(&i.path, i.size, r)),
        e => EXTENSIONS.contains(&e),
    };
    if !claim {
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

/// Whether a sheetless image is CD audio and nothing else. A file that can't be whole sectors of
/// CD audio isn't read at all, so a DVD or Blu-ray costs the scan nothing.
pub fn holds_only_audio(path: &str, size: Option<i64>, read: Arc<dyn ScanRead>) -> bool {
    let Some(size) = size.filter(|&n| n > 0 && n % SECTOR_BYTES == 0 && n <= MAX_SECTORS * SECTOR_BYTES) else {
        return false;
    };
    open_bare(path, size, read).is_ok_and(|d| !d.tracks.is_empty() && d.tracks.iter().all(|t| t.audio))
}

/// Whether a `.img` may be a CD's: not bigger than one, and not 2048-byte sectors of a file system.
/// One the engine can't make out at all is still taken, as it was by its name.
fn may_be_cd(path: &str, size: Option<i64>, read: Arc<dyn ScanRead>) -> bool {
    let Some(size) = size else { return true };
    if size <= 0 || size > CD_IMAGE_MAX {
        return false;
    }
    !matches!(open_bare(path, size, read), Ok(d) if d.format == "iso")
}

/// Opens the one file as an image with no sheet beside it.
fn open_bare(path: &str, size: i64, read: Arc<dyn ScanRead>) -> witty_disc_image::Result<Disc> {
    let name = PathBuf::from("/scan").join(Path::new(path).file_name().unwrap_or_default());
    let fs = Arc::new(ScanFs { name: name.clone(), size: size.unsigned_abs(), src: Arc::new(ScanSrc(read)) });
    Disc::open(fs, &name)
}

/// The one file of a scan as a folder holding only it.
struct ScanFs {
    name: PathBuf,
    size: u64,
    src: Arc<ScanSrc>,
}

impl Fs for ScanFs {
    fn stat(&self, path: &Path) -> io::Result<Meta> {
        if path == self.name {
            return Ok(Meta { is_file: true, len: self.size, ..Meta::default() });
        }
        Err(io::ErrorKind::NotFound.into())
    }
    fn lstat(&self, path: &Path) -> io::Result<Meta> {
        self.stat(path)
    }
    fn open(&self, path: &Path) -> io::Result<Src> {
        self.stat(path)?;
        Ok(self.src.clone())
    }
    fn read_dir(&self, _: &Path) -> io::Result<Vec<Entry>> {
        Err(io::ErrorKind::NotFound.into())
    }
    fn real_path(&self, path: &Path) -> io::Result<PathBuf> {
        self.stat(path).map(|_| path.to_path_buf())
    }
}

/// The file's bytes, read in parts of at most [`SCAN_READ_MAX`].
pub(crate) struct ScanSrc(pub(crate) Arc<dyn ScanRead>);

impl ReadAt for ScanSrc {
    fn read_at(&self, buf: &mut [u8], off: u64) -> io::Result<usize> {
        let mut done = 0;
        while done < buf.len() {
            let want = ((buf.len() - done) as u64).min(SCAN_READ_MAX);
            let got = self.0.read(off + done as u64, want)?;
            let n = got.len().min(buf.len() - done);
            buf[done..done + n].copy_from_slice(&got[..n]);
            done += n;
            if (n as u64) < want {
                break; // the file ends here
            }
        }
        Ok(done)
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
