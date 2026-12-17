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
    let (code, out, err) = run(&["info", "-json", cue.to_str().unwrap()]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.starts_with("{\n  \""), "indented by two spaces as the Go tool did: {out}");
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
    let (code, out, err) = run(&["check", "-json", cue.to_str().unwrap()]);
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
    let (code, out, _) = run(&["check", "-json", cue.to_str().unwrap()]);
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
    // No image, too many, and nothing to do: usage, 2.
    for args in [&["info"][..], &["check"], &["info", "a", "b"], &["check", "-json", "a", "b"]] {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(err.starts_with("usage: cd info [-json] <image> | cd check [-json] <image>"), "{err}");
    }
    // As the Go tool had it, a lone -json is taken for the image's name.
    assert_eq!(run(&["info", "-json"]).0, Some(1));
    let (code, _, err) = run(&["frobnicate"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("wittycd info  [-json] <image>"), "{err}");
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
    assert_eq!(run(&["--version"]).1, format!("wittycd {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn msf_counts_sectors() {
    assert_eq!(cli::msf(0), "00:00:00");
    assert_eq!(cli::msf(75 * 61 + 3), "01:01:03");
    assert_eq!(cli::msf(-76), "-00:01:01");
}

/// JSON as Go's encoder wrote it, since reports and scripts rely on it.
#[test]
fn json_is_written_as_go_did() {
    let v = serde_json::json!({"a": 1.0, "b": "<&>", "c": [1.5, 2]});
    assert_eq!(cli::go_json(&v).unwrap(), "{\n  \"a\": 1,\n  \"b\": \"\\u003c\\u0026\\u003e\",\n  \"c\": [\n    1.5,\n    2\n  ]\n}\n");
}
