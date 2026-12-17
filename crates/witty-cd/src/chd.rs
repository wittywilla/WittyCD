// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Owner: FORMATS (toc, ccd, nrg) or CHD.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Result};
use std::path::Path;

impl Disc {
    pub(crate) fn read_chd(&mut self, path: &Path) -> Result<()> {
        todo!()
    }
}
