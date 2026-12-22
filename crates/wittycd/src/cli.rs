// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The command line: `wittycd info [--json] <image>` and `wittycd check [--json] <image>`. It reads
//! nothing but the image and writes nothing, asks nobody anything unless `check` is told to
//! `--compare`, and its output holds no audio, so it is safe to attach
//! to a bug report. Exit codes: 0 fine, 1 the image can't be read or `check` found a problem, 2 the
//! arguments make no sense.

use clap::{Parser, Subcommand};
use serde::Serialize;
use std::{io::Write, path::PathBuf, sync::Arc};
use witty_disc_image::{Disc, FRAMES_PER_SECOND, Severity, fs::StdFs};

/// Inspect audio CD images. With no arguments, the program is the WittyCD module.
#[derive(Parser)]
#[command(name = "wittycd", version, after_help = "<IMAGE> is a .cue, .toc, .ccd, .nrg, .chd, or a bare .iso, .img or .bin of CD audio.")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Tracks, indexes, CD-TEXT, flags and disc ID.
    Info(Image),
    /// Read the whole image and report what is wrong with it.
    Check {
        #[command(flatten)]
        image: Image,
        /// Compare each track's checksum with other people's copies, in the AccurateRip and CUETools
        /// databases. Only the disc's table of contents is sent: the checksums are compared here.
        #[arg(long)]
        compare: bool,
    },
}

#[derive(clap::Args)]
struct Image {
    /// Write JSON instead of text.
    #[arg(long)]
    json: bool,
    image: PathBuf,
}

/// What the program does with its arguments (without the program's own name): `Some(code)` when it
/// was the command line, `None` when it should run as the module.
pub fn main(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Option<i32> {
    if args.is_empty() {
        return None;
    }
    let cli = match Cli::try_parse_from(std::iter::once("wittycd").chain(args.iter().map(String::as_str))) {
        Ok(c) => c,
        Err(e) => {
            // Help and version go to stdout and succeed; a mistake goes to stderr with code 2.
            let _ = if e.use_stderr() { write!(err, "{}", e.render()) } else { write!(out, "{}", e.render()) };
            return Some(e.exit_code());
        }
    };
    Some(match cli.cmd {
        Cmd::Info(a) => run(&a, out, err, |d, json, out| if json { print_json(&d.facts(), out) } else { info(d, out) }.map(|()| 0)),
        Cmd::Check { image: a, compare } => run(&a, out, err, |d, json, out| {
            let r = d.check(None);
            let copies = if compare { crate::routes::compare(&crate::lookup::Client::default(), d) } else { None };
            if json {
                let mut v = serde_json::to_value(&r)?;
                match &copies {
                    Some(Ok(c)) => v["copies"] = serde_json::to_value(c)?,
                    Some(Err(e)) => v["copiesError"] = e.as_str().into(),
                    None => {}
                }
                print_json(&v, out)?;
            } else {
                for f in &r.findings {
                    writeln!(out, "{:<8} {}", severity(f.severity), f.text)?;
                }
                writeln!(out, "checked {} sectors in {} audio tracks: {}", r.sectors, r.audio_tracks, r.summary)?;
                match &copies {
                    Some(Ok(c)) => {
                        for t in &c.tracks {
                            writeln!(out, "track {:02} {}", t.number, t.text())?;
                        }
                        writeln!(out, "{}", c.summary)?;
                    }
                    Some(Err(e)) => writeln!(out, "{e}")?,
                    None if compare => writeln!(out, "This disc has no table of contents the databases could know.")?,
                    None => {}
                }
            }
            Ok(i32::from(r.worst == Severity::Problem))
        }),
    })
}

/// Opens the image and does `f` with it; a failure is one line on stderr and code 1.
fn run(a: &Image, out: &mut dyn Write, err: &mut dyn Write, f: impl FnOnce(&Disc, bool, &mut dyn Write) -> std::io::Result<i32>) -> i32 {
    match Disc::open_audio(Arc::new(StdFs), &a.image) {
        Ok(d) => f(&d, a.json, out).unwrap_or_else(|e| {
            let _ = writeln!(err, "wittycd: {e}");
            1
        }),
        Err(e) => {
            let _ = writeln!(err, "wittycd: {e}");
            1
        }
    }
}

fn severity(s: Severity) -> &'static str {
    match s {
        Severity::Ok => "ok",
        Severity::Note => "note",
        Severity::Problem => "problem",
    }
}

fn print_json<T: Serialize>(v: &T, out: &mut dyn Write) -> std::io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, v)?;
    writeln!(out)
}

/// A count of sectors as MM:SS:FF.
pub fn msf(sectors: i64) -> String {
    if sectors < 0 {
        return format!("-{}", msf(-sectors));
    }
    format!("{:02}:{:02}:{:02}", sectors / FRAMES_PER_SECOND / 60, sectors / FRAMES_PER_SECOND % 60, sectors % FRAMES_PER_SECOND)
}

fn info(d: &Disc, out: &mut dyn Write) -> std::io::Result<()> {
    let f = d.facts();
    let mut s = String::new();
    use std::fmt::Write as _;
    let _ = writeln!(s, "image: {} ({})", d.path.display(), f.format);
    if !d.text.title.is_empty() || !d.text.performer.is_empty() {
        let _ = write!(s, "disc: {}", d.text.title);
        if !d.text.performer.is_empty() {
            let _ = write!(s, " by {}", d.text.performer);
        }
        s.push('\n');
    }
    if !d.date.is_empty() || !d.genre.is_empty() {
        let _ = writeln!(s, "date {}, genre {}", d.date, d.genre);
    }
    if !d.catalog.is_empty() {
        let _ = writeln!(s, "barcode: {}", d.catalog);
    }
    let _ = writeln!(
        s,
        "{} tracks ({} audio), {} session(s), playing time {}",
        d.tracks.len(),
        d.audio_tracks().len(),
        d.sessions,
        msf((d.duration_sec() * FRAMES_PER_SECOND as f64) as i64)
    );
    let _ = writeln!(s, "disc ID {}, CDDB ID {}", f.disc_id, f.cddb_id);
    let _ = writeln!(s, "table of contents: {}", f.toc);
    if d.hidden_track {
        s.push_str("hidden track: audio in track 1's pregap, played as track 0\n");
    }
    if d.has_graphics {
        s.push_str("CD+G graphics: yes\n");
    }
    s.push('\n');
    s.push_str(" tr  type   pregap    start     length    flags           title\n");
    for t in &d.tracks {
        let mut fl = vec![];
        if t.pre_emphasis {
            fl.push("PRE");
        }
        if t.copy_allowed {
            fl.push("DCP");
        }
        if t.four_channel {
            fl.push("4CH");
        }
        let kind = if t.audio { "audio" } else { "data" };
        let mut name = t.text.title.clone();
        if !t.text.performer.is_empty() {
            name += &format!(" / {}", t.text.performer);
        }
        let _ = writeln!(
            s,
            " {:2}  {:<5}  {:<8}  {:<8}  {:<8}  {:<14}  {}",
            t.number,
            kind,
            msf(t.start - t.pregap),
            msf(t.start),
            msf(t.end - t.start),
            fl.join(","),
            name
        );
        for x in &t.indexes {
            let _ = writeln!(s, "     index {:02} at {}", x.number, msf(x.lba));
        }
        if !t.isrc.is_empty() {
            let _ = writeln!(s, "     ISRC {}", t.isrc);
        }
    }
    if !d.warnings.is_empty() {
        s.push('\n');
        for w in &d.warnings {
            let _ = writeln!(s, "note: {}", w.message);
        }
    }
    out.write_all(s.as_bytes())
}
