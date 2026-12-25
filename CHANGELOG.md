# Changelog

What changed in WittyCD, newest first. What changed before it had a repository of its own is in the
[WittyMediaServer changelog](https://github.com/wittywilla/WittyMediaServer/blob/master/CHANGELOG.md).

## Unreleased

- On Windows, a cover picture beside a disc is found again.

## 0.5.0

### What's new

- **Fixed: a CD image in a films, series or videos library** opened in the music player, which couldn't load it. The CD player takes it now; scan the library again for one already there.
- **Fixed: "Check this disc" on a CD's page** was missing; it now runs and says what it found.
- **Fixed: the CD player asked for a picture of a disc that has none.** It now shows its own placeholder.
- On WittyDisc 6f168e2: the disc engine's errors are standard Rust errors (a kind, and the cause behind each), and ISO data tracks read Joliet and Rock Ridge names.
- **A scan finds each disc's album by itself**, by its table of contents alone, unless an administrator turns "Find each disc's album online" off. A disc that could be several albums keeps its own names until somebody chooses, and names already found or chosen are never replaced. A server with no internet asks once, not for every disc.
- **Discs open on the new server**, which keeps its own kind for an item a module claims.
- **Discs have covers**, in the library and in the CD player: the picture beside the disc (named after it, or cover, folder or front), else the cover of the album it was found to be. A picture an administrator chose always stays.
- **Written in Rust, for WittyMediaServer 0.10.** Module API 7. The engine (`witty-disc-image`, now in WittyDisc and shared with the other disc modules and the player) and the module are Rust, the CD player is a view, and one program is the module and the command-line tool.
- **Looking up an album happens in the module**, through the server's egress proxy. The engine has no network code, and a test says so.
- The disc plays on in the app's own player when you leave the CD player, at the same place on the disc, and that player's visualizer and Play On work with it.
- The compressed (AAC) sound quality and splitting a sheet's MP3 or other sound file work through the host's `transcode` (SDK bc41817); a sheet's audio in a folder of its own is found by its path.

- **Audio hidden before track 1 is a track of its own** (00): in the list, in your own order, with repeat and at the display.
- **A disc carries on where you left it,** for each person, when the server keeps places for the module.
- **An administrator can pick a disc image in diagnostics** and be told what is wrong with it.
- **A check can compare the disc with other people's copies** in the AccurateRip and CUETools databases (setting "Compare discs with other people's copies", off; `wittycd check --compare`). Only the table of contents is sent: the checksums are compared here.
- **The drive's sound when a disc goes in** plays in the CD player, unless a person turns it off.
- Media keys, headset buttons and the lock screen work the CD player through the browser's media session.

### Changed and fixed

- The player is a view with a plain page for apps that draw no views. It no longer has the visualizer, which was the app's own plugin.
- Streams: WAV and plain samples answer byte ranges; FLAC starts from any sample.
- At most four discs stay open, each let go of after five idle minutes; images are read in blocks of 256 KiB through a bounded cache.
- The matches route says when every match is one album (`sameAlbum`).
- **The library scan judges every disc file by what it holds** (LIB-022), reading it through the host's `readScanFile` (only a few small parts of it). A sheet or container (`.cue`, `.toc`, `.ccd`, `.mds`, `.nrg`, `.chd`) is opened as a disc and claimed when it plays as an audio CD; a DVD's or a data disc's sheet goes to the other disc modules, and a cue sheet over separate compressed songs leaves the songs to be scanned as songs. A claimed sheet lists the data files it names, as it spells them, so the server makes one item of the sheet and its files (in place of grouping them by name) and finds a file named in another case. A `.iso`, `.img` or `.bin` on its own is claimed only when it holds CD audio and nothing else. A file bigger than a CD is never read, and one that can't be read isn't claimed. `.mds` sheets are scanned too.
- **Playing a disc is a play session at the server** (capability `sessions`): it shows in now playing and counts as the person's music and screen time, one session for a play however many requests it takes, ended two minutes after nothing more is read. When the server ends it (screen time used up, music turned off, signed out) the stream stops, and asking again is refused with the server's reason.
- **Finding the album uses the module's own page command `wittycd:identify`** (SDUI 9): it answers a refresh, or the field's error for a release that isn't a MusicBrainz id. The route `identifyCd` stays for the web player.

### Developer notes

- **A clean install in CI** (`clean-install.yml`): the module is packed as a release packs it, and on Linux, macOS and Windows its program is checked to load only the system's own libraries and reads the whole of an audio CD image the job makes; on Linux it runs in a bare Debian container with no network and 64 MB of memory. The module ships no other library: its engine and FLAC are Rust. The check found that the Windows program needed the Visual C++ runtime (VCRUNTIME140.dll), which a Windows PC has only after installing it; the program now carries its C runtime inside it, which `witty pack` sees to.

- `wittycd info` and `check` take `--json` (was `-json`), have `--help`, and write serde_json's pretty JSON.
- Release builds are optimised for speed (opt-level 3). Album lookups use TLS with aws-lc-rs and post-quantum key exchange.
- Tests: `cargo test --workspace` and `npm test`; every parity row names its test (docs/port-notes/module.md). The design is in docs/DESIGN.md.
- On the final 0.10 SDK (WittyMediaSDK 1a48f7a): a person is known by a text id, and the settings page names each sound quality. CI, releases and withdrawing a version are the SDK's shared workflows, on its `testing` branch.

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
