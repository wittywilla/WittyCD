// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Play sessions (RT1-042): a disc that plays counts as the person's music at the server, for now
//! playing and their screen time, one session for all the requests of one play.

use super::util::{DISC, Fake};
use crate::{
    plays::{PLAY_IDLE, Plays, guard},
    routes::{State, StreamQuery, do_stream},
};
use axum::{
    body::{Body, to_bytes},
    http::HeaderMap,
    response::Response,
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// A start that the log records, and an end that does too.
fn start(log: &Arc<Mutex<Vec<String>>>, id: &str) -> impl Future<Output = Result<(String, crate::plays::End), witty::Problem>> {
    let (log, id) = (log.clone(), id.to_string());
    async move {
        log.lock().unwrap().push(format!("start {id}"));
        let end_log = log.clone();
        let ended = id.clone();
        let end: crate::plays::End = Box::new(move || end_log.lock().unwrap().push(format!("end {ended}")));
        Ok((id, end))
    }
}

#[tokio::test]
async fn one_session_covers_a_play_and_ends_when_nothing_is_read() {
    let plays = Arc::new(Plays::default());
    let log = Arc::new(Mutex::new(vec![]));
    let a = plays.join("5", "2", || start(&log, "s1")).await.unwrap();
    let b = plays.join("5", "2", || start(&log, "s2")).await.unwrap();
    let robin = plays.join("5", "3", || start(&log, "s3")).await.unwrap();
    assert_eq!(*log.lock().unwrap(), ["start s1", "start s3"], "one session for each person's play");
    drop((a, b, robin));
    assert_eq!(plays.sweep(Instant::now()), 2, "not idle long enough yet");
    assert_eq!(plays.sweep(Instant::now() + PLAY_IDLE), 0);
    let mut l = log.lock().unwrap().clone();
    l.sort();
    assert_eq!(l, ["end s1", "end s3", "start s1", "start s3"]);
}

#[tokio::test]
async fn a_stream_being_sent_keeps_its_play_going() {
    let plays = Arc::new(Plays::default());
    let log = Arc::new(Mutex::new(vec![]));
    let a = plays.join("5", "2", || start(&log, "s1")).await.unwrap();
    assert_eq!(plays.sweep(Instant::now() + PLAY_IDLE * 10), 1, "a long stream is still playing");
    drop(a);
    // The host reading for a compressed stream keeps the person's play going too.
    let host = plays.host_read("5");
    assert_eq!(plays.sweep(Instant::now() + PLAY_IDLE * 10), 1);
    assert!(!plays.host_read("other").stopped());
    drop(host);
    assert_eq!(plays.sweep(Instant::now() + PLAY_IDLE), 0);
    assert_eq!(log.lock().unwrap().last().map(String::as_str), Some("end s1"));
}

#[tokio::test]
async fn a_play_the_server_ends_stops_its_streams_and_is_asked_again() {
    let plays = Arc::new(Plays::default());
    let log = Arc::new(Mutex::new(vec![]));
    let a = plays.join("5", "3", || start(&log, "s1")).await.unwrap();
    let r = guard(Response::new(Body::from(vec![7u8; 4096])), a);
    plays.stopped("s1");
    assert!(plays.sessions().is_empty());
    let body = to_bytes(r.into_body(), 1 << 20).await.unwrap();
    assert!(body.is_empty(), "the stream stops when the server ends its play");
    // The next request asks the server again; the ended one isn't ended a second time.
    let refused = plays.join("5", "3", || async { Err(witty::Problem::new(403, "WM4012", "Screen time is used up", "")) }).await;
    assert_eq!(refused.err().map(|p| p.code), Some("WM4012".to_string()));
    let b = plays.join("5", "3", || start(&log, "s2")).await.unwrap();
    drop(b);
    plays.sweep(Instant::now() + PLAY_IDLE);
    assert_eq!(*log.lock().unwrap(), ["start s1", "start s2", "end s2"]);
}

#[tokio::test]
async fn the_stream_route_starts_the_persons_play_and_the_server_may_refuse() {
    let st = Arc::new(State::default());
    let s = Fake::with_disc(3, false);
    let q = StreamQuery::default();
    let r = do_stream(&s, &st, DISC, &q, &HeaderMap::new()).await.unwrap();
    let again = do_stream(&s, &st, DISC, &q, &HeaderMap::new()).await.unwrap();
    assert_eq!(*s.plays.lock().unwrap(), [format!("start p1 {DISC} 3")]);
    assert!(!to_bytes(r.into_body(), 64 << 20).await.unwrap().is_empty());
    drop(again);
    st.plays.sweep(Instant::now() + PLAY_IDLE + Duration::from_secs(1));
    assert_eq!(s.plays.lock().unwrap().last().map(String::as_str), Some("end p1"));

    let out = Fake { no_play: true, ..Fake::with_disc(3, false) };
    let p = do_stream(&out, &Arc::new(State::default()), DISC, &q, &HeaderMap::new()).await.unwrap_err();
    assert_eq!((p.status, p.code.as_str()), (403, "WM4012"), "the server's refusal is the answer");
}
