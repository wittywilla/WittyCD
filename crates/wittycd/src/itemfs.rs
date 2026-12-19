// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! An item's files as the engine's [`Fs`]: the host's `readItemFile` with Range (capability
//! `media.read`), in blocks of 256 KiB, through a small bounded cache.
//!
//! The item's files sit in one made-up folder, [`ROOT`], by name, so a sheet finds the files it
//! names beside it and nothing else: there is nothing outside the item to reach. A FLAC made for a
//! sheet's foreign sound file is in the module's data folder, and is opened from there.

use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use witty_disc_image::fs::{Entry, Fs, Meta, ReadAt, Src, StdFs};

/// The folder an item's files are in.
pub const ROOT: &str = "/item";

/// How much is read from the host at once.
pub const BLOCK: u64 = 256 << 10;

/// The blocks kept for one disc: 2 MiB.
pub const CACHED_BLOCKS: usize = 8;

/// Reads a range of one of an item's files. The host's `readItemFile`, or a stand-in in tests.
pub trait ReadFile: Send + Sync {
    /// Up to `len` bytes of the file at `index` from `off`. Fewer only at its end.
    fn read(&self, index: i64, off: u64, len: u64) -> io::Result<Vec<u8>>;
}

/// Makes the FLAC of a sheet's sound file the engine can't read: the host's `transcode` into the
/// module's data folder. Answers the FLAC's path on this computer.
pub trait Foreign: Send + Sync {
    /// The FLAC of the item file at `index`.
    fn flac(&self, index: i64, name: &str) -> Result<PathBuf, String>;
}

/// One of an item's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Its index for `readItemFile`.
    pub index: i64,
    /// Its name, or its path relative to the item with `/` between names.
    pub name: String,
    /// Its size.
    pub size: u64,
}

/// One block of a file: its (file index, block number), and the bytes.
type Block = ((i64, u64), Arc<Vec<u8>>);

struct Blocks {
    /// (file index, block number) and the bytes, newest last.
    kept: VecDeque<Block>,
}

/// An item's files.
pub struct ItemFs {
    files: Vec<File>,
    reader: Arc<dyn ReadFile>,
    foreign: Option<Arc<dyn Foreign>>,
    /// The data folder, where foreign audio is made.
    data: Option<PathBuf>,
    cache: Arc<Mutex<Blocks>>,
}

impl ItemFs {
    /// The files of one item, read through `reader`.
    pub fn new(files: Vec<File>, reader: Arc<dyn ReadFile>, foreign: Option<Arc<dyn Foreign>>, data: Option<PathBuf>) -> Self {
        Self { files, reader, foreign, data, cache: Arc::new(Mutex::new(Blocks { kept: VecDeque::new() })) }
    }

    /// The path a file has in this Fs.
    pub fn path_of(name: &str) -> PathBuf {
        Path::new(ROOT).join(name)
    }

    fn rel(path: &Path) -> Option<String> {
        let r = path.strip_prefix(ROOT).ok()?;
        let mut parts = vec![];
        for c in r.components() {
            match c {
                std::path::Component::Normal(s) => parts.push(s.to_str()?.to_string()),
                std::path::Component::CurDir => {}
                _ => return None,
            }
        }
        Some(parts.join("/"))
    }

    /// The item's file at `path`: the one of that name, else the only one whose name differs from
    /// it in ASCII letter case alone, as a sheet written on another system may spell it (the rule
    /// the server uses for a scan's files).
    fn file(&self, path: &Path) -> Option<&File> {
        let r = Self::rel(path)?;
        if let Some(f) = self.files.iter().find(|f| f.name == r) {
            return Some(f);
        }
        let mut folded = self.files.iter().filter(|f| f.name.eq_ignore_ascii_case(&r));
        match (folded.next(), folded.next()) {
            (Some(f), None) => Some(f),
            _ => None,
        }
    }

    fn is_dir(&self, path: &Path) -> bool {
        let Some(r) = Self::rel(path) else { return false };
        r.is_empty() || self.files.iter().any(|f| f.name.starts_with(&format!("{r}/")))
    }

