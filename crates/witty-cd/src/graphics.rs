// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! CD+G graphics. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Result, Subcode};
use std::path::Path;

impl Subcode {
    pub(crate) fn looks_like_graphics(&self) -> bool {
        todo!()
    }
}
impl Disc {
    /// CD+G for a sheet-based image: a .cdg beside it, or 2448-byte sectors in the cue's files.
    pub(crate) fn find_graphics(&mut self, sheet: &Path, files: &[crate::cue::CueFile]) {
        todo!()
    }
    /// CD+G in audio sectors that keep their subcode (stride 2448).
    pub(crate) fn graphics_in_sectors(&mut self) {
        todo!()
    }
    /// The subcode packets of a run of sectors.
    pub fn read_graphics(&self, from: i64, sectors: i64) -> Result<Vec<u8>> {
        todo!()
    }
}
