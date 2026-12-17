// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Where audio comes from: extents, the files a sheet names, WAV, AIFF. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{
    Disc, Result,
    fs::{Fs, ReadAt, Src},
};
use std::{
    io,
    path::{Path, PathBuf},
};

/// The audio inside a file a sheet points at.
#[derive(Clone)]
pub(crate) struct AudioFile {
    pub(crate) src: Src,
    pub(crate) offset: i64,
    pub(crate) size: i64,
    pub(crate) big_endian: bool,
    pub(crate) declared: bool,
}

/// Finds a file a sheet names, never outside the sheet's folder.
pub(crate) fn resolve_beside(fs: &dyn Fs, dir: &Path, name: &str) -> Result<PathBuf> {
    todo!()
}
/// resolve_beside, and it must be an ordinary file (Go's plainFileBeside).
pub(crate) fn plain_file_beside(fs: &dyn Fs, dir: &Path, name: &str) -> Result<PathBuf> {
    todo!()
}
/// Reads what is there and silences the rest.
pub(crate) fn read_full(r: &dyn ReadAt, p: &mut [u8], off: i64) -> io::Result<()> {
    todo!()
}
/// Swaps each value's bytes; an odd skip leaves the first byte alone.
pub(crate) fn swap16(p: &mut [u8], skip: usize) {
    todo!()
}

impl Disc {
    /// Looks inside a file: WAV, AIFF and FLAC are checked to be CD audio, anything else is raw sectors.
    pub(crate) fn open_audio_file(&mut self, path: &Path, big_endian: bool, declared: bool) -> Result<AudioFile> {
        todo!()
    }
    /// Fills p with little-endian samples from sector lba, skip bytes in; gaps read as silence.
    pub(crate) fn read_audio(&self, lba: i64, skip: i64, p: &mut [u8]) -> io::Result<()> {
        todo!()
    }
}
