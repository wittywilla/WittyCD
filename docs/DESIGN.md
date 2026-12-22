# WittyCD: design

How WittyCD is built, and why. The parity rows (CD-001 to CD-059, BIM-234 to BIM-244), each with the test that
proves it, are in [port-notes/module.md](port-notes/module.md).

## What it is

- **The engine, `witty-disc-image` in WittyDisc** (shared with the DVD and Blu-ray modules and WittyMediaPlayer): disc images (cue, toc, ccd, nrg, chd, mds and raw), CD-TEXT, disc
  ids, gapless streams as WAV, samples or FLAC, CD+G, the whole-disc check, and data tracks' user data. Pure Rust,
  `unsafe_code = "forbid"`, no network, and it reads files only through `fs::Fs`. Its tests, the engine rows' tests
  below among them, are in WittyDisc's `crates/witty-disc-image/src/tests/`; WittyCD opens discs with
  `Disc::open_audio`.
- **`crates/wittycd`, the module and the command-line tool in one binary**: `wittycd info|check` is the tool; with no
  arguments it is the module that a host starts. It holds the routes (`api.json`), the scan's
  identify and describe, the administrator's check of open discs, and the matches source of `screens.json`.
- **`crates/wittycd-lookup`, which album a disc is**, for any program: MusicBrainz, the Cover Art Archive and the
  databases of other people's copies.
- **The player, `views.player`**: the TypeScript page in `src/`, built by `scripts/build.mjs` into `web/dist/player`.
  It talks only to the bridge (`src/host.ts`). `screens.json` has a page `wittycd-player` as the fallback for apps that
  draw no views, and the page `wittycd-identify` ("Find this album").
- **`witty.json`, `api.json`, `settings.json`, `screens.json`** replace `module.json`, `integration.json` and `sdui.json`.

## Decisions

- **Its own FLAC and LZMA, not crates.** The decoder gives random access with a damaged frame read as silence and
  bit-exact results; a crate would not. Memory is bounded: nothing decodes a whole image.
- **`miniz_oxide` for deflate** (CHD hunks), writing into a buffer of exactly the hunk's size.
- **The engine reads only through `fs::Fs`.** The module's `ItemFs` is an item's files as a made-up folder, so a sheet
  finds what it names beside it and nothing outside; the tests use the same trait over memory.
- **Lookups are a library, `crates/wittycd-lookup`**, that knows no server, so the player uses the same one. Its caller
  gives the program's name, the proxy (here the host's egress proxy, `HTTPS_PROXY`) and the hosts it may reach (here
  the ones `witty.json` lists). Redirects are held to that list too. One request a second for the whole program. The engine has no network code, and a
  test greps for it (CD-057).
- **Images are read through `readItemFile` in 256 KiB blocks** with a bounded cache of 8 blocks (2 MiB) for each disc.
- **At most 4 discs are open**, each let go of after 5 idle minutes (a sweep every minute); a disc whose files changed
  is read afresh; whoever uses a disc keeps it alive.
- **One binary for module and CLI**, so a bug report can be made with the same program the server runs. Its
  arguments are clap's (`--json`, `--help`, `--version`) and its JSON is serde_json's.
- **The player is a view with a fallback page**, the same on every platform. It has no visualizer (that was the app's
  plugin).
- **The disc's year and the compressed answer's `session` are left out when unknown**, because the SDK's API
  documents have no null types.
- **`api.json` is in the SDK's subset**: one good answer for a route (the byte-range 206 is described in the 200), JSON
  responses only (the raw CD+G answer exists but isn't documented), a named schema for every body.
- **TLS with rustls's default provider, aws-lc-rs**, post-quantum key exchange first. Every lookup goes through the
  host's egress proxy (`HTTPS_PROXY`), which allows only the hosts in `witty.json`'s `network` permission.
- **Release builds are optimised for speed** (opt-level 3, LTO). Size is reported, never a limit. On Windows `witty pack` links
  the C runtime into the program, so a PC with nothing installed runs it.

## What it uses from the SDK

The module is built on the SDK at `1a48f7a`: `witty` in `Cargo.toml` and the action in `clean-install.yml` are pinned there. The CI, release and withdraw workflows are the SDK's shared ones on `testing`, as `witty workflows` writes them. Rust is 1.96 (`rust-toolchain.toml`, `rust-version`).

- **transcode `route`, `file` and `output`**:
  - The compressed (AAC) stream is `route {operationId: "cdStream"}` with profile `audio-hls`.
  - A sheet's MP3 or other sound file becomes FLAC through `file` and `output {flac, 44100, 16, 2, to: "data:<path>"}`.
  - These make CD-034, CD-035 and BIM-238 done.
- **`ItemFile.path`**: a sheet's audio in a folder of its own is found.
- **`witty.media`**: the stream and cover addresses. The bridge answers a string.
- **`extends.players[].stream = "cdStream"`**: the app's own player plays the disc.
  - With no format, `cdStream` answers WAV, so that player can seek with `Range`. The view always names its format.
  - Leaving the view while it plays (`pagehide`) hands the disc to that player with `witty.play`, at its place on the whole disc (`discPlace`). "Play on another device" does the same and pauses the view.
  - The visualizer and Play On are that player's. This makes CD-051 done, and CD-045 and CD-049 with it.
- **scan identify `files`**: a claimed sheet lists the data files it names, so the server makes one item of them.
- **`extends.diagnose`** (kind `cd`): an image an administrator picks by its path, read by the disc modules' shared
  `witty_disc_check::module::diagnose`, one at a time.
- **History** (`history.read`, `history.write`, both optional): the place a person left a disc, in seconds into the
  whole-disc stream, which is what the app's own player counts in too.
- **`Item` doesn't say which module claimed it**, so `cd_item` still tells a disc by its files' endings.
  For the second SDK pin: when `Item` has its module and kind, `cd_item` in `routes.rs` asks those instead.

## Hidden audio, and other people's copies

- **Audio before track 1 is track 0**, in the stream route, the player's list, programs, repeat and rips. A disc
  still starts at track 1; rewinding off its start finds it.
- **Comparing copies** (`compareCopies`, off): the check asks the AccurateRip and CUETools databases with the table of
  contents alone, and compares the checksums here. The disc is read a second time only when one of them knows it.
  A track that differs is told, not called a fault: another pressing differs too.
- **The sound of the disc going in** is worked out in the page (`src/sound.ts`); there is no recording.

**Decision:** `cdStream` is `/cds/{item}/stream`, while every other route takes `{id}`. The host fills a player's stream route only through a parameter named `item` (module-sdk, and EXTENSION-POINTS.md under Players). `witty check` will refuse a stream route without one (WM1020).

## The visualizer and "Play on another device" (CD-045, CD-049)

Neither is dropped: the owner wants no feature missing. Both are the app's own player's, which a view's
frame can't reach. Through the SDK's player `stream` and `witty.media` (CD-051) a CD plays in the app's own
player, and with it come the app's visualizer (the V key and button, when the app has one) and its play-on
button. Decided 2026-12-17 with the disc
modules' coordinator, for the owner's rule that nothing goes missing.
