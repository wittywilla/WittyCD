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
//! library scan's identify and describe, and the administrator's check. Run as `wittycd info` or
//! `wittycd check`, it is the old command-line tool, reading an image on this computer.

mod cli;
mod discs;
mod host;
mod itemfs;
mod lookup;
mod routes;
mod scan;
#[cfg(test)]
mod tests;

use host::{CxServer, Server};
use routes::State;
use std::{process::ExitCode, sync::Arc, time::Duration};
use witty::{Cx, Module, Problem, module::Describe};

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
    let (sweep, busy, desc, source, check, ident) = (st.clone(), st.clone(), st.clone(), st.clone(), st.clone(), st.clone());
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
                    }
                });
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
        .check(routes::CHECK, move |_| {
            let st = check.clone();
            async move { Ok(routes::run_discs_check(&st).await) }
        })
}

/// scanIdentify. A bare image is read through `readScanFile` to see whether it is an audio CD
/// (LIB-022); everything else is judged by its name.
async fn identify(cx: &Cx, i: witty::module::Identify) -> Result<witty::module::Identified, Problem> {
    if !scan::needs_reading(&i) {
        return Ok(scan::identify(&i, None));
    }
    let read: Arc<dyn scan::ScanRead> = Arc::new(host::HostScanReader {
        host: cx.host().clone(),
        library: i.library.clone(),
        path: i.path.clone(),
        rt: tokio::runtime::Handle::current(),
    });
    tokio::task::spawn_blocking(move || scan::identify(&i, Some(read)))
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
    Ok(scan::describe(&disc))
}
