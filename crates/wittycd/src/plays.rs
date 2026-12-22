// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Play sessions: a disc that plays is the person's music to the server, for now playing and for
//! their screen time (the Host API's `startSession`, capability `sessions`).
//!
//! A player reads a disc in many requests (byte ranges, a FLAC from a sample, the host's own reads
//! for a compressed stream), so one session covers a person's play of one disc. It starts with
//! their first request and ends when nothing of the disc has been read for them for
//! [`PLAY_IDLE`]. When the server ends a session itself (screen time ran out, the kind was turned
//! off, the person signed out) the streams it covers stop, and the next request asks again, which
//! the server refuses with its reason.

use axum::{body::Body, response::Response};
use bytes::Bytes;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio_stream::Stream;
use witty::Problem;

/// How long a play lasts with nothing read.
pub const PLAY_IDLE: Duration = Duration::from_secs(120);

/// Ends a session at the server.
pub type End = Box<dyn FnOnce() + Send>;

struct Play {
    session: String,
    /// Streams of it being sent now.
    active: usize,
    /// When the last one ended.
    last: Instant,
    end: Option<End>,
    stopped: Arc<AtomicBool>,
}

/// The plays going on, by disc and person.
#[derive(Default)]
pub struct Plays(Mutex<HashMap<(String, String), Play>>);

/// One request's part in the plays it keeps going. Dropping it lets them go idle.
pub struct Playing {
    plays: Arc<Plays>,
    keys: Vec<(String, String)>,
    stopped: Vec<Arc<AtomicBool>>,
}

impl Playing {
    /// Whether the server ended a session this request is part of.
    pub fn stopped(&self) -> bool {
        self.stopped.iter().any(|s| s.load(Ordering::Relaxed))
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let mut m = self.plays.lock();
        for k in &self.keys {
            if let Some(p) = m.get_mut(k) {
                p.active = p.active.saturating_sub(1);
                p.last = Instant::now();
            }
        }
    }
}

impl Plays {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Play>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Joins the person's play of the disc going on, if there is one the server hasn't ended.
    fn touch(self: &Arc<Self>, key: &(String, String)) -> Option<Playing> {
        let mut m = self.lock();
        let p = m.get_mut(key).filter(|p| !p.stopped.load(Ordering::Relaxed))?;
        p.active += 1;
        Some(Playing { plays: self.clone(), keys: vec![key.clone()], stopped: vec![p.stopped.clone()] })
    }

    /// A request of the person's for the disc: part of their play of it, or the start of one,
    /// which `start` asks the server for (and the server may refuse).
    pub async fn join<F, Fut>(self: &Arc<Self>, item: &str, person: &str, start: F) -> Result<Playing, Problem>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(String, End), Problem>>,
    {
        let key = (item.to_string(), person.to_string());
        if let Some(p) = self.touch(&key) {
            return Ok(p);
        }
        let (session, end) = start().await?;
        let mut m = self.lock();
        let stale = m.get(&key).is_some_and(|p| p.stopped.load(Ordering::Relaxed));
        if stale {
            m.remove(&key);
        }
        if let Some(p) = m.get_mut(&key) {
            // Another request started one meanwhile: keep that one.
            p.active += 1;
            let stopped = p.stopped.clone();
            drop(m);
            end();
            return Ok(Playing { plays: self.clone(), keys: vec![key], stopped: vec![stopped] });
        }
        let stopped = Arc::new(AtomicBool::new(false));
        m.insert(key.clone(), Play { session, active: 1, last: Instant::now(), end: Some(end), stopped: stopped.clone() });
        Ok(Playing { plays: self.clone(), keys: vec![key], stopped: vec![stopped] })
    }

    /// The host reading the disc for its own stream (a compressed one): every play of the disc
    /// stays going while it reads.
    pub fn host_read(self: &Arc<Self>, item: &str) -> Playing {
        let mut m = self.lock();
        let mut out = Playing { plays: self.clone(), keys: vec![], stopped: vec![] };
        for (k, p) in m.iter_mut().filter(|(k, _)| k.0 == item) {
            p.active += 1;
            out.keys.push(k.clone());
            out.stopped.push(p.stopped.clone());
        }
        out
    }

    /// Ends the plays nothing has read for [`PLAY_IDLE`] by `now`. Answers how many go on.
    pub fn sweep(&self, now: Instant) -> usize {
        let mut ended = vec![];
        let mut m = self.lock();
        m.retain(|_, p| {
            let idle = p.active == 0 && now.saturating_duration_since(p.last) >= PLAY_IDLE;
            if idle && let Some(e) = p.end.take() {
                ended.push(e);
            }
            !idle
        });
        let left = m.len();
        drop(m);
        ended.into_iter().for_each(|e| e());
        left
    }

    /// The server ended a session itself (`session.stopped`): its streams stop, and it isn't
    /// ended again.
    pub fn stopped(&self, session: &str) {
        let mut m = self.lock();
        m.retain(|_, p| {
            if p.session == session {
                p.stopped.store(true, Ordering::Relaxed);
                p.end = None;
                return p.active > 0;
            }
            true
        });
    }

    /// The sessions going on.
    #[cfg(test)]
    pub fn sessions(&self) -> Vec<String> {
        self.lock().values().filter(|p| !p.stopped.load(Ordering::Relaxed)).map(|p| p.session.clone()).collect()
    }
}

/// A response whose body stops when the server ends the play it is part of, and keeps the play
/// going while it is sent.
pub fn guard(r: Response, playing: Playing) -> Response {
    let (parts, body) = r.into_parts();
    let s = Guarded { inner: Box::pin(body.into_data_stream()), playing };
    Response::from_parts(parts, Body::from_stream(s))
}

type Data = Pin<Box<dyn Stream<Item = Result<Bytes, axum::Error>> + Send>>;

struct Guarded {
    inner: Data,
    playing: Playing,
}

impl Stream for Guarded {
    type Item = Result<Bytes, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.playing.stopped() {
            return Poll::Ready(None);
        }
        self.inner.as_mut().poll_next(cx)
    }
}
