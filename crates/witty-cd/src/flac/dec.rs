// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Owner: FLAC.
#![allow(dead_code, unused_variables)]
use crate::{Result, fs::Src};

/// What a frame says about itself.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FlacHeader {
    pub(crate) blocks: usize,
    pub(crate) number: u64,
    pub(crate) variable: bool,
    pub(crate) assign: u8,
    pub(crate) size: usize,
}
/// A frame's samples while it is decoded: after a decode, l and r are the channels.
#[derive(Debug, Default)]
pub(crate) struct FlacScratch {
    pub(crate) l: Vec<i32>,
    pub(crate) r: Vec<i32>,
}
/// Why a frame didn't decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameError {
    Bad,
    Short,
    Crc { size: usize },
}
/// Decodes the frame at the start of b; says how many bytes it took.
pub(crate) fn decode_flac_frame(b: &[u8], sc: &mut FlacScratch) -> Result<(FlacHeader, usize), FrameError> {
    todo!()
}
/// A FLAC file as raw little-endian CD audio, and its length in bytes.
pub(crate) fn new_flac_source(src: Src, size: i64) -> Result<(Src, i64)> {
    todo!()
}
