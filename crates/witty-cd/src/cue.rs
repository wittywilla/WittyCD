// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Cue sheets. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Result, fs::Fs};
use std::path::{Path, PathBuf};

/// MM:SS:FF to sectors.
pub(crate) fn parse_msf(s: &str) -> Option<i64> {
    todo!()
}
/// A sheet's bytes, refused when it isn't a file or is far too large.
pub(crate) fn read_sheet(fs: &dyn Fs, path: &Path) -> Result<Vec<u8>> {
    todo!()
}
/// Upper case first letter, the rest lower.
pub(crate) fn capitalize(s: &str) -> String {
    todo!()
}
/// The audio file named like the sheet, if there is one.
pub(crate) fn same_name_audio(fs: &dyn Fs, sheet: &Path) -> Option<PathBuf> {
    todo!()
}

impl Disc {
    pub(crate) fn read_cue(&mut self, path: &Path) -> Result<()> {
        todo!()
    }
}

/// One FILE of a sheet: its audio and segments. CORE defines its fields.
pub(crate) struct CueFile;
