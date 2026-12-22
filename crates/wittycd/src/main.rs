// SPDX-License-Identifier: AGPL-3.0-or-later
//
// WittyCD - Audio CD images played as discs: gapless, with their tracks, indexes and CD-TEXT, in a CD player.
// Copyright (C) 2026 WittyWilla and contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as published
// by the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
// GNU Affero General Public License for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program. If not, see <https://www.gnu.org/licenses/>.

//! WittyCD, a module for WittyMediaServer (module API 7), and its command-line tool in one program.
//!
//! Run by a host, it is the module: the disc and its stream for the CD player view, its CD+G
//! pictures, finding which album a disc is (MusicBrainz, through the host's egress proxy), the
//! library scan's identify and describe, and the administrator's checks: of the open discs, and of an
//! image picked in diagnostics. Run as `wittycd info` or
//! `wittycd check`, it is the old command-line tool, reading an image on this computer.

mod cli;
mod discs;
mod host;
mod itemfs;
mod plays;
mod routes;
mod scan;
#[cfg(test)]
mod tests;

use host::{CxServer, Server};
use routes::State;
use std::{process::ExitCode, sync::Arc, time::Duration};
use witty::{Cx, Module, Problem, module::Describe};
use witty_disc_check::{
    DiscKind, Line, LineError,
    module::{self as check_module, Diagnose},
};

/// Asks the services which album a disc is, as WittyCD. Its requests go through the host's egress
/// proxy, which the host gives as `HTTPS_PROXY`, and only to the hosts `witty.json` lists.
fn lookup_client() -> wittycd_lookup::Client {
    let name = concat!("WittyCD/", env!("CARGO_PKG_VERSION"), " ( https://github.com/wittywilla/WittyCD )");
    wittycd_lookup::Client::new(name, wittycd_lookup::Proxy::Environment, wittycd_lookup::HOSTS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli::main(&args, &mut std::io::stdout(), &mut std::io::stderr()) {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // Two threads for the routes; the engine's reads run on blocking threads, which wait on the
    // host through this runtime.
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).max_blocking_threads(16).enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("wittycd: {e}");
            return ExitCode::FAILURE;
        }
    };
    rt.block_on(module(Arc::new(State::default())).run())
}

/// The module: what it answers.
fn module(st: Arc<State>) -> Module {
    let (sweep, busy, desc, source, check, ident, stopped) =
        (st.clone(), st.clone(), st.clone(), st.clone(), st.clone(), st.clone(), st.clone());
    Module::new()
        .routes(routes::router(st))
        .start(move |_| {
            let st = sweep.clone();
            async move {
                // Lets go of discs nobody played lately, so an image isn't held open for long.
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        st.discs.sweep();
                        st.plays.sweep(std::time::Instant::now());
                    }
                });
                Ok(())
            }
        })
        // The server ended a play (screen time, the kind turned off, signed out): its streams stop.
        .event(witty::events::SESSION_STOPPED, move |_, e| {
            let st = stopped.clone();
            async move {
                if let Some(session) = e.data.get("session").and_then(|v| v.as_str()) {
                    st.plays.stopped(session);
                }
                Ok(())
            }
        })
        .busy(move || busy.slots.available_permits() < routes::STREAM_SLOTS)
        .identify(|cx, i| async move { identify(&cx, i).await })
        .describe(move |cx, d| {
            let st = desc.clone();
            async move { describe(&cx, &st, &d).await }
        })
        .source(routes::SOURCE, move |cx, req| {
            let st = source.clone();
            async move { routes::do_source(&CxServer(&cx), &st, &req).await }
        })
        .command(routes::IDENTIFY, move |cx, q| {
            let st = ident.clone();
            async move { routes::do_identify_command(&CxServer(&cx), &st, &q).await }
        })
        // An image an administrator picked by its path. The runtime stops it on task.cancelled.
        .diagnose(|cx, req| async move {
            let d = Diagnose { want: DiscKind::AudioCd, damage: true, engine: None, no_turn };
            check_module::diagnose(&cx, &CHECKS, &req, d).await
        })
        .check(routes::CHECK, move |_| {
            let st = check.clone();
            async move { Ok(routes::run_discs_check(&st).await) }
        })
}

/// The line picked images wait in: one is read at a time.
static CHECKS: Line = Line::new();

/// Why a picked image can't be checked now.
fn no_turn(e: LineError) -> Problem {
    match e {
        LineError::Full => Problem::new(429, "WITTYCD429", "Too many checks are waiting", "Other discs are being checked first.")
            .fix("Try again when one of them has finished."),
        LineError::Closed => Problem::new(503, "WITTYCD503", "Busy", "The module is stopping."),
    }
}

/// scanIdentify: a file is judged by what it holds, read through `readScanFile` (LIB-022).
async fn identify(cx: &Cx, i: witty::module::Identify) -> Result<witty::module::Identified, Problem> {
    if !scan::wanted(&i) {
        return Ok(witty::module::Identified::default());
    }
    let read = Arc::new(host::HostScanReader {
        host: cx.host().clone(),
        library: i.library.clone(),
        sent: (i.path.clone(), i.size),
        rt: tokio::runtime::Handle::current(),
    });
    tokio::task::spawn_blocking(move || scan::identify(&i, read))
        .await
        .map_err(|_| Problem::new(500, "WM3004", "Something went wrong", "the scan's reader stopped"))
}

/// scanDescribe: what the disc says about itself, read as the module.
async fn describe(cx: &Cx, st: &Arc<State>, d: &Describe) -> Result<witty::module::Described, Problem> {
    let it = cx.host_as_module().get_item(&d.item, &Default::default()).await?;
    let s = CxServer(cx);
    let (reader, foreign, item, st2, data) = (s.reader(&it.id), s.foreign(&it.id), it.clone(), st.clone(), st.data.clone());
    let disc = tokio::task::spawn_blocking(move || st2.discs.open(&item, reader, foreign, data))
        .await
        .map_err(|_| Problem::new(500, "WM3004", "Something went wrong", "the disc's reader stopped"))?
        .map_err(|e| routes::open_error(&e))?;
    Ok(routes::do_describe(&s, st, &it, &disc).await)
}
