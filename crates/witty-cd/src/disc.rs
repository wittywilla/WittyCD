// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Opening an image and settling what a reader built. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{
    Disc, Extent, Result, Track,
    fs::{Fs, Src},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Whether a name marks a CD image's sheet or container (.cue .toc .ccd .nrg .chd).
pub fn is_image_name(name: &str) -> bool {
    todo!()
}
/// Whether a file with this name might be bare CD audio (.iso .img .bin).
pub fn may_be_raw(name: &str) -> bool {
    todo!()
}
/// The first of these that is a file.
pub(crate) fn first_existing(fs: &dyn Fs, paths: &[PathBuf]) -> Option<PathBuf> {
    todo!()
}

impl Disc {
    /// Reads a CD image by what its name says it is. An .img opens through the .ccd or .cue beside it.
    pub fn open(fs: Arc<dyn Fs>, path: &Path) -> Result<Disc> {
        todo!()
    }
    pub(crate) fn warn(&mut self, code: &str, message: String) {
        todo!()
    }
    /// Records a run of sectors. Anything past the limit is left out.
    pub(crate) fn add_extent(&mut self, e: Extent) {
        todo!()
    }
    /// Opens a file the image names, once, and keeps it: its source and size.
    pub(crate) fn file(&mut self, path: &Path) -> Result<(Src, i64)> {
        todo!()
    }
    /// The tracks that can be played, in order.
    pub fn audio_tracks(&self) -> Vec<&Track> {
        todo!()
    }
    /// A track by number.
    pub fn track(&self, n: i64) -> Option<&Track> {
        todo!()
    }
    /// The size of the files the image is made of.
    pub fn total_bytes(&self) -> i64 {
        todo!()
    }
    /// The sector after the last audio track.
    pub fn audio_end(&self) -> i64 {
        todo!()
    }
    /// Playing time, track 1 index 1 to the end; a hidden track left out.
    pub fn duration_sec(&self) -> f64 {
        todo!()
    }
}
