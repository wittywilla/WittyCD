# Changelog

What changed in WittyCD, newest first. What changed before it had a repository of its own is in the
[WittyMediaServer changelog](https://github.com/wittywilla/WittyMediaServer/blob/master/CHANGELOG.md).

## 0.5.0

### What's new

- **Written in Rust, for WittyMediaServer 0.10.** Module API 7. The engine (`witty-disc-image`, now in WittyDisc and shared with the other disc modules and the player) and the module are Rust, the CD player is a view, and one program is the module and the command-line tool. No Go is left.
- **Looking up an album happens in the module**, through the server's egress proxy. The engine has no network code, and a test says so.
- The disc plays on in the app's own player when you leave the CD player, at the same place on the disc, and that player's visualizer and Play On work with it.
- The compressed (AAC) sound quality and splitting a sheet's MP3 or other sound file work through the host's `transcode` (SDK bc41817); a sheet's audio in a folder of its own is found by its path.

### Changed and fixed

- The player is a view with a plain page for apps that draw no views. It no longer has the visualizer, which was the app's own plugin.
- Streams: WAV and plain samples answer byte ranges; FLAC starts from any sample.
- At most four discs stay open, each let go of after five idle minutes; images are read in blocks of 256 KiB through a bounded cache.
- The matches route says when every match is one album (`sameAlbum`).
- **The library scan reads a sheetless `.iso` or `.img`** (through the host's `readScanFile`, a few small parts of it) to tell an audio CD from a DVD or a data disc. A `.iso` that holds only CD audio is an audio CD; one of a file system is left to the server and the other disc modules. A `.img` is kept unless it's plainly not a CD's (bigger than any CD, or a file system of 2048-byte sectors), so a CloneCD image stays with its `.ccd`. A file bigger than a CD is never read.

### Developer notes

- Tests: the Go tests are Rust tests (see docs/RUST-PORT.md); `cargo test --workspace` and `npm test`.
- CI is the SDK's module-ci workflow.

## 0.4.0

### What's new

- **Made for WittyMediaServer 0.9.** Module API 6, built with WittyModule 0.6.0, for servers 0.9.0-alpha to 0.9.x. Servers 0.8.x keep the 0.3.x line.

### Changed and fixed

- **A CD opened straight from its address goes in** (#24): if the app's player wasn't ready yet, the disc never went in and the deck said LOADING for good. The deck now puts it in again until the player has it. When the app never loads the player (seen in TV mode), that needs the server's fix, WittyMediaServer#885.
- **Channel up and down change tracks** on a TV remote (#24).
- **In TV mode the deck's tooltips don't name keyboard keys** (#24).

## 0.3.4

- **Updated dependencies:** esbuild from 0.27.7 to 0.28.2.

## 0.3.3

- **No computer keys on a television.** In TV mode the CD player no longer lists the keyboard's shortcut keys. They still work, and a computer still lists them.

## Developer notes for 0.3.3

- `html.tv-mode .cdp-keyhelp` is hidden, as the server's TV mode does for its own key legends (docs/TV-MODE.md).
- `readRawWindow` no longer takes an extent it never used; an unused `os.Lstat` result in `resolveBeside` is dropped (staticcheck SA4009, SA4006).
- `scripts/test-web.mjs` imports the built bundle by file URL, so `npm test` also runs on Windows.

## 0.3.2

- **Fixed: CD rips with a cue sheet** play when the sheet names a .wav that the folder has as .flac or another sound file. A sheet naming a file that isn't there is skipped quietly.

## 0.3.1

- The first published release on module API 5, with the WittyModule 0.5.4 workflows. The tag v0.3.0 was made with workflows that couldn't build it and was never published.

## 0.3.0

- **WittyCD 0.3.0: module API 5.** WittyCD owns the CD player: its page in the web app (`/cd/:id`, the web part's `register`), and the engine that plays a disc through the app's audio element (the app's audio-engine slot), moved from the server file for file. Finding which album a disc is has its own routes, `GET /api/modules/wittycd/cds/{id}/matches` and `POST /api/modules/wittycd/cds/{id}/identify` (administrators), which ask the server's host API: the server still asks MusicBrainz and fetches the cover, so the process that reads an image never has a network. On every app, the TV apps among them, the page `wittycd-identify` does the same, from its source `wittycd.matches` and its command `wittycd.identify`. The one program is both the helper for one image and the module's service. Built on WittyModule 0.5.4 and module API 5.
- **WittyCD 0.2.1:** built for module API 4: it carries `sdui.json` (its theme scope, for the theme editor), kept equal to `UI()` by a test. Its pages stay the server's own disc pages.
- **WittyCD 0.2.1:** for servers up to 0.8.x. Relicensed to AGPL-3.0-or-later, with the licence header on every source file.
- A helper, `wittycd-module`, is now how a server reaches WittyCD, with no copy compiled in.
- A cue sheet can split a sound file in any format: a host with FFmpeg sets `ForeignAudio` to make FLAC of what this package doesn't read itself.
- WittyCD is now a project of its own, developed and released from this repository.
