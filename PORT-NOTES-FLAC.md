# Port notes: FLAC

Go test (flacdec_test.go) -> Rust test (crates/witty-cd/src/tests/flacdec.rs)

| Go | Rust |
|---|---|
| TestFlacRoundTrip | tests::flacdec::flac_round_trip |
| TestFlacProgramStartingPartWay | flac_program_starting_part_way |
| TestFlacLengthsAroundABlock | flac_lengths_around_a_block (PcmSource over a Vec) |
| TestFlacCueEndToEnd | flac_cue_end_to_end (waits on CORE: Disc::open, Stream) |
| TestFlacCueOneFileEachTrack | flac_cue_one_file_each_track (waits on CORE) |
| TestFlacRefusesWhatIsNotCDAudio | flac_refuses_what_is_not_cd_audio |
| TestFlacDamagedFrameIsSilence | flac_damaged_frame_is_silence |
| TestFlacCutShort | flac_cut_short |
| TestFlacUnknownLength | flac_unknown_length |
| TestFlacSeekTable | flac_seek_table |
| TestFlacSeekReadsLittle | flac_seek_reads_little |
| TestFlacManyListeners | flac_many_listeners |
| TestFlacEveryKindOfSubframe | flac_every_kind_of_subframe |
| TestFlacVariableBlockSizes | flac_variable_block_sizes |
| TestFlacFromAnotherEncoder | flac_from_another_encoder |
| TestFFmpegDecodesOurFLAC | ffmpeg_decodes_our_flac (skips without ffmpeg) |
| TestFlacFromRealEncoders | flac_from_real_encoders (skips without ffmpeg and flac) |

Benchmarks skipped. `flacOf` uses a `PcmSource` over a `Vec<u8>` instead of a Disc.

Differences: `new_flac_source` wraps `open_flac`, which returns the concrete `Arc<FlacSource>` (tests read
`points_len()` / `first_frame()`). `ReadAt` at or past the end gives `Ok(0)`, a short read a short count (no EOF error).
`FLAC_BLOCK` lives in enc.rs; `BitWriter` and `put_utf8` are `pub(crate)` for the tests. The encoder reads through
`PcmSource`; a source that stops short is an `UnexpectedEof` error. No contract changes.
