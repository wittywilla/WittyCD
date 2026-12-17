# Port notes: FORMATS (toc, ccd, nrg)

| Go test | Rust test | Waits on CORE |
|---|---|---|
| tocfile_test.go:TestOpenTocFile | tests/tocfile.rs::open_toc_file | yes |
| TestTocFileByteOrder | tocfile::toc_file_byte_order | yes |
| TestTocFileSamplePositions | tocfile::toc_file_sample_positions | yes |
| TestTocFileStartWithLength | tocfile::toc_file_start_with_length | yes |
| TestTocFileDataTracks | tocfile::toc_file_data_tracks | yes |
| TestTocFileDamage | tocfile::toc_file_damage | yes |
| TestTocFileCantLeaveItsFolder | tocfile::toc_file_cant_leave_its_folder | yes |
| TestTocFileRenamedRip | tocfile::toc_file_renamed_rip | yes |
| ccd_test.go:TestOpenCCD | tests/ccd.rs::open_ccd | yes |
| TestCCDThroughImg | ccd::ccd_through_img | yes |
| TestCCDBinAndMSF | ccd::ccd_bin_and_msf | yes |
| TestCCDMixedModeWithScrambledData | ccd::ccd_mixed_mode_with_scrambled_data | yes |
| TestCCDExtra | ccd::ccd_extra | yes |
| TestCCDSecondSessionAudio | ccd::ccd_second_session_audio | yes |
| TestCCDDamage | ccd::ccd_damage | yes |
| nrg_test.go:TestOpenNRG | tests/nrg.rs::open_nrg | yes |
| TestNRGTrackNumbersOverNine | nrg::nrg_track_numbers_over_nine | yes |
| TestNRGTrackAtOnce | nrg::nrg_track_at_once | yes |
| TestNRGPregapNotInFile | nrg::nrg_pregap_not_in_file | yes |
| TestNRGDaoAlone | nrg::nrg_dao_alone | yes |
| TestNRGExtraWithOtherSectorSizes | nrg::nrg_extra_with_other_sector_sizes | yes |
| TestNRGDamage | nrg::nrg_damage | yes |
| fuzz_formats_test.go:FuzzTocFile / FuzzCCD / FuzzNRG | tests/fuzz_formats.rs::fuzz_toc_file / fuzz_ccd / fuzz_nrg | yes |

Extra unit tests that run now: `toc::tests::*`, `ccd::tests::*`, `nrg::tests::*` (21 tests).
Test helpers `fmt_tone`, `fmt_write`, `fmt_wav_file`, `fmt_has_warning`, `fmt_make_packs` live in tests/tocfile.rs
(with `swapped`, `whole_disc`, `check_layout`); swap for tests/util.rs once CORE lands it.
`GRAPHICS_COMMAND` (0x09) is a local const in tests/nrg.rs. `plainFileBeside` and `graphicsInSectors` are CORE's.
No contract changes. Only difference: invalid UTF-8 bytes in NRG ISRC/UPC text are handled per byte like Go (`lossy`).
