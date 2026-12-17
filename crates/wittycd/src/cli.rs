// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The command line: `wittycd info [-json] <image>` and `wittycd check [-json] <image>`, as the old
//! Go tool had them, with the same output, usage text and exit codes. It reads nothing but the image
//! and writes nothing, and its output holds no audio, so it is safe to attach to a bug report.

use serde::Serialize;
use std::{io::Write, path::Path, sync::Arc};
use witty_cd::{Disc, FRAMES_PER_SECOND, Severity, fs::StdFs};

const USAGE_CD: &str = "usage: cd info [-json] <image> | cd check [-json] <image>";

/// The program's usage, as `wittycd` with nothing it knows prints it.
pub fn usage() -> String {
    format!(
        "wittycd {}: inspect audio CD images

  wittycd info  [-json] <image>   tracks, indexes, CD-TEXT, flags and disc ID
  wittycd check [-json] <image>   read the whole image and report what is wrong with it

<image> is a .cue, .toc, .ccd, .nrg, .chd, or a bare .iso, .img or .bin of CD audio.
",
        env!("CARGO_PKG_VERSION")
    )
}

/// What the program does with its arguments (without the program's own name): `Some(code)` when it
/// was the command line, `None` when it should run as the module.
pub fn main(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Option<i32> {
    match args.first().map(String::as_str) {
        Some("info" | "check") => Some(cd(args, out, err)),
        Some("version" | "--version" | "-v") => {
            let _ = writeln!(out, "wittycd {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        Some(_) => {
            let _ = write!(err, "{}", usage());
            Some(2)
        }
        None => None,
    }
}

/// Runs the cd subcommands: info, check.
pub fn cd(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.len() < 2 {
        let _ = writeln!(err, "{USAGE_CD}");
        return 2;
    }
    let cmd = args[0].as_str();
    let mut rest = &args[1..];
    let mut as_json = false;
    if rest.len() > 1 && rest[0] == "-json" {
        as_json = true;
        rest = &rest[1..];
    }
    if rest.len() != 1 {
        let _ = writeln!(err, "{USAGE_CD}");
        return 2;
    }
    let d = match Disc::open(Arc::new(StdFs), Path::new(&rest[0])) {
        Ok(d) => d,
        Err(e) => {
            let _ = writeln!(err, "wittycd: {e}");
            return 1;
        }
    };
    match cmd {
        "info" => {
            if as_json {
                return print_json(&d.facts(), out, err);
            }
            info(&d, out);
            0
        }
        "check" => {
            let r = d.check(None);
            if as_json {
                if print_json(&r, out, err) != 0 {
                    return 1;
                }
            } else {
                for f in &r.findings {
                    let _ = writeln!(out, "{:<8} {}", severity(f.severity), f.text);
                }
                let _ = writeln!(out, "checked {} sectors in {} audio tracks: {}", r.sectors, r.audio_tracks, r.summary);
            }
            i32::from(r.worst == Severity::Problem)
        }
        _ => {
            let _ = writeln!(err, "unknown cd command: {cmd}");
            2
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

/// JSON as Go's encoder writes it: two spaces, `<`, `>` and `&` escaped, and a whole float without
/// a decimal point.
struct GoJson(serde_json::ser::PrettyFormatter<'static>);

impl serde_json::ser::Formatter for GoJson {
    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, v: f64) -> std::io::Result<()> {
        if v.fract() == 0.0 && v.abs() < 1e21 {
            write!(w, "{}", v as i64)
        } else {
            write!(w, "{v}")
        }
    }
    fn write_string_fragment<W: ?Sized + Write>(&mut self, w: &mut W, s: &str) -> std::io::Result<()> {
        let mut last = 0;
        for (i, c) in s.char_indices() {
            let esc = match c {
                '<' => "\\u003c",
                '>' => "\\u003e",
                '&' => "\\u0026",
                '\u{2028}' => "\\u2028",
                '\u{2029}' => "\\u2029",
                _ => continue,
            };
            w.write_all(&s.as_bytes()[last..i])?;
            w.write_all(esc.as_bytes())?;
            last = i + c.len_utf8();
        }
        w.write_all(&s.as_bytes()[last..])
    }
    fn begin_array<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.begin_array(w)
    }
    fn end_array<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.end_array(w)
    }
    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        self.0.begin_array_value(w, first)
    }
    fn end_array_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.end_array_value(w)
    }
    fn begin_object<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.begin_object(w)
    }
    fn end_object<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.end_object(w)
    }
    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        self.0.begin_object_key(w, first)
    }
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.begin_object_value(w)
    }
    fn end_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.0.end_object_value(w)
    }
}

/// Writes a value as Go's `json.Encoder` with an indent of two spaces did.
pub fn go_json<T: Serialize>(v: &T) -> serde_json::Result<String> {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, GoJson(serde_json::ser::PrettyFormatter::with_indent(b"  ")));
    v.serialize(&mut ser)?;
    buf.push(b'\n');
    Ok(String::from_utf8(buf).unwrap_or_default())
}

fn print_json<T: Serialize>(v: &T, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match go_json(v) {
        Ok(s) if out.write_all(s.as_bytes()).is_ok() => 0,
        Ok(_) => 1,
        Err(e) => {
            let _ = writeln!(err, "wittycd: {e}");
            1
        }
    }
}

/// A count of sectors as MM:SS:FF.
pub fn msf(sectors: i64) -> String {
    if sectors < 0 {
        return format!("-{}", msf(-sectors));
    }
    format!("{:02}:{:02}:{:02}", sectors / FRAMES_PER_SECOND / 60, sectors / FRAMES_PER_SECOND % 60, sectors % FRAMES_PER_SECOND)
}

fn info(d: &Disc, out: &mut dyn Write) {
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
        s.push_str("hidden track: audio in track 1's pregap\n");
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
    let _ = out.write_all(s.as_bytes());
}
