// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! `witty.json`, `api.json`, `screens.json` and `settings.json` against the program: that the files a
//! host reads describe what this program does.

use crate::{
    routes::{self, State},
    scan::{EXTENSIONS, LIBRARY_KINDS},
};
use axum::{body::Body, http::Request};
use serde_json::Value;
use std::{collections::BTreeSet, sync::Arc};
use tower::ServiceExt;
use wittycd_lookup::HOSTS;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(file: &str) -> Value {
    let b = std::fs::read(root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    serde_json::from_slice(&b).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

/// Every (method, path, operation id) `api.json` documents.
fn operations() -> Vec<(String, String, String)> {
    let api = json("api.json");
    let mut out = vec![];
    for (path, item) in api["paths"].as_object().unwrap() {
        for (method, op) in item.as_object().unwrap() {
            out.push((method.to_uppercase(), path.clone(), op["operationId"].as_str().unwrap().to_string()));
        }
    }
    out
}

/// `witty.json` is what the program is: its processes, permissions, routes and settings.
#[test]
fn integration_file() {
    let m = json("witty.json");
    assert_eq!(m["id"], routes::MODULE);
    assert_eq!(m["version"], env!("CARGO_PKG_VERSION"), "the manifest and the program have one version");
    assert_eq!(json("package.json")["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(m["api"], "7", "built for module API 7");
    assert_eq!(m["build"]["main"]["kind"], "rust");
    assert_eq!(m["build"]["main"]["main"], env!("CARGO_PKG_NAME"), "the program the build makes");
    // The web part claims the cd player, as a view with a page for apps that have no views.
    let players = m["extends"]["players"].as_array().unwrap();
    assert_eq!(
        (players.len(), &players[0]["mediaKinds"], &players[0]["view"]),
        (1, &serde_json::json!([routes::KIND]), &Value::from("player"))
    );
    let kinds = m["declares"]["mediaKinds"].as_array().unwrap();
    assert_eq!((kinds.len(), &kinds[0]["id"]), (1, &Value::from(routes::KIND)));
    let view = &m["views"]["player"];
    assert_eq!(view["root"], "web/built/player");
    assert_eq!(view["fallback"], "wittycd-player");
    // Its files are where it says.
    for f in ["routes", "settings", "description"] {
        let path = m[f].as_str().unwrap_or_else(|| panic!("{f}"));
        assert!(root().join(path).is_file(), "{path}");
    }
    assert!(root().join(m["ui"]["documents"][0].as_str().unwrap()).is_file());
}

/// The scan's extensions and the network hosts are the ones the program has.
#[test]
fn manifest_names_what_the_program_uses() {
    let m = json("witty.json");
    assert_eq!(strings(&m["extends"]["scan"]["extensions"]), EXTENSIONS, "the scan sends the files the program takes");
    assert_eq!(strings(&m["extends"]["scan"]["libraryKinds"]), LIBRARY_KINDS, "the program looks in the libraries the scan sends");
    assert!(m["extends"]["scan"]["identify"].as_bool().unwrap() && m["extends"]["scan"]["describe"].as_bool().unwrap());
    let net = m["permissions"].as_array().unwrap().iter().find(|p| p["capability"] == "network").expect("the network permission");
    assert_eq!(strings(&net["hosts"]), HOSTS, "the lookups reach exactly the hosts the permission lists");
    // Without a word of what it is for, a permission isn't honest.
    for p in m["permissions"].as_array().unwrap() {
        assert!(p["why"].as_str().unwrap().len() > 20, "{p}");
    }
    let caps: BTreeSet<String> =
        m["permissions"].as_array().unwrap().iter().map(|p| p["capability"].as_str().unwrap().to_string()).collect();
    for needed in ["library.read", "library.write", "media.read", "network", "history.read", "history.write", "diagnose"] {
        assert!(caps.contains(needed), "{needed}");
    }
    // The administrator's check is the one the program registers, on the process that runs it.
    let c = &m["extends"]["checks"][0];
    assert_eq!((&c["id"], &c["process"]), (&Value::from(routes::CHECK), &Value::from("main")));
    assert!(m["processes"].get("main").is_some());
    // An image picked in diagnostics is one of the files the scan takes, and stopping it is heard of.
    let d = &m["extends"]["diagnose"];
    assert_eq!(d["process"], "main");
    assert_eq!((d["kinds"].as_array().unwrap().len(), &d["kinds"][0]["name"]), (1, &Value::from("cd")));
    assert_eq!(strings(&d["kinds"][0]["extensions"]), EXTENSIONS);
    assert!(strings(&m["events"]["subscribe"]).iter().any(|e| e == "task.cancelled"));
    // The cache of open discs is bounded as the manifest's memory limit assumes.
    assert_eq!(m["processes"]["main"]["idleStop"], "5m");
    assert_eq!((crate::discs::MAX_OPEN, crate::discs::IDLE.as_secs()), (4, 300));
}

/// The routes the program answers are the routes `api.json` documents, the same method and path.
#[tokio::test]
async fn api_json_is_the_routes_of_the_program() {
    let router = routes::router(Arc::new(State::default()));
    let ops = operations();
    assert_eq!(ops.len(), 11);
    for (method, path, id) in &ops {
        let uri = path.replace("{id}", "5");
        let r = router.clone().oneshot(Request::builder().method(method.as_str()).uri(&uri).body(Body::empty()).unwrap()).await.unwrap();
        let s = r.status().as_u16();
        assert!(s != 404 && s != 405, "{method} {path} ({id}) isn't a route of the program: {s}");
    }
    // The check itself: a path nobody serves is 404 and a method nobody serves is 405.
    let nope = router.clone().oneshot(Request::builder().uri("/nothing").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(nope.status().as_u16(), 404);
    let wrong = router.clone().oneshot(Request::builder().method("DELETE").uri("/cds/5").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(wrong.status().as_u16(), 405);
    // Unique ids, and an administrator's routes are marked so.
    let ids: BTreeSet<_> = ops.iter().map(|o| &o.2).collect();
    assert_eq!(ids.len(), ops.len());
    let api = json("api.json");
    for id in ["cdMatches", "identifyCd", "checkCd"] {
        let op = api["paths"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|p| p.as_object().unwrap().values())
            .find(|o| o["operationId"] == id)
            .unwrap();
        assert_eq!(op["x-witty-auth"], "admin", "{id}");
    }
}

/// `screens.json` is the document of this program, whose parts the
/// program answers.
#[test]
fn sdui_file_is_current() {
    let ui = json("screens.json");
    let m = json("witty.json");
    assert_eq!(ui["sdui"], 9);
    // Its source is the one the program registers, with the one parameter its rows are made for.
    let sources = ui["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1, "UI declares sources the program doesn't answer");
    let src = &sources[0];
    assert_eq!(src["type"], format!("{}.{}", routes::MODULE, routes::SOURCE));
    assert_eq!(src["params"][0]["name"], "item");
    assert_eq!(src["paged"], true);
    // The rows run the module's own command, which answers with a refresh; "Check this disc" is a route.
    let cmds = ui["commands"].as_array().unwrap();
    assert_eq!(cmds.len(), 2);
    assert_eq!(cmds[1]["call"], "checkCd", "the item action's call has a command");
    assert_eq!(cmds[0]["op"], routes::IDENTIFY_OP);
    assert_eq!(cmds[0]["params"][0]["name"], "release", "the rows' parameter");
    assert!(cmds[0].get("call").is_none() && cmds[0].get("body").is_none(), "a module command, not a route: {}", cmds[0]);
    assert!(
        ui.get("settings").is_none_or(|s| s.as_array().is_some_and(Vec::is_empty)),
        "UI declares settings the program doesn't hear about"
    );
    // Its pages are those the manifest runs and falls back to.
    let pages: BTreeSet<String> = ui["pages"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect();
    for a in m["extends"]["actions"].as_array().unwrap() {
        if let Some(page) = a["run"]["page"].as_str() {
            assert!(pages.contains(page), "the action {} runs a page screens.json doesn't have: {page}", a["id"]);
        }
        if let Some(call) = a["run"]["call"].as_str() {
            assert!(operations().iter().any(|o| o.2 == call), "the action {} calls {call}", a["id"]);
        }
    }
    assert!(pages.contains(m["views"]["player"]["fallback"].as_str().unwrap()));
    // The list of matches is the source, asked about the page's item.
    let list = ui["pages"][0]["sections"].as_array().unwrap().iter().find(|s| s["component"] == "List").unwrap();
    assert_eq!(list["source"]["type"], src["type"]);
    assert_eq!(list["source"]["item"], "$item");
    // The player page shows the view the manifest declares.
    let native = ui["pages"][1]["sections"][0]["props"]["view"].as_str().unwrap();
    assert_eq!(native, format!("{}.player", routes::MODULE));
    assert!(m["views"].get(native.split_once('.').unwrap().1).is_some());
}

/// `screens.json` belongs to this module: its sources, commands and pages are under the manifest's
/// id, and the manifest is for module API 7 and lists it as its one document.
#[test]
fn sdui_matches_the_manifest() {
    let m = json("witty.json");
    let ui = json("screens.json");
    // The theme is kept under the module's id, so screens.json's module must be the manifest's.
    assert_eq!(m["id"], ui["module"], "screens.json's module must be the manifest's id");
    assert!(ui["theme"].get("scope").is_none(), "the theme has no scope of its own any more");
    for part in ["sources", "commands"] {
        for x in ui[part].as_array().unwrap() {
            assert_eq!(x["module"], m["id"], "{x}");
        }
    }
    for p in ui["pages"].as_array().unwrap() {
        assert_eq!(p["scope"], m["id"]);
    }
    assert_eq!(m["api"], "7", "the manifest should be built for module API 7");
    assert_eq!(strings(&m["ui"]["documents"].clone()), ["screens.json"]);
}

/// The settings the program reads are the ones `settings.json` declares for each person.
#[test]
fn settings_are_declared_for_each_person() {
    let s = json("settings.json");
    let props = s["properties"].as_object().unwrap();
    for k in ["quality", "insertEffect", "insertSound"] {
        assert_eq!(props[k]["x-witty-scope"], "person", "{k}");
    }
    assert_eq!(props["findAlbums"]["default"], true);
    assert!(props["findAlbums"]["x-witty-scope"].is_null(), "an administrator's, for the whole server");
    // Asking about other people's copies is off until an administrator turns it on, and says what is sent.
    let copies = &props["compareCopies"];
    assert_eq!(copies["default"], false);
    assert!(copies["x-witty-scope"].is_null());
    assert!(copies["description"].as_str().unwrap().contains("Only the disc's table of contents is sent"));
    assert_eq!(s["additionalProperties"], false);
}

/// The page calls only routes the program has: every operation the page's host module names.
#[test]
fn the_page_calls_documented_operations() {
    let ts = std::fs::read_to_string(root().join("src/host.ts")).unwrap();
    let documented: BTreeSet<String> = operations().into_iter().map(|o| o.2).collect();
    let mut called = vec![];
    for chunk in ts.split("b.call('").skip(1) {
        called.push(chunk.split('\'').next().unwrap().to_string());
    }
    assert!(called.len() >= 6, "{called:?}");
    for c in called {
        assert!(documented.contains(&c), "the page calls {c}, which api.json doesn't have");
    }
}