    fn in_data(&self, path: &Path) -> bool {
        self.data.as_deref().is_some_and(|d| path.starts_with(d))
    }
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "file does not exist")
}

impl Fs for ItemFs {
    fn stat(&self, path: &Path) -> io::Result<Meta> {
        if self.in_data(path) {
            return StdFs.stat(path);
        }
        if let Some(f) = self.file(path) {
            return Ok(Meta { is_file: true, len: f.size, ..Meta::default() });
        }
        if self.is_dir(path) {
            return Ok(Meta { is_dir: true, ..Meta::default() });
        }
        Err(missing())
    }

    fn lstat(&self, path: &Path) -> io::Result<Meta> {
        self.stat(path)
    }

    fn open(&self, path: &Path) -> io::Result<Src> {
        if self.in_data(path) {
            return StdFs.open(path);
        }
        let f = self.file(path).ok_or_else(missing)?.clone();
        Ok(Arc::new(Remote { f, reader: self.reader.clone(), cache: self.cache.clone() }))
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        if self.in_data(path) {
            return StdFs.read_dir(path);
        }
        let r = Self::rel(path).ok_or_else(missing)?;
        if !self.is_dir(path) {
            return Err(missing());
        }
        let prefix = if r.is_empty() { String::new() } else { format!("{r}/") };
        let mut out: Vec<Entry> = vec![];
        for f in &self.files {
            let Some(rest) = f.name.strip_prefix(&prefix) else { continue };
            let (name, is_dir) = match rest.split_once('/') {
                Some((d, _)) => (d.to_string(), true),
                None => (rest.to_string(), false),
            };
            if !out.iter().any(|e| e.name == name) {
                out.push(Entry { name, is_dir });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn real_path(&self, path: &Path) -> io::Result<PathBuf> {
        if self.in_data(path) {
            return StdFs.real_path(path);
        }
        self.stat(path)?;
        Ok(Self::path_of(&Self::rel(path).ok_or_else(missing)?))
    }

    fn has_foreign_audio(&self) -> bool {
        self.foreign.is_some()
    }

    fn foreign_audio(&self, path: &Path) -> Result<PathBuf, String> {
        let f = self.file(path).ok_or("the sheet's sound file isn't one of the disc's files")?;
        match &self.foreign {
            Some(x) => x.flac(f.index, &f.name),
            None => Err("nothing here can convert sound files".into()),
        }
    }
}

/// One of the item's files, read in blocks.
struct Remote {
    f: File,
    reader: Arc<dyn ReadFile>,
    cache: Arc<Mutex<Blocks>>,
}

impl Remote {
    fn block(&self, n: u64) -> io::Result<Arc<Vec<u8>>> {
        let key = (self.f.index, n);
        {
            let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = c.kept.iter().position(|(k, _)| *k == key) {
                let e = c.kept.remove(i).expect("it was just found");
                let b = e.1.clone();
                c.kept.push_back(e);
                return Ok(b);
            }
        }
        let off = n * BLOCK;
        let len = BLOCK.min(self.f.size.saturating_sub(off));
        let b = Arc::new(self.reader.read(self.f.index, off, len)?);
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !c.kept.iter().any(|(k, _)| *k == key) {
            c.kept.push_back((key, b.clone()));
            while c.kept.len() > CACHED_BLOCKS {
                c.kept.pop_front();
            }
        }
        Ok(b)
    }
}

impl ReadAt for Remote {
    fn read_at(&self, buf: &mut [u8], off: u64) -> io::Result<usize> {
        let mut done = 0;
        while done < buf.len() {
            let at = off + done as u64;
            if at >= self.f.size {
                break;
            }
            let b = self.block(at / BLOCK)?;
            let inside = (at % BLOCK) as usize;
            if inside >= b.len() {
                break;
            }
            let n = (b.len() - inside).min(buf.len() - done);
            buf[done..done + n].copy_from_slice(&b[inside..inside + n]);
            done += n;
        }
        Ok(done)
    }
}
