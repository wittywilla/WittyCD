// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! CD-TEXT packs and sheet text encodings. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::Disc;

impl Disc {
    /// Reads CD-TEXT packs; says how many were used.
    pub(crate) fn parse_cd_text(&mut self, b: &[u8]) -> usize {
        todo!()
    }
}
/// A sheet's bytes as text: BOM, else UTF-8, else Windows Western.
pub(crate) fn sheet_text(b: &[u8]) -> String {
    todo!()
}
/// Control characters dropped, space trimmed.
pub(crate) fn printable(s: &str) -> String {
    todo!()
}
/// CRC-16/CCITT as CD-TEXT packs carry it.
pub(crate) fn crc_ccitt(b: &[u8]) -> u16 {
    todo!()
}
