// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Owner: FLAC.
#![allow(dead_code, unused_variables)]
use std::io;

/// Little-endian CD audio to encode.
pub(crate) trait PcmSource {
    fn total_samples(&self) -> i64;
    fn read_pcm(&self, p: &mut [u8], off: i64) -> io::Result<usize>;
}
/// Writes the samples from start_sample on as a FLAC file.
pub(crate) fn write_flac(pcm: &dyn PcmSource, w: &mut dyn io::Write, start_sample: i64) -> io::Result<()> {
    todo!()
}
