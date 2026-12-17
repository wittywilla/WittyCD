# Port notes: CHD

Files: `crates/witty-cd/src/lzma.rs`, `src/chd.rs`, tests in `src/tests/chd.rs` and `src/tests/fuzz_chd.rs` (declared in `tests/mod.rs`).

| Go test | Rust test |
|---|---|
| chd_test.go:TestCHDHandBuilt | tests/chd.rs::chd_hand_built (waits on core) |
| TestCHDPregapNotStored | tests/chd.rs::chd_pregap_not_stored (waits on core) |
| TestCHDRefusals | tests/chd.rs::chd_refusals (waits on core) |
| TestCHDWithParentIsRefused | tests/chd.rs::chd_with_parent_is_refused (waits on core) |
| TestCHDHunkPastTheEnd | tests/chd.rs::chd_hunk_past_the_end (waits on core) |
| TestCHDCRC | tests/chd.rs::chd_crc (passes) |
| TestCHDFromChdman | tests/chd.rs::chd_from_chdman (waits on core, FLAC) |
| TestChdmanMadeImages | tests/chd.rs::chdman_made_images (skips without WITTYCD_CHDMAN) |
| TestChdmanZstdIsRefused | tests/chd.rs::chdman_zstd_is_refused (skips) |
| TestChdmanGraphics | tests/chd.rs::chdman_graphics (skips) |
| TestChdmanFixtures | tests/chd.rs::chdman_fixtures (skips) |
| TestHuffmanRefusesNonsense | tests/chd.rs::huffman_refuses_nonsense (passes) |
| TestLZMAVector | tests/chd.rs::lzma_vector (passes) |
| fuzz_chd_test.go:FuzzCHD | tests/fuzz_chd.rs::fuzz_chd (waits on core, FLAC) |
| FuzzFlacSource | tests/fuzz_chd.rs::fuzz_flac_source (waits on FLAC, core) |
| FuzzCHDHunk | tests/fuzz_chd.rs::fuzz_chd_hunk (waits on FLAC stub) |
| FuzzLZMA | tests/fuzz_chd.rs::fuzz_lzma (passes) |

Not ported: BenchmarkChdman (benchmarks are skipped).

Design notes: `chdGraphics` snapshots the disc's extents when the layout is done (it can't borrow the `Disc`).
`inflate_to` uses miniz_oxide with a non-wrapping output buffer of exactly `dst`'s size.
The mixed.chd bitmap check reopens the file with `open_chd` since an `Arc<dyn ReadAt>` can't be downcast.
Core helpers not yet merged are copied locally as `chd_tone`, `chd_write`, `chd_read_all`, `chd_has_warning`.
No contract changes.
