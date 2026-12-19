#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Checks the packed module as a person gets it: nothing else installed.

    clean-install.py <package.wmod> <work folder> <llvm-objdump> [-- <command that runs a program>...]

It unpacks the package, makes sure it holds no decryption library (nothing named like
dvdcss, aacs or bdplus), makes sure its program loads only what every system has (no library a
person would have to install), makes an audio CD image of its own (three tracks of tone, with
CD-TEXT), and has the packed program read the whole of it: `info --json` and `check --json`. On
Linux the CI job gives a command that runs the program in a bare container with no network and
little memory, so the program can't lean on anything the build machine has.
"""

import json
import math
import os
import re
import struct
import subprocess
import sys
import zipfile

# What every system has, by system; anything else would have to be installed.
SYSTEM = {
    "linux": lambda lib: False,  # the Linux program is static: it loads nothing
    "darwin": lambda lib: lib.startswith(("/usr/lib/", "/System/Library/")),
    "windows": lambda lib: lib.lower().startswith("api-ms-win-")
    or lib.lower()
    in {
        "kernel32.dll", "ntdll.dll", "advapi32.dll", "ws2_32.dll", "bcrypt.dll", "bcryptprimitives.dll",
        "userenv.dll", "ole32.dll", "oleaut32.dll", "shell32.dll", "secur32.dll", "crypt32.dll",
        "user32.dll", "ncrypt.dll", "iphlpapi.dll", "synchronization.dll", "dbghelp.dll", "msvcrt.dll",
        "ucrtbase.dll", "rpcrt4.dll", "powrprof.dll", "psapi.dll", "netapi32.dll", "shlwapi.dll",
    },
}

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


def libraries(objdump, program):
    out = subprocess.run([objdump, "-p", program], check=True, capture_output=True, text=True).stdout
    libs, cmd = [], ""
    for line in out.splitlines():
        w = line.split()
        if not w:
            continue
        if w[0] == "NEEDED":  # ELF
            libs.append(w[1])
        elif line.strip().startswith("DLL Name:"):  # PE
            libs.append(w[-1])
        elif w[0] == "cmd":  # Mach-O: the load command the next lines belong to
            cmd = w[1]
        elif w[0] == "name" and cmd in ("LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB"):
            libs.append(w[1])
    return libs


def main():
    args = sys.argv[1:]
    run = args[args.index("--") + 1 :] if "--" in args else []
    package, work, objdump = args[:3]
    with zipfile.ZipFile(package) as z:
        # Nothing that unlocks a protected disc ever ships: no file named after a decryption library.
        banned = [n for n in z.namelist() if re.search(r"dvdcss|aacs|bdplus", n, re.I)]
        assert not banned, f"the package holds decryption code: {banned}"
        z.extractall(os.path.join(work, "module"))
    bins = [os.path.join(r, f) for r, _, fs in os.walk(os.path.join(work, "module", "bin")) for f in fs]
    assert len(bins) == 1, f"one program in the package: {bins}"
    program = bins[0]
    os.chmod(program, 0o755)
    system = {"linux": "linux", "darwin": "darwin", "win32": "windows"}[sys.platform]
    libs = libraries(objdump, program)
    extra = [lib for lib in libs if not SYSTEM[system](lib)]
    assert not extra, f"the program needs libraries a person would have to install: {extra}"
    print(f"{os.path.relpath(program, work)} loads only the system's own: {libs or 'nothing'}")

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
