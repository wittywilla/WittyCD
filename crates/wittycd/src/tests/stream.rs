// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The stream route: byte ranges of a WAV and of plain samples, and FLAC from a sample. The disc is
//! read through the same `readItemFile` stand-in the host's is, in blocks.

use super::util::{DISC, Fake, SECTORS, tone};
use crate::routes::{self, State, StreamQuery, do_stream, range};
use axum::{body::to_bytes, http::HeaderMap, response::Response};
use std::sync::Arc;
use witty_disc_image::SAMPLE_BYTES;

const TOTAL: i64 = SECTORS * 588;

fn asked(range: Option<&str>) -> HeaderMap {
    let mut h = HeaderMap::new();
    if let Some(r) = range {
        h.insert("range", r.parse().unwrap());
    }
    h
}

fn q(format: &str, start: &str) -> StreamQuery {
    StreamQuery { format: format.into(), start: start.into(), ..StreamQuery::default() }
}

async fn get(s: &Fake, st: &Arc<State>, q: &StreamQuery, range: Option<&str>) -> Response {
    do_stream(s, st, DISC, q, &asked(range)).await.unwrap_or_else(|p| panic!("{p:?}"))
}

async fn body(r: Response) -> Vec<u8> {
    to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()
}

fn h<'a>(r: &'a Response, name: &str) -> &'a str {
    r.headers().get(name).unwrap_or_else(|| panic!("no {name} in {:?}", r.headers())).to_str().unwrap()
}

/// The range header's parsing, as a browser's audio element and a player's seek make it.
#[test]
fn range_headers() {
    assert_eq!(range(None, 100), Ok(None));
    assert_eq!(range(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
    assert_eq!(range(Some("bytes=90-"), 100), Ok(Some((90, 99))));
    assert_eq!(range(Some("bytes=-10"), 100), Ok(Some((90, 99))), "the last ten");
    assert_eq!(range(Some("bytes=-1000"), 100), Ok(Some((0, 99))), "more than there is");
    assert_eq!(range(Some("bytes=50-5000"), 100), Ok(Some((50, 99))), "an end past the end");
    assert_eq!(range(Some("bytes=100-"), 100), Err(()), "starting at the end");
    assert_eq!(range(Some("bytes=9-3"), 100), Err(()));
    assert_eq!(range(Some("bytes=-0"), 100), Err(()));
    assert_eq!(range(Some("bytes=x-3"), 100), Err(()));
    assert_eq!(range(Some("bytes=0-0"), 0), Err(()), "nothing to range over");
    assert_eq!(range(Some("bytes=0-1,5-6"), 100), Ok(None), "several ranges are sent whole");
    assert_eq!(range(Some("items=0-1"), 100), Ok(None), "another unit is sent whole");
}

#[test]
fn queries_say_what_is_asked() {
    let p = StreamQuery { tracks: "3, 1".into(), loops: "2".into(), deemphasis: "0".into(), format: "wav".into(), start: "44100".into() }
        .program()
        .unwrap();
    assert_eq!((p.tracks, p.loops, p.deemphasis, p.format, p.start), (Some(vec![3, 1]), 2, false, routes::Format::Wav, 44100));
    let d = StreamQuery::default().program().unwrap();
    assert_eq!(
        (d.tracks, d.loops, d.deemphasis, d.format, d.start),
        (None, 1, true, routes::Format::Wav, 0),
        "the app's own player asks with no format"
    );
    let f = StreamQuery { format: "flac".into(), ..Default::default() }.program().unwrap();
    assert_eq!(f.format, routes::Format::Flac);
    for bad in [
        StreamQuery { tracks: "a".into(), ..Default::default() },
        StreamQuery { format: "mp3".into(), ..Default::default() },
        StreamQuery { start: "-1".into(), ..Default::default() },
        StreamQuery { start: "x".into(), ..Default::default() },
    ] {
        assert_eq!(bad.program().unwrap_err().status, 400, "{bad:?}");
    }
}

/// A WAV answers byte ranges: the header, the middle, the last bytes, whole, and one that can't be.
#[tokio::test]
async fn wav_answers_byte_ranges() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let pcm = tone(0, SECTORS);
    let size = 44 + TOTAL * SAMPLE_BYTES;

    let r = get(&s, &st, &q("wav", ""), None).await;
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!((h(&r, "content-type"), h(&r, "accept-ranges"), h(&r, "content-length")), ("audio/wav", "bytes", size.to_string().as_str()));
    assert_eq!(h(&r, "x-wms-samples"), TOTAL.to_string());
    let whole = body(r).await;
    assert_eq!(whole.len() as i64, size);
    assert_eq!(&whole[..4], b"RIFF");
    assert_eq!(&whole[44..], &pcm[..], "the disc, gapless and unchanged");

    let r = get(&s, &st, &q("wav", ""), Some("bytes=0-43")).await;
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(h(&r, "content-range"), format!("bytes 0-43/{size}"));
    assert_eq!(body(r).await, whole[..44]);

    // The app's own player (extends.players' stream) asks with no format, and seeks the same way (CD-051).
    let r = get(&s, &st, &q("", ""), Some("bytes=44-51")).await;
    assert_eq!((r.status().as_u16(), h(&r, "content-type")), (206, "audio/wav"));
    assert_eq!(body(r).await, whole[44..52]);

    // Into the middle, across the host's 256 KiB blocks.
    let (a, b) = (300_000usize, 700_001usize);
    let r = get(&s, &st, &q("wav", ""), Some(&format!("bytes={a}-{b}"))).await;
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(h(&r, "content-length"), (b - a + 1).to_string());
    assert_eq!(body(r).await, whole[a..=b]);

    let r = get(&s, &st, &q("wav", ""), Some("bytes=-4")).await;
    assert_eq!(h(&r, "content-range"), format!("bytes {}-{}/{size}", size - 4, size - 1));
    assert_eq!(body(r).await, whole[whole.len() - 4..]);

    let r = get(&s, &st, &q("wav", ""), Some(&format!("bytes={size}-"))).await;
    assert_eq!(r.status().as_u16(), 416);
    assert_eq!(h(&r, "content-range"), format!("bytes */{size}"));
}

/// A WAV from a sample is a whole file of the rest, its ranges counted from its own start.
#[tokio::test]
async fn wav_from_a_sample() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let from = 100_000i64;
    let pcm = tone(0, SECTORS);
    let size = 44 + (TOTAL - from) * SAMPLE_BYTES;
    let r = get(&s, &st, &q("wav", &from.to_string()), Some("bytes=44-51")).await;
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(h(&r, "content-range"), format!("bytes 44-51/{size}"));
    assert_eq!(h(&r, "x-wms-samples"), (TOTAL - from).to_string());
    assert_eq!(body(r).await, pcm[(from * 4) as usize..(from * 4) as usize + 8], "the first samples are those at the start sample");
    let r = get(&s, &st, &q("wav", &(TOTAL + 5000).to_string()), None).await;
    assert_eq!(h(&r, "x-wms-samples"), "0", "a start past the end is the end");
    assert_eq!(body(r).await.len(), 44);
}

