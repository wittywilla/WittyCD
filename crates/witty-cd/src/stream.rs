// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Programs of tracks as gapless streams, WAV, de-emphasis. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Result};
use std::{io, sync::Arc};

/// Asks a stream for what is in track 1's pregap.
pub const HIDDEN_TRACK_NUMBER: i64 = 0;
/// How many times a program can be repeated in one stream.
pub const MAX_LOOPS: i64 = 64;

/// Samples of a program; safe for concurrent reads, holding no position.
#[derive(Clone)]
pub struct Stream {
    pub(crate) d: Arc<Disc>,
}
impl Stream {
    /// tracks None: the whole disc as laid out.
    pub fn new(d: Arc<Disc>, tracks: Option<&[i64]>, loops: i64, deemphasis: bool) -> Result<Stream> {
        todo!()
    }
    pub fn track(d: Arc<Disc>, n: i64) -> Result<Stream> {
        todo!()
    }
    pub fn range(d: Arc<Disc>, from: i64, to: i64) -> Result<Stream> {
        todo!()
    }
    pub fn samples(&self) -> i64 {
        todo!()
    }
    pub fn size(&self) -> i64 {
        todo!()
    }
    /// Little-endian PCM at any offset; Ok(0) at the end.
    pub fn read_at(&self, p: &mut [u8], off: i64) -> io::Result<usize> {
        todo!()
    }
    pub fn wav(&self, start_sample: i64) -> Wav {
        todo!()
    }
    /// The program as FLAC from a sample on.
    pub fn write_flac(&self, w: &mut dyn io::Write, start_sample: i64) -> io::Result<()> {
        crate::flac::enc::write_flac(self, w, start_sample)
    }
}
impl crate::flac::enc::PcmSource for Stream {
    fn total_samples(&self) -> i64 {
        self.samples()
    }
    fn read_pcm(&self, p: &mut [u8], off: i64) -> io::Result<usize> {
        self.read_at(p, off)
    }
}
/// A program as a WAV file.
pub struct Wav {
    s: Stream,
}
impl Wav {
    pub fn size(&self) -> i64 {
        todo!()
    }
    pub fn read_at(&self, p: &mut [u8], off: i64) -> io::Result<usize> {
        todo!()
    }
}
