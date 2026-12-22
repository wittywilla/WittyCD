#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Checks the packed module as a person gets it: nothing else installed.

    clean-install.py <package.wmod> <work folder> <llvm-objdump> [-- <command that runs a program>...]

It runs check-package.py (no decryption library, nothing a person would have to install),
unpacks the package, makes an audio CD image of its own (three tracks of tone, with
CD-TEXT), and has the packed program read the whole of it: `info --json` and `check --json`. On
Linux the CI job gives a command that runs the program in a bare container with no network and
little memory, so the program can't lean on anything the build machine has.
"""

import json
import math
import os
import struct
import subprocess
import sys
import zipfile

SECTORS = (300, 450, 225)


def tone(start, sectors, freq):
    out = bytearray()
    for i in range(start * 588, (start + sectors) * 588):
        t = i / 44100
        out += struct.pack("<hh", int(9000 * math.sin(2 * math.pi * freq * t)), int(9000 * math.cos(2 * math.pi * freq * t)))
    return bytes(out)


def make_disc(folder):
    os.makedirs(folder, exist_ok=True)
    pcm, at, cue = b"", 0, 'TITLE "Clean Install"\nPERFORMER "The Testers"\nFILE "disc.bin" BINARY\n'
    for n, (sectors, freq) in enumerate(zip(SECTORS, (440, 550, 660)), 1):
        pcm += tone(at, sectors, freq)
        cue += f'  TRACK {n:02} AUDIO\n    TITLE "Track {n}"\n    INDEX 01 {at // 4500:02}:{at // 75 % 60:02}:{at % 75:02}\n'
        at += sectors
    with open(os.path.join(folder, "disc.bin"), "wb") as f:
        f.write(pcm)
    with open(os.path.join(folder, "disc.cue"), "w", newline="\n") as f:
        f.write(cue)


def main():
    args = sys.argv[1:]
    run = args[args.index("--") + 1 :] if "--" in args else []
    package, work, objdump = args[:3]
    # Nothing to install and nothing that unlocks a protected disc: the check every package gets.
    subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "check-package.py"), package, objdump], check=True)
    with zipfile.ZipFile(package) as z:
        z.extractall(os.path.join(work, "module"))
    bins = [os.path.join(r, f) for r, _, fs in os.walk(os.path.join(work, "module", "bin")) for f in fs]
    assert len(bins) == 1, f"one program in the package: {bins}"
    program = bins[0]
    os.chmod(program, 0o755)

    disc = os.path.join(work, "disc")
    make_disc(disc)
    if run:
        # The command mounts the work folder at /work, read-only.
        prog = "/work/" + os.path.relpath(program, work).replace(os.sep, "/")
        cue = "/work/disc/disc.cue"
    else:
        prog, cue = program, os.path.join(disc, "disc.cue")

    def ask(*what):
        r = subprocess.run(run + [prog, *what], capture_output=True, text=True)
        assert r.returncode == 0, f"{what}: exit {r.returncode}\n{r.stdout}\n{r.stderr}"
        return json.loads(r.stdout)

    facts = ask("info", "--json", cue)
    assert [t["number"] for t in facts["tracks"]] == [1, 2, 3], facts
    assert [t["text"]["title"] for t in facts["tracks"]] == ["Track 1", "Track 2", "Track 3"], facts
    report = ask("check", "--json", cue)
    assert report["sectors"] == sum(SECTORS) and report["audioTracks"] == 3, report
    print(f"read the whole made-up disc: {report['sectors']} sectors, {report['summary']}")


if __name__ == "__main__":
    main()
