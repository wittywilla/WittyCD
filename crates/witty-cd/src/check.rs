// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The whole-disc check. Owner: CORE.
#![allow(dead_code, unused_variables)]
use crate::{Disc, Track, Warning};
use serde::Serialize;

/// A disc's structure in plain data.
#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    pub format: String,
    #[serde(rename = "discId")]
    pub disc_id: String,
    #[serde(rename = "cddbId")]
    pub cddb_id: String,
    pub toc: String,
    pub tracks: Vec<Track>,
    pub sessions: i64,
    #[serde(rename = "durationSec")]
    pub duration_sec: f64,
    #[serde(rename = "hiddenTrack")]
    pub hidden_track: bool,
    #[serde(rename = "hasGraphics")]
    pub has_graphics: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub problem: String,
    pub warnings: Vec<Warning>,
}
/// How much a finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Ok,
    Note,
    Problem,
}
/// One thing a check found.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub severity: Severity,
    pub code: String,
    pub text: String,
    #[serde(skip_serializing_if = "crate::is_zero_ref")]
    pub track: i64,
}
/// The outcome of reading a whole disc.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub facts: Facts,
    pub audio_tracks: i64,
    pub sectors: i64,
    pub unreadable: i64,
    pub findings: Vec<Finding>,
    pub worst: Severity,
    pub summary: String,
}

impl Disc {
    pub fn facts(&self) -> Facts {
        todo!()
    }
    /// Reads every audio sector; progress may stop it by answering false.
    pub fn check(&self, progress: Option<&mut dyn FnMut(f64) -> bool>) -> Report {
        todo!()
    }
}
