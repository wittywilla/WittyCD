# WittyCD

Plays images of audio CDs in [WittyMediaServer](https://github.com/wittywilla/WittyMediaServer) the way a CD player does: one continuous program, with no gap between tracks. You need it if you keep CD images in a music or disc library. WittyMediaServer's site is https://wittymediaserver.com.

<!-- pictures -->

![An audio CD image playing on the CD screen](docs/images/cd-player.webp)

<sub>Picture credit: see [docs/images/CREDITS.md](docs/images/CREDITS.md).</sub>

<!-- /pictures -->

## What it does

- **Reads images:** `.cue` with `.bin`, `.wav`, `.aiff` or a single `.flac`; `.toc`; `.ccd` with `.img`; `.nrg`; `.chd`; and a bare `.iso`, `.img` or `.bin` that is really audio. The library scan reads a bare `.iso` or `.img` to tell an audio CD from a DVD or a data disc, which it leaves to the server and the other disc modules.
- **Knows the layout:** tracks, indexes, pregaps, sessions, data tracks, pre-emphasis flags, ISRCs, the barcode, CD-TEXT and CD+G.
- **Plays without gaps.** A disc is one stream, and track changes are places in it. Chosen tracks and repeats play the same way.
- **Streams FLAC, WAV or plain samples.** WAV and samples answer byte ranges; FLAC starts from any sample. The FLAC encoder is its own.
- **Corrects pre-emphasis** on flagged tracks, and gives the same samples when you seek as when you play through.
- **Plays in a CD player.** It is a view of module API 7: one page, the same on every device, with a plain page for apps that draw no views.
- **Finds which album a disc is.** An administrator chooses from what MusicBrainz knows, in the player or on the page *Find this album*. Only the disc's table of contents is sent, through the server's egress proxy.
- **Reports problems.** Scrambled audio shows up as noise and is reported, and so is a surround-sound disc. Nothing is decrypted or bypassed.
- **Finds hidden audio.** What a disc holds before track 1 is listed and played as track 0.
- **Carries on where you left a disc,** for each person.
- **Compares a disc with other people's copies,** when an administrator turns that on: the AccurateRip and CUETools databases are asked with the table of contents alone, and the checksums are compared on the server.
- **Is a command-line tool too.** `wittycd info` and `wittycd check` read an image on this computer. `check --compare` asks those databases too.

It doesn't read these:

- Compressed audio other than a single FLAC is converted by the server when the module may ask it to; without that, such a sheet isn't an image.
- Raw `.sub` files for CD+G. Use a `.cdg` file beside the image.
- CD-TEXT in double-byte character sets, which is reported instead.

CCD and NRG are tested against images built to their published descriptions. CHD and TOC are also checked against the real tools when they are installed.

## How it fits

WittyCD is a module of WittyMediaServer, written in Rust: one program that the server starts when a disc is needed, and stops after five idle minutes. The engine (`witty-disc-image`, in WittyDisc, shared with the DVD and Blu-ray modules and WittyMediaPlayer) has no network code and reads files only through its `Fs` trait, which the module backs with the server's `readItemFile`. The module (`crates/wittycd`) holds the routes, the library scan and the command line, and `crates/wittycd-lookup` finds which album a disc is, for any program. The player is in `src/`. See [docs/DESIGN.md](docs/DESIGN.md) for the decisions.

## How to get it

An administrator adds it from the module store inside WittyMediaServer. This version is built for module API 7 and servers 0.10.

## What it needs

Rust 1.95 or newer, and Node 22 or newer for the player. No music comes with it.

## Building and testing

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm ci
npm test
witty check --strict
witty test
```

`witty` is the SDK's tool (`cargo install --git https://github.com/wittywilla/WittyMediaSDK --branch testing witty-cli`). The tests use no outside network and make no sound.

To look at an image by hand:

```bash
cargo run -p wittycd -- info "Album.cue"
cargo run -p wittycd -- check --json "Album.cue"
```

`info` shows the structure. `check` reads the whole image and says what's wrong; its exit code is 1 when it finds a problem.

## Platforms

Linux, macOS and Windows, on x64 and arm64. CI builds and tests all three.

## Licence

GNU Affero General Public License v3.0 (or later): see [LICENSE](LICENSE) and [NOTICE](NOTICE). If you redistribute it or build on it, please keep the NOTICE attribution. Disc IDs follow the method published by [MusicBrainz](https://musicbrainz.org/doc/Disc_ID_Calculation), which isn't connected with this project.

## Releasing

A version tag builds the module for every platform, signs it and publishes a release (`.github/workflows/release.yml`). Raise the version with `witty bump`; CI fails when the code changed since the last tag and the version didn't.

## Legal

WittyCD is an independent open-source project. It isn't associated with, sponsored by or endorsed by
the owners of the Compact Disc format, any record label or artist, or MusicBrainz. It isn't a licensed
Compact Disc product and uses no disc logo. It reads CD images you already have: no music comes with it,
and you're responsible for having the rights to what you open. Album details come from the MusicBrainz
and Cover Art Archive services, which are asked only by a disc's table of contents. Any third-party names
here only describe what it works with, and belong to their owners. It's provided “as is”, with no
warranty; see [LICENSE](LICENSE). Local law applies to how you use it. This isn't legal advice.
