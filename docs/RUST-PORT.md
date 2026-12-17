# WittyCD on module API 7, in Rust

What changed in the port from Go, which old test became which new test, and what is waiting on the SDK.
The parity rows (CD-001 to CD-059, BIM-234 to BIM-244), one line each, are in
[docs/port-notes/LMODULE.md](../docs/port-notes/LMODULE.md).

## What it is now

- **`crates/witty-cd`, the engine**: audio CD images as discs (cue, toc, ccd, nrg, chd and raw), CD-TEXT, disc ids,
  gapless streams as WAV, samples or FLAC, CD+G, and the whole-disc check. Pure Rust, `unsafe_code = "forbid"`,
  no network, and it reads files only through `fs::Fs`.
- **`crates/wittycd`, the module and the command-line tool in one binary**: `wittycd info|check` is the tool; with no
  arguments it is the module that a host starts. It holds the routes (`api.json`), the album lookup, the scan's
  identify and describe, the administrator's check of open discs, and the matches source of `screens.json`.
- **The player, `views.player`**: the TypeScript page in `src/`, built by `scripts/build.mjs` into `web/dist/player`.
  It talks only to the bridge (`src/host.ts`). `screens.json` has a page `wittycd-player` as the fallback for apps that
  draw no views, and the page `wittycd-identify` ("Find this album").
- **`witty.json`, `api.json`, `settings.json`, `screens.json`** replace `module.json`, `integration.json` and `sdui.json`.

## Decisions

- **Its own FLAC and LZMA, not crates.** The decoder gives random access with a damaged frame read as silence and
  exactly the behaviour of the Go code; a crate would not. Memory is bounded: nothing decodes a whole image.
- **`miniz_oxide` for deflate** (CHD hunks), writing into a buffer of exactly the hunk's size.
- **The engine reads only through `fs::Fs`.** The module's `ItemFs` is an item's files as a made-up folder, so a sheet
  finds what it names beside it and nothing outside; the tests use the same trait over memory.
- **Lookups moved into the module**, through the host's egress proxy (`HTTPS_PROXY`), one request a second for the
  whole program, only to the hosts `witty.json` lists (`lookup::host_allowed`). The engine has no network code, and a
  test greps for it (CD-057).
- **Images are read through `readItemFile` in 256 KiB blocks** with a bounded cache of 8 blocks (2 MiB) for each disc.
- **At most 4 discs are open**, each let go of after 5 idle minutes (a sweep every minute); a disc whose files changed
  is read afresh; whoever uses a disc keeps it alive.
- **One binary for module and CLI**, so a bug report can be made with the same program the server runs.
- **The player is a view with a fallback page**, the same on every platform. It has no visualizer (that was the app's
  plugin).
- **The disc's year and the compressed answer's `session` are left out when unknown**, because the SDK's API
  documents have no null types.