/// Plain samples are the disc's, in byte ranges.
#[tokio::test]
async fn pcm_answers_byte_ranges() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let pcm = tone(0, SECTORS);
    let r = get(&s, &st, &q("pcm", "1000"), Some("bytes=10-29")).await;
    assert_eq!((r.status().as_u16(), h(&r, "content-type")), (206, "application/octet-stream"));
    assert_eq!(h(&r, "content-range"), format!("bytes 10-29/{}", (TOTAL - 1000) * 4));
    assert_eq!(body(r).await, pcm[4010..4030]);
}

/// FLAC from a sample is a stream with no byte ranges, as long as what is left.
#[tokio::test]
async fn flac_from_a_sample() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let total_samples = |b: &[u8]| -> u64 {
        // STREAMINFO: 36 bits of total samples end its 20 + 3 + 5 bits after the rate.
        assert_eq!(&b[..4], b"fLaC");
        (u64::from(b[21] & 0x0f) << 32) | u64::from(u32::from_be_bytes([b[22], b[23], b[24], b[25]]))
    };
    let r = get(&s, &st, &q("flac", ""), Some("bytes=10-20")).await;
    assert_eq!(r.status().as_u16(), 200, "a FLAC stream ignores ranges");
    assert_eq!((h(&r, "content-type"), h(&r, "accept-ranges"), h(&r, "cache-control")), ("audio/flac", "none", "no-store"));
    assert_eq!(h(&r, "x-wms-samples"), TOTAL.to_string());
    let whole = body(r).await;
    assert_eq!(total_samples(&whole), TOTAL as u64);

    let from = 441_000i64;
    let r = get(&s, &st, &q("flac", &from.to_string()), None).await;
    assert_eq!(h(&r, "x-wms-samples"), (TOTAL - from).to_string());
    let part = body(r).await;
    assert_eq!(total_samples(&part), (TOTAL - from) as u64);
    assert!(part.len() < whole.len());
    // The same bytes the engine writes for that start.
    let (item, _) = (s.items.lock().unwrap()[DISC].clone(), ());
    let d = st.discs.open(&item, s.mem.clone().unwrap(), None, None).unwrap();
    let engine = witty_disc_image::Stream::new(d, None, 1, true).unwrap();
    let mut direct = vec![];
    engine.write_flac(&mut direct, from).unwrap();
    assert_eq!(part, direct);
}

/// Streams are limited: the lossless encoder runs once for each listener, so too many are refused.
#[tokio::test]
async fn too_many_flac_streams_are_refused() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let held: Vec<_> = (0..routes::STREAM_SLOTS).map(|_| st.slots.clone().try_acquire_owned().unwrap()).collect();
    let p = do_stream(&s, &st, DISC, &q("flac", ""), &asked(None)).await.unwrap_err();
    assert_eq!(p.status, 503);
    // A WAV needs no encoder and is not held back.
    assert_eq!(get(&s, &st, &q("wav", ""), Some("bytes=0-3")).await.status().as_u16(), 206);
    drop(held);
    assert_eq!(get(&s, &st, &q("flac", ""), None).await.status().as_u16(), 200);
}

/// A program of tracks, and one that can't be made.
#[tokio::test]
async fn a_program_of_tracks() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(1, false);
    let r = get(&s, &st, &StreamQuery { tracks: "3".into(), format: "pcm".into(), ..Default::default() }, None).await;
    // Track 3 starts at 00:15:00 = sector 1125 and runs to the end.
    assert_eq!(h(&r, "x-wms-samples"), ((SECTORS - 1125) * 588).to_string());
    let bad = do_stream(&s, &st, DISC, &StreamQuery { tracks: "9".into(), ..Default::default() }, &asked(None)).await.unwrap_err();
    assert_eq!(bad.status, 400);
}
