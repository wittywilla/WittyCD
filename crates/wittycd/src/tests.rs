// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The module's tests. They run the routes against a stand-in for the server that records what it is
//! asked, a stand-in for MusicBrainz on this computer, and discs made here: no outside network, no
//! sound. Each parity row names its test in `docs/port-notes/module.md`.
//!
//! - `api`: the routes and the matches source.
//! - `lookup`: finding an album.
//! - `manifest`: `witty.json`, `api.json` and `screens.json` against the program.
//! - `stream`: the stream route's byte ranges, and FLAC from a sample.
//! - `cli`: `wittycd info` and `check`, their output and exit codes.
//! - `engine`: the engine has no network code.
//! - `itemfs`: an item's files read in blocks, and the open discs.

mod api;
mod cli;
mod engine;
mod itemfs;
mod lookup;
mod manifest;
mod plays;
mod scan;
mod stream;
mod util;
