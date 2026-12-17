// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The Go tests, ported with the same inputs. Each file is the Go file of the same name.
#![allow(clippy::all)]

pub(crate) mod util;

mod audit;
mod foreign;
mod fuzz;
mod wittycd;
mod flacdec;
mod chd;
mod fuzz_chd;
mod ccd;
mod fuzz_formats;
mod nrg;
mod tocfile;
