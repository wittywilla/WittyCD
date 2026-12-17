# Port notes: CORE

Owner of `disc.rs`, `source.rs`, `cue.rs`, `cdtext.rs`, `graphics.rs`, `inspect.rs`, `check.rs`,
`discid.rs`, `sheetfiles.rs`, `stream.rs`, `tests/util.rs` and `tests/mod.rs` in `crates/witty-cd/src`.

## Go test -> Rust test

| Go (file:function) | Rust (path::function) |
|---|---|
| wittycd_test.go:TestMusicBrainzID | tests::wittycd::music_brainz_id |
| wittycd_test.go:TestCDDBID | tests::wittycd::cddb_id |
| wittycd_test.go:TestParseMSF | tests::wittycd::parse_msf_reads_sectors |
| wittycd_test.go:TestOpenCue | tests::wittycd::open_cue |
| wittycd_test.go:TestWholeDiscIsTheImage | tests::wittycd::whole_disc_is_the_image |
| wittycd_test.go:TestProgramOrder | tests::wittycd::program_order |
| wittycd_test.go:TestRipAPI | tests::wittycd::rip_api |
| wittycd_test.go:TestWAV | tests::wittycd::wav |
| wittycd_test.go:TestByteOrderIsDetected | tests::wittycd::byte_order_is_detected |
| wittycd_test.go:TestHiddenTrack | tests::wittycd::hidden_track |
| wittycd_test.go:TestMixedModeAndExtra | tests::wittycd::mixed_mode_and_extra |
| wittycd_test.go:TestMultiFileCueWithGapInPreviousFile | tests::wittycd::multi_file_cue_with_gap_in_previous_file |
| wittycd_test.go:TestWAVThatIsNotCDAudioIsRefused | tests::wittycd::wav_that_is_not_cd_audio_is_refused |
| wittycd_test.go:TestSheetCantLeaveItsFolder | tests::wittycd::sheet_cant_leave_its_folder |
| wittycd_test.go:TestTruncatedImage | tests::wittycd::truncated_image |
| wittycd_test.go:TestNoiseAndDTSAreCalledOut | tests::wittycd::noise_and_dts_are_called_out |
| wittycd_test.go:TestRawAudioImage | tests::wittycd::raw_audio_image |
| wittycd_test.go:TestCueTextEncodings | tests::wittycd::cue_text_encodings |
| wittycd_test.go:TestCDTextFile | tests::wittycd::cd_text_file |
| wittycd_test.go:TestCDGSidecar | tests::wittycd::cdg_sidecar |
| wittycd_test.go:TestDeemphasisCurve | tests::wittycd::deemphasis_curve |
| wittycd_test.go:TestDeemphasisAppliesAndIsStateless | tests::wittycd::deemphasis_applies_and_is_stateless |
| wittycd_test.go:TestFLACFrameHeaderAndSpeed | tests::wittycd::flac_frame_header_and_speed (waits on FLAC's encoder) |
| wittycd_test.go:BenchmarkFLAC | skipped (benchmark) |
| audit_test.go:TestAIFFMustBeCDAudio | tests::audit::aiff_must_be_cd_audio |
| audit_test.go:TestSheetCantLeaveThroughALinkedFolder | tests::audit::sheet_cant_leave_through_a_linked_folder |
| audit_test.go:TestResolveBesideOtherSoundExtension | tests::audit::resolve_beside_other_sound_extension |
| foreign_test.go:TestSheetOverAForeignFile | tests::foreign::sheet_over_a_foreign_file |
| fuzz_test.go:FuzzCue | tests::fuzz::fuzz_cue (6 seeds + 2000 mutations) |
| fuzz_test.go:FuzzCDText | tests::fuzz::fuzz_cd_text (3 seeds + 5000 mutations) |
| fuzz_test.go:FuzzRawImage | tests::fuzz::fuzz_raw_image (2 seeds + 300 mutations of 80-sector files) |

## Added for the old server's rows (internal/cd on rust-server-0.10)

| Row | Rust test |
|---|---|
| BIM-234 per-track compressed audio is songs, not an image; missing files still an image | tests::wittycd::sheet_files_per_track_compressed_audio_is_songs |
| BIM-234 names resolved beside, any case, never outside (cue and toc FILE lines) | tests::wittycd::sheet_files_resolved_beside |
| BIM-235 BOM, then UTF-8, else cp1252; UTF-16 surrogates | tests::wittycd::sheet_text_encodings |
| BIM-236/237 loops, empty and over-long programs, reads at and past the end | tests::wittycd::program_loops |
| BIM-240 TOC lookup string, facts, check, progress stop, silence | tests::wittycd::toc_lookup_and_facts |
| Go regexps of SheetFiles, hand-written here | sheetfiles::tests::file_lines_read_as_go_regexps_do |

The server's copies (types.go, disc.go) do nothing the engine doesn't: its `SheetFiles`,
`resolveBeside`, `sheetText` and disc ids are the engine's, minus the engine's later additions
(other sound extensions, foreign-audio fallbacks).

## Waiting on other owners

- tests::wittycd::flac_frame_header_and_speed: FLAC's `flac::enc::write_flac`.

## Notes

- Go's `Close` is gone: a `Disc` drops its files. `Disc::new(fs, path)` (crate-private) makes an empty disc.
- Go's `ReadAt` returning `io.EOF` with a short count is `Ok(n)` with `n` short; `Ok(0)` at the end.
- Go's `sync.Pool` buffer for de-emphasis is a local 64 KiB `Vec`.
- The two SheetFiles regexps are hand-written matchers (no regex crate); unit-tested against cases.
- An AIFF SSND chunk shorter than its own 8-byte header gives 0 bytes of samples, not a negative count.
- No contract changes.
