// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What can only be seen from the audio; bare raw images. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Result};
use std::path::Path;

impl Disc {
    pub(crate) fn inspect_audio(&mut self) {
        todo!()
    }
    pub(crate) fn read_raw(&mut self, path: &Path) -> Result<()> {
        todo!()
    }
    /// Whether every sample of a run of sectors is silent.
    pub fn is_silent_range(&self, from: i64, to: i64) -> bool {
        todo!()
    }
}
