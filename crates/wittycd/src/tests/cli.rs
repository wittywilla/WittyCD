// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! `wittycd info` and `wittycd check`: their output and exit codes on discs made here.

use super::util::{SECTORS, write_disc};
use crate::cli;
use serde_json::Value;

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let (mut out, mut err) = (vec![], vec![]);
    let code = cli::main(&args, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

#[test]
fn info_json_on_a_cue_image() {
    let dir = tempfile::tempdir().unwrap();
    let cue = write_disc(dir.path(), false);
    let (code, out, err) = run(&["info", "--json", cue.to_str().unwrap()]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.starts_with("{\n  \""), "indented: {out}");
    assert!(out.ends_with("}\n"));
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["format"], "cue");
    assert_eq!(v["tracks"].as_array().unwrap().iter().filter(|t| t["audio"] == true).count(), 3, "{v}");
    assert_eq!(v["sessions"], 1);
    assert_eq!(v["toc"].as_str().unwrap().split('+').next(), Some("1"));
    assert_eq!(v["discId"].as_str().unwrap().len(), 28, "a MusicBrainz disc id");
    assert_eq!(v["cddbId"].as_str().unwrap().len(), 8);
    assert_eq!(v["durationSec"].as_f64().unwrap(), SECTORS as f64 / 75.0);
    // Nothing of the audio, nor a path, is in what a person might attach to a report.
    assert!(!out.contains(dir.path().to_str().unwrap()), "{out}");
}

#[test]
fn info_text_lists_the_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let cue = write_disc(dir.path(), false);
    let (code, out, _) = run(&["info", cue.to_str().unwrap()]);
    assert_eq!(code, Some(0));
    assert!(out.contains("disc: Test Pressing by The Generators"), "{out}");
    assert!(out.contains("3 tracks (3 audio), 1 session(s), playing time 00:20:00"), "{out}");
    assert!(out.contains("table of contents: 1+3+"), "{out}");
    for line in [" One", " Two", " Three"] {
        assert!(out.contains(line), "{line}: {out}");
    }
    assert!(out.contains(" tr  type   pregap    start     length"), "{out}");
}

#[test]
fn check_json_and_its_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let cue = write_disc(dir.path(), false);
    let (code, out, err) = run(&["check", "--json", cue.to_str().unwrap()]);
    assert_eq!((code, err.as_str()), (Some(0), ""), "{out}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["worst"], "ok", "{v}");
    assert_eq!(v["audioTracks"], 3);
    assert_eq!(v["sectors"], SECTORS);
    assert!(v["findings"].is_array() && v["summary"].is_string());
    let (code, text, _) = run(&["check", cue.to_str().unwrap()]);
    assert_eq!(code, Some(0));
    assert!(text.contains(&format!("checked {SECTORS} sectors in 3 audio tracks: ")), "{text}");

    // An image that is silent throughout is a problem, and the exit code says so.
    let quiet = tempfile::tempdir().unwrap();
    let cue = write_disc(quiet.path(), true);
    let (code, out, _) = run(&["check", "--json", cue.to_str().unwrap()]);
    assert_eq!(code, Some(1), "{out}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["worst"], "problem");
    assert!(v["findings"].as_array().unwrap().iter().any(|f| f["severity"] == "problem"), "{v}");
    let (code, text, _) = run(&["check", cue.to_str().unwrap()]);
    assert_eq!(code, Some(1));
    assert!(text.contains("problem"), "{text}");
}

#[test]
fn exit_codes_for_what_can_go_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let cue = write_disc(dir.path(), false);
    let cue = cue.to_str().unwrap();
    // No image, too many, an unknown flag or command: usage on stderr, 2.
    for args in [&["info"][..], &["check"], &["info", "a", "b"], &["check", "--json", "a", "b"], &["info", "--frob", "a"], &["frobnicate"]]
    {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(err.contains("Usage: wittycd"), "{err}");
    }
    // Help is asked for, so it goes to stdout and succeeds.
    let (code, out, _) = run(&["--help"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("info") && out.contains("check") && out.contains(".cue"), "{out}");
    // An image that can't be opened: 1, with the reason on stderr, nothing on stdout.
    let (code, out, err) = run(&["info", dir.path().join("none.cue").to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert!(err.starts_with("wittycd: "), "{err}");
    std::fs::write(dir.path().join("Empty.cue"), "").unwrap();
    assert_eq!(run(&["check", dir.path().join("Empty.cue").to_str().unwrap()]).0, Some(1));
    assert_eq!(run(&["info", cue]).0, Some(0));
    // Run with no arguments it is the module, not the tool.
    assert_eq!(run(&[]).0, None);
    // A version for a bug report.
    assert_eq!(run(&["--version"]), (Some(0), format!("wittycd {}\n", env!("CARGO_PKG_VERSION")), String::new()));
}

#[test]
fn msf_counts_sectors() {
    assert_eq!(cli::msf(0), "00:00:00");
    assert_eq!(cli::msf(75 * 61 + 3), "01:01:03");
    assert_eq!(cli::msf(-76), "-00:01:01");
}
