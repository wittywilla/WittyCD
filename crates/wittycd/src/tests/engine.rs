// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! CD-057: the network code is in one place, the crate `wittycd-lookup`. The engine's half of the row (no network code in
//! the disc image engine) moved with the engine to WittyDisc: `witty-disc-image`'s
//! `tests::no_network::engine_has_no_network_code`.

use std::path::Path;

/// The module has no network code of its own: only the lookup crate asks anyone anything.
#[test]
fn only_the_lookup_speaks_to_the_network() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for e in std::fs::read_dir(&src).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() || p.file_name().is_some_and(|n| n == "tests.rs") {
            continue;
        }
        let code = std::fs::read_to_string(&p).unwrap();
        for w in ["ureq", "TcpStream", "std::net"] {
            assert!(!code.contains(w), "{} uses {w}", p.display());
        }
    }
}