- **`api.json` is in the SDK's subset**: one good answer for a route (the byte-range 206 is described in the 200), JSON
  responses only (the raw CD+G answer exists but isn't documented), a named schema for every body.

## Go test -> Rust test

The engine (from `docs/port-notes/{core,flac,chd,formats}.md`, completed from the Go sources): `crates/witty-cd/src/tests/`.

| Go | Rust |
|---|---|
| `audit_test.go:TestAIFFMustBeCDAudio` | `tests::audit::aiff_must_be_cd_audio` |
| `audit_test.go:TestResolveBesideOtherSoundExtension` | `tests::audit::resolve_beside_other_sound_extension` |
| `audit_test.go:TestSheetCantLeaveThroughALinkedFolder` | `tests::audit::sheet_cant_leave_through_a_linked_folder` |
| `ccd_test.go:TestCCDBinAndMSF` | `tests::ccd::ccd_bin_and_msf` |
| `ccd_test.go:TestCCDDamage` | `tests::ccd::ccd_damage` |
| `ccd_test.go:TestCCDExtra` | `tests::ccd::ccd_extra` |
| `ccd_test.go:TestCCDMixedModeWithScrambledData` | `tests::ccd::ccd_mixed_mode_with_scrambled_data` |
| `ccd_test.go:TestCCDSecondSessionAudio` | `tests::ccd::ccd_second_session_audio` |
| `ccd_test.go:TestCCDThroughImg` | `tests::ccd::ccd_through_img` |
| `ccd_test.go:TestOpenCCD` | `tests::ccd::open_ccd` |
| `chd_test.go:BenchmarkChdman` | `skipped (benchmark)` |
| `chd_test.go:TestCHDCRC` | `tests::chd::chd_crc` |
| `chd_test.go:TestCHDFromChdman` | `tests::chd::chd_from_chdman` |
| `chd_test.go:TestCHDHandBuilt` | `tests::chd::chd_hand_built` |
| `chd_test.go:TestCHDHunkPastTheEnd` | `tests::chd::chd_hunk_past_the_end` |
| `chd_test.go:TestCHDPregapNotStored` | `tests::chd::chd_pregap_not_stored` |
| `chd_test.go:TestCHDRefusals` | `tests::chd::chd_refusals` |
| `chd_test.go:TestCHDWithParentIsRefused` | `tests::chd::chd_with_parent_is_refused` |
| `chd_test.go:TestChdmanFixtures` | `tests::chd::chdman_fixtures` |
| `chd_test.go:TestChdmanGraphics` | `tests::chd::chdman_graphics` |
| `chd_test.go:TestChdmanMadeImages` | `tests::chd::chdman_made_images` |
| `chd_test.go:TestChdmanZstdIsRefused` | `tests::chd::chdman_zstd_is_refused` |
| `chd_test.go:TestHuffmanRefusesNonsense` | `tests::chd::huffman_refuses_nonsense` |
| `chd_test.go:TestLZMAVector` | `tests::chd::lzma_vector` |
| `flacdec_test.go:BenchmarkFlacDecode` | `skipped (benchmark)` |
| `flacdec_test.go:BenchmarkFlacSeek` | `skipped (benchmark)` |
| `flacdec_test.go:TestFFmpegDecodesOurFLAC` | `tests::flacdec::ffmpeg_decodes_our_flac` |
| `flacdec_test.go:TestFlacCueEndToEnd` | `tests::flacdec::flac_cue_end_to_end` |
| `flacdec_test.go:TestFlacCueOneFileEachTrack` | `tests::flacdec::flac_cue_one_file_each_track` |
| `flacdec_test.go:TestFlacCutShort` | `tests::flacdec::flac_cut_short` |
| `flacdec_test.go:TestFlacDamagedFrameIsSilence` | `tests::flacdec::flac_damaged_frame_is_silence` |
| `flacdec_test.go:TestFlacEveryKindOfSubframe` | `tests::flacdec::flac_every_kind_of_subframe` |
| `flacdec_test.go:TestFlacFromAnotherEncoder` | `tests::flacdec::flac_from_another_encoder` |
| `flacdec_test.go:TestFlacFromRealEncoders` | `tests::flacdec::flac_from_real_encoders` |
| `flacdec_test.go:TestFlacLengthsAroundABlock` | `tests::flacdec::flac_lengths_around_a_block` |
| `flacdec_test.go:TestFlacManyListeners` | `tests::flacdec::flac_many_listeners` |
| `flacdec_test.go:TestFlacProgramStartingPartWay` | `tests::flacdec::flac_program_starting_part_way` |
| `flacdec_test.go:TestFlacRefusesWhatIsNotCDAudio` | `tests::flacdec::flac_refuses_what_is_not_cd_audio` |
| `flacdec_test.go:TestFlacRoundTrip` | `tests::flacdec::flac_round_trip` |
| `flacdec_test.go:TestFlacSeekReadsLittle` | `tests::flacdec::flac_seek_reads_little` |
| `flacdec_test.go:TestFlacSeekTable` | `tests::flacdec::flac_seek_table` |
| `flacdec_test.go:TestFlacUnknownLength` | `tests::flacdec::flac_unknown_length` |
| `flacdec_test.go:TestFlacVariableBlockSizes` | `tests::flacdec::flac_variable_block_sizes` |
| `foreign_test.go:TestSheetOverAForeignFile` | `tests::foreign::sheet_over_a_foreign_file` |
| `fuzz_chd_test.go:FuzzCHD` | `tests::fuzz_chd::fuzz_chd` |
| `fuzz_chd_test.go:FuzzCHDHunk` | `tests::fuzz_chd::fuzz_chd_hunk` |
| `fuzz_chd_test.go:FuzzFlacSource` | `tests::fuzz_chd::fuzz_flac_source` |
| `fuzz_chd_test.go:FuzzLZMA` | `tests::fuzz_chd::fuzz_lzma` |
| `fuzz_formats_test.go:FuzzCCD` | `tests::fuzz_formats::fuzz_ccd` |
| `fuzz_formats_test.go:FuzzNRG` | `tests::fuzz_formats::fuzz_nrg` |
| `fuzz_formats_test.go:FuzzTocFile` | `tests::fuzz_formats::fuzz_toc_file` |
| `fuzz_test.go:FuzzCDText` | `tests::fuzz::fuzz_cd_text` |
| `fuzz_test.go:FuzzCue` | `tests::fuzz::fuzz_cue` |
| `fuzz_test.go:FuzzRawImage` | `tests::fuzz::fuzz_raw_image` |
| `nrg_test.go:TestNRGDamage` | `tests::nrg::nrg_damage` |
| `nrg_test.go:TestNRGDaoAlone` | `tests::nrg::nrg_dao_alone` |
| `nrg_test.go:TestNRGExtraWithOtherSectorSizes` | `tests::nrg::nrg_extra_with_other_sector_sizes` |
| `nrg_test.go:TestNRGPregapNotInFile` | `tests::nrg::nrg_pregap_not_in_file` |
| `nrg_test.go:TestNRGTrackAtOnce` | `tests::nrg::nrg_track_at_once` |
| `nrg_test.go:TestNRGTrackNumbersOverNine` | `tests::nrg::nrg_track_numbers_over_nine` |
| `nrg_test.go:TestOpenNRG` | `tests::nrg::open_nrg` |
| `tocfile_test.go:TestOpenTocFile` | `tests::tocfile::open_toc_file` |
| `tocfile_test.go:TestTocFileByteOrder` | `tests::tocfile::toc_file_byte_order` |
| `tocfile_test.go:TestTocFileCantLeaveItsFolder` | `tests::tocfile::toc_file_cant_leave_its_folder` |
| `tocfile_test.go:TestTocFileDamage` | `tests::tocfile::toc_file_damage` |
| `tocfile_test.go:TestTocFileDataTracks` | `tests::tocfile::toc_file_data_tracks` |
| `tocfile_test.go:TestTocFileRenamedRip` | `tests::tocfile::toc_file_renamed_rip` |
| `tocfile_test.go:TestTocFileSamplePositions` | `tests::tocfile::toc_file_sample_positions` |
| `tocfile_test.go:TestTocFileStartWithLength` | `tests::tocfile::toc_file_start_with_length` |
| `wittycd_test.go:BenchmarkFLAC` | `skipped (benchmark)` |
| `wittycd_test.go:TestByteOrderIsDetected` | `tests::wittycd::byte_order_is_detected` |
| `wittycd_test.go:TestCDDBID` | `tests::wittycd::cddb_id` |
| `wittycd_test.go:TestCDGSidecar` | `tests::wittycd::cdg_sidecar` |
| `wittycd_test.go:TestCDTextFile` | `tests::wittycd::cd_text_file` |
| `wittycd_test.go:TestCueTextEncodings` | `tests::wittycd::cue_text_encodings` |
| `wittycd_test.go:TestDeemphasisAppliesAndIsStateless` | `tests::wittycd::deemphasis_applies_and_is_stateless` |
| `wittycd_test.go:TestDeemphasisCurve` | `tests::wittycd::deemphasis_curve` |
| `wittycd_test.go:TestFLACFrameHeaderAndSpeed` | `tests::wittycd::flac_frame_header_and_speed` |
| `wittycd_test.go:TestHiddenTrack` | `tests::wittycd::hidden_track` |
| `wittycd_test.go:TestMixedModeAndExtra` | `tests::wittycd::mixed_mode_and_extra` |
| `wittycd_test.go:TestMultiFileCueWithGapInPreviousFile` | `tests::wittycd::multi_file_cue_with_gap_in_previous_file` |
| `wittycd_test.go:TestMusicBrainzID` | `tests::wittycd::music_brainz_id` |
| `wittycd_test.go:TestNoiseAndDTSAreCalledOut` | `tests::wittycd::noise_and_dts_are_called_out` |
| `wittycd_test.go:TestOpenCue` | `tests::wittycd::open_cue` |
| `wittycd_test.go:TestParseMSF` | `tests::wittycd::parse_msf_reads_sectors` |
| `wittycd_test.go:TestProgramOrder` | `tests::wittycd::program_order` |
| `wittycd_test.go:TestRawAudioImage` | `tests::wittycd::raw_audio_image` |
| `wittycd_test.go:TestRipAPI` | `tests::wittycd::rip_api` |
| `wittycd_test.go:TestSheetCantLeaveItsFolder` | `tests::wittycd::sheet_cant_leave_its_folder` |
| `wittycd_test.go:TestTruncatedImage` | `tests::wittycd::truncated_image` |
| `wittycd_test.go:TestWAV` | `tests::wittycd::wav` |
| `wittycd_test.go:TestWAVThatIsNotCDAudioIsRefused` | `tests::wittycd::wav_that_is_not_cd_audio_is_refused` |
| `wittycd_test.go:TestWholeDiscIsTheImage` | `tests::wittycd::whole_disc_is_the_image` |

The module:

| Go | Rust |
|---|---|
| `api/api_test.go:TestRoutes` | wittycd: tests::api::routes (+ identify_goes_back_to_the_discs_own_names, cover_is_a_picture_for_a_release) |
| `api/api_test.go:TestItems` | wittycd: tests::api::items |
| `api/api_test.go:TestDual` | wittycd: tests::api::dual (one program is the module and the tool; there is no local listener to start) |
| `lookup/lookup_test.go:TestFindSendsOnlyTheTableOfContents` | wittycd: tests::lookup::find_sends_only_the_table_of_contents |
| `lookup/lookup_test.go:TestUnknownDiscAndABusyService` | wittycd: tests::lookup::unknown_disc_and_a_busy_service |
| `lookup/lookup_test.go:TestLookup` | wittycd: tests::lookup::lookup_release_and_cover (+ lookups_keep_to_one_request_a_second, only_the_listed_hosts_are_reached) |
| `lookup/lookup_test.go:TestSameAlbum` | wittycd: tests::lookup::same_album_needs_no_asking |
| `lookup/lookup_test.go:TestBadIDs` | wittycd: tests::lookup::bad_ids |
| `sdui_test.go:TestSDUIFileIsCurrent` | wittycd: tests::manifest::sdui_file_is_current (screens.json against the program) |
| `sdui_test.go:TestSDUIMatchesTheManifest` | wittycd: tests::manifest::sdui_matches_the_manifest |
| `integration_test.go:TestIntegrationFile` | wittycd: tests::manifest::integration_file (+ manifest_names_what_the_program_uses, api_json_is_the_routes_of_the_program) |

New in this port:

| What | Rust |
|---|---|
| `CD-057, the engine has no network code` | wittycd: tests::engine::engine_has_no_network_code, only_the_lookup_speaks_to_the_network |
| ``wittycd info -json`, `check -json` and exit codes` | wittycd: tests::cli::* (6) |
| `The stream route: Range of WAV and samples, FLAC from a sample, the slot limit` | wittycd: tests::stream::* (8) |
| `Items read in 256 KiB blocks, discs open at most 4, the check, the scan` | wittycd: tests::itemfs::* (6) |

Also: `npm test` runs 22 node tests of the view (`tests/*.test.mjs`, `scripts/test-web.mjs`); `scripts/browser.mjs`
drives it in a headless browser with a made-up host (muted).

## Resume here

*As of 2026-12-17.*

**In flight (WIP commit, tests not yet run):** SDK pin a514288, which has `witty.media` and `extends.players[].stream`. Done so far:

- `src/witty.js` is the new bridge, and `host.ts` takes the string `witty.media` answers; `canStream` is gone.
- `witty.json` has `players[0].stream = "cdStream"`, and cdStream's default format is now WAV, so the app's player can seek with Range.
- `engine.ts` has `discPlace`, and the view hands the disc to the app's player on `pagehide` while it plays (CD-051).

Left to do:

1. Update `tests/host.test.mjs`:
   - `media` now returns a string, and there is no `canStream`.
   - `play` gets the place from `discPlace`.
2. Add tests:
   - `discPlace` in `tests/engine.test.mjs`.
   - In `scripts/test-web.mjs`: `players[0].stream === 'cdStream'`.
   - In Rust: cdStream with no format answers WAV with ranges.
3. Run `cargo test`, clippy, `npm test`, `witty check --strict` and `witty test`.
4. Flip CD-051, CD-045 and CD-049 in `docs/port-notes/module.md` and in a WittyMediaServer parity PR.
5. Ask module-sdk to confirm that the host fills a stream route's item into its single path parameter (`{id}`).

**Open PRs:**

- wittywilla/WittyCD#44 (`rust-0.10` into `testing`)
- wittywilla/WittyMediaServer#1115 and #1132 (all parity rows) are merged.

**Next:**

1. Check that CI is green on #44.
2. When the SDK ships `witty.media` and `extends.players[].stream`:
   - Pin to the new commit.
   - Add `"stream": "cdStream"` to `extends.players[0]` in `witty.json`.
   - Take the stream and cover addresses from `witty.media` in `src/host.ts`.
3. Then finish CD-051, which brings back CD-045 and CD-049. Flip all three in `docs/port-notes/module.md` and in a WittyMediaServer parity PR.

## Waiting on the SDK

The module is built on the SDK at `bc41817` (`sdk/witty-0.10`, the one SDK branch): `witty` in `Cargo.toml` and
both workflows are pinned there. With it, `witty check --strict` and `witty test` pass.

Landed in bc41817 and used:

- **transcode `route`, `file` and `output`**, built as the SDK's typed `TranscodeRequest`, so the build checks
  their shape. The compressed (AAC) stream is `route {operationId: "cdStream"}` with profile `audio-hls`
  (`routes.rs::compressed_request`). FLAC of a sheet's MP3 or other sound file is `file` with
  `output {flac, 44100, 16, 2, to: "data:<path>"}` (`host.rs::foreign_request`). CD-034, CD-035 and BIM-238 are done.
- **`ItemFile.path`**: the engine sees an item's files by their path relative to the item, so a sheet's audio
  in a folder of its own is found (`discs.rs::files_of`).

Not used, by choice:

- **scan identify `files`**: a sheet could claim the sound files it names, but identify can't read the sheet,
  so the group joins a sheet and the image of its name instead, and per-track WAV files are scanned as songs.

Still waiting (not in bc41817):

- **`witty.media` and `extends.players[].stream`** (`src/host.ts`): the player's stream address, and playing on
  in the app's own player. Until then the view hands the disc to the app's player. CD-051, and with it CD-045
  and CD-049, stay partial. When they land, add `"stream": "cdStream"` to `extends.players[0]` in `witty.json`
  and take the stream address from `witty.media`.

## Windows handoff

- Build and test: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, then `npm ci`,
  `npm test`, `witty check --strict`, `witty test`. Set `CARGO_TARGET_DIR` to a folder on a fast disk.
- A Windows PC is reachable as `ssh windows-pc`; repositories are in `D:\WittyDev\Github`. A fresh clone of
  `port/module` (`git clone --branch port/module https://github.com/wittywilla/WittyCD`), then `cargo test -p witty-cd`,
  gave **118 passed** in about 45 s. The 119th, `tests::audit::sheet_cant_leave_through_a_linked_folder`, needs symlinks
  and is `#[cfg(unix)]`. No test plays sound. The module's own tests (`-p wittycd`) were not run on Windows yet.
- Windows specifics: a file's `read_at` uses `seek_read` (`fs.rs`, `#[cfg(windows)]`), so reads share no file
  position; a sheet may name files with backslashes, which `source.rs` turns into `/`, and a name can't leave the
  sheet's folder.
- The module has no local listener on any system: the host starts it and talks to it. The data folder for converted
  FLAC comes from `witty::data()`.

## Decision: the visualizer and "Play on another device" (CD-045, CD-049)

Neither is dropped: the owner wants no feature missing. Both are the app's own player's, which a view's
frame can't reach. Once the SDK's player `stream` and `witty.media` land (CD-051), a CD plays through the
app's own player, and with it come the app's visualizer (the V key and button, when the app has one) and its
play-on button. Until then the rows stay `partial` with that note. Decided 2026-12-17 with the disc
modules' coordinator, for the owner's rule that nothing goes missing.

## Decision: TLS with ring, through the host's egress proxy

The album lookups' HTTPS client (`ureq`) uses rustls with the `ring` provider: it is the smallest, which
suits low-end machines. rustls's default `aws-lc-rs` is larger and needs more of a C toolchain. ring compiles
a little C, so the SDK's module CI installs `musl-gcc` for the static Linux packages (WittyModule
sdk/witty-0.10 at 8e7d00d, which `ci.yml` pins).

The lookups never dial out themselves. Every request goes through the host's egress proxy, which the host
gives the process as `HTTPS_PROXY`. A sandbox without a network leads that address to a local socket, and
the proxy allows only the hosts in `witty.json`'s `network` permission. There is no host fetch, and none is
planned.

rustls marks its ring provider deprecated because it lacks post-quantum key exchange. That is accepted
here: ring is the low-end choice, and a lookup carries only a disc's table of contents. Revisit if ring
gains post-quantum key exchange or if the SDK settles on another provider.
