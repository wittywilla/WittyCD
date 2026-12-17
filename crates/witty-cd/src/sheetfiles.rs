// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The files a sheet needs. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::fs::Fs;
use std::path::{Path, PathBuf};

/// The files an image at path is made of, and whether it is an image at all.
pub fn sheet_files(fs: &dyn Fs, path: &Path) -> (Vec<PathBuf>, bool) {
    todo!()
}
