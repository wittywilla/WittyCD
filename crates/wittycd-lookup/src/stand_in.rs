// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! A stand-in for the services, on this computer, for tests.
#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

/// A MusicBrainz release ID.
pub const REL: &str = "11111111-2222-3333-4444-555555555555";

/// What a stand-in service was asked.
#[derive(Debug, Clone)]
pub struct Req {
    /// The path and query.
    pub target: String,
    /// The `User-Agent` header.
    pub user_agent: String,
}

/// A service on this computer that answers `(status, content type, body)` to what it is asked, and
/// remembers what that was. It stops with the test process.
pub struct Stub {
    /// Its address, `http://127.0.0.1:port`.
    pub base: String,
    /// What it was asked.
    pub asked: Arc<Mutex<Vec<Req>>>,
}

impl Stub {
    /// Starts a stand-in. `answer` gets the path and query.
    pub fn start(answer: impl Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (log, answer) = (asked.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(conn.try_clone().unwrap());
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let mut user_agent = String::new();
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                            break;
                        }
                        if let Some((k, v)) = h.split_once(':')
                            && k.eq_ignore_ascii_case("user-agent")
                        {
                            user_agent = v.trim().to_string();
                        }
                    }
                    log.lock().unwrap().push(Req { target: target.clone(), user_agent });
                    let (status, kind, body) = answer(&target);
                    // A redirect's body is where it goes.
                    let to = if (300..400).contains(&status) {
                        format!("Location: {}\r\n", String::from_utf8_lossy(&body))
                    } else {
                        String::new()
                    };
                    let head = format!(
                        "HTTP/1.1 {status} X\r\n{to}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(&body);
                    let _ = conn.flush();
                    let mut sink = [0u8; 64];
                    let _ = conn.shutdown(std::net::Shutdown::Write);
                    let _ = r.read(&mut sink);
                });
            }
        });
        Stub { base, asked }
    }

    /// How many requests it has had.
    pub fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

/// A MusicBrainz answer with one release for the disc id, and one that isn't a release id.
pub fn releases(disc_id: &str) -> Vec<u8> {
    serde_json::json!({"releases": [
        {"id": REL, "title": "Album", "date": "1999-03-02", "artist-credit": [{"name": "Band"}],
         "cover-art-archive": {"front": true},
         "media": [{"position": 1, "track-count": 2, "discs": [{"id": disc_id}],
            "tracks": [{"position": 1, "title": "One"}, {"position": 2, "title": "Two", "artist-credit": [{"name": "Guest"}]}]},
                   {"position": 2, "track-count": 2, "discs": [], "tracks": []}]},
        {"id": "not an id", "title": "Ignored"}
    ]})
    .to_string()
    .into_bytes()
}
