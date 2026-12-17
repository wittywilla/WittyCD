// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Tables of contents and disc ids. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::Disc;
use serde::Serialize;

/// The table of contents an audio player reads, lead-in included in every offset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Toc {
    pub first: i64,
    pub last: i64,
    pub lead_out: i64,
    pub offsets: Vec<i64>,
}
impl Toc {
    pub fn music_brainz_id(&self) -> String {
        todo!()
    }
    pub fn lookup_string(&self) -> String {
        todo!()
    }
    pub fn cddb_id(&self) -> String {
        todo!()
    }
}
impl Disc {
    pub fn toc(&self) -> Toc {
        todo!()
    }
}
