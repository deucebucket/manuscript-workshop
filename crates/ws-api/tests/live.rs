//! Live refresh: `manuscript.added` / `manuscript.removed` reach the bus and the log, and
//! SIGHUP-style reloads change only the safe parts of the config.
mod common;

use axum::http::{Method, StatusCode};
use common::import::*;
use common::*;
use serde_json::json;
use ws_core::Manuscript;

fn drain(bus: &mut tokio::sync::broadcast::Receiver<ws_core::Event>, into: &mut Vec<ws_core::Event>) {
    while let Ok(e) = bus.try_recv() {
        into.push(e);
    }
}

#[tokio::test]
async fn an_import_announces_the_new_manuscript_and_removal_announces_its_end() {
    let fx = Fixture::new();
    let mut bus = fx.state.bus.subscribe();
    let up = upload_raw(&fx, "pages.zip", zip_of(&["p1.png", "p2.png"])).await;
    let id = up.json()["upload_id"].as_str().unwrap().to_string();
    let p = browser_json(&fx, Method::POST, "/api/import/preview", Some(json!({"input": format!("upload:{id}")}))).await.json();
    let s = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"], "edits": {"title": "Fresh Book"}}))).await;
    assert_eq!(s.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&s.body));
    let job = wait_job(&fx, s.json()["job"]["id"].as_u64().unwrap()).await;
    assert_eq!(job["state"], "done");

    let mut seen = Vec::new();
    until("manuscript.added on the bus", || {
        drain(&mut bus, &mut seen);
        seen.iter().any(|e| e.kind == "manuscript.added")
    })
    .await;
    // The bus may carry an event twice (streams skip a seq they have seen); the log has it once.
    let mut added: Vec<_> = seen.iter().filter(|e| e.kind == "manuscript.added").collect();
    added.sort_by_key(|e| e.seq);
    added.dedup_by_key(|e| e.seq);
    assert_eq!(added.len(), 1, "announced once");
    assert_eq!(added[0].payload, json!({"slug": "fresh-book", "title": "Fresh Book"}));
    assert_eq!(added[0].author.to_string(), "agent:library");
    // import.* events reach the bus too (directly or as the newest of a batch the stream reads from the log).
    let log = fx.state.store.events_since(0, 1000).unwrap();
    assert!(log.iter().any(|e| e.kind == "import.progress"));
    assert_eq!(log.iter().filter(|e| e.kind == "manuscript.added").count(), 1);
    assert!(!log.iter().any(|e| e.kind == "manuscript.added" && e.payload["slug"] == MS), "the fixture's manuscript was already there");

    let token = browser_get(&fx, "/api/manuscripts/fresh-book/remove-preview").await.json()["confirm"].as_str().unwrap().to_string();
    let gone = browser_json(&fx, Method::DELETE, &format!("/api/manuscripts/fresh-book?confirm={token}"), None).await;
    assert_eq!(gone.status, StatusCode::OK);
    drain(&mut bus, &mut seen);
    let mut removed: Vec<_> = seen.iter().filter(|e| e.kind == "manuscript.removed").collect();
    removed.sort_by_key(|e| e.seq);
    removed.dedup_by_key(|e| e.seq);
    assert_eq!(removed.len(), 1, "removal is announced at once");
    assert_eq!(removed[0].payload, json!({"slug": "fresh-book"}));
    assert!(seen.iter().any(|e| e.kind == "import.remove_confirmed"));
}

#[tokio::test]
async fn a_manuscript_added_by_another_process_is_announced_by_the_log_watcher() {
    let fx = Fixture::new();
    let mut bus = fx.state.bus.subscribe();
    let watcher = tokio::spawn(ws_api::watch_log(fx.state.clone()));
    // Another process (a CLI import) writes the row and an event straight into the database.
    let other = ws_store::Store::open(&fx.state.cfg.data_dir.join("workshop.db")).unwrap();
    other
        .upsert_manuscript(&Manuscript { slug: "from-cli".into(), title: "From the CLI".into(), source: ws_core::Source::Folder { path: "/x".into() }, license: None, imported_ms: 2 })
        .unwrap();
    other.append_event(&ws_core::Author::Agent("importer".into()), "import.done", json!({"slug": "from-cli"})).unwrap();
    let mut seen = Vec::new();
    until("manuscript.added from the log watcher", || {
        drain(&mut bus, &mut seen);
        seen.iter().any(|e| e.kind == "manuscript.added" && e.payload["slug"] == "from-cli")
    })
    .await;
    watcher.abort();
}

#[tokio::test]
async fn the_event_stream_carries_the_new_kinds() {
    let fx = Fixture::new();
    // Written to the log by the watch, so `GET /api/events` (and SSE, which reads the same log) has them.
    fx.state.store.upsert_manuscript(&Manuscript { slug: "late".into(), title: "Late".into(), source: ws_core::Source::Folder { path: "/x".into() }, license: None, imported_ms: 3 }).unwrap();
    let watcher = tokio::spawn(ws_api::watch_log(fx.state.clone()));
    fx.state.store.append_event(&ws_core::Author::Agent("importer".into()), "import.done", json!({"slug": "late"})).unwrap();
    until("manuscript.added in the log", || {
        fx.state.store.events_since(0, 1000).unwrap().iter().any(|e| e.kind == "manuscript.added" && e.payload["slug"] == "late")
    })
    .await;
    watcher.abort();
    let events = browser_get(&fx, "/api/events?since=0").await.json();
    assert!(events.to_string().contains("manuscript.added"), "{events}");
}

#[tokio::test]
async fn reload_changes_only_the_safe_parts() {
    let fx = Fixture::new();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.counts.fields = vec!["stamps".into()];
    cfg.views.set("findings", false);
    let out = ws_api::reload::apply(&fx.state, &cfg);
    assert!(out.applied && !out.needs_restart, "{out:?}");
    assert_eq!(fx.state.live().counts.fields, ["stamps"]);
    let fields = browser_get(&fx, &format!("/api/manuscripts/{MS}/count-fields")).await.json();
    assert!(fields.to_string().contains("stamps") && !fields.to_string().contains("figures"), "{fields}");
    assert_eq!(browser_get(&fx, "/api/features").await.json()["views"]["findings"], false);
    // Unsafe changes are reported and not applied.
    let mut moved = cfg.clone();
    moved.browser_bind = "127.0.0.1:9999".parse().unwrap();
    moved.allow_logins.clear();
    let out = ws_api::reload::apply(&fx.state, &moved);
    assert!(out.needs_restart && !out.applied);
    assert_eq!(fx.state.cfg.browser_bind.port(), 8460);
    assert_eq!(get(fx.browser(), "/api/me", &[(LOGIN_HEADER, LOGIN)]).await.status, StatusCode::OK, "logins unchanged");
    // A label without the assistant the server started with stays null.
    let mut labelled = cfg.clone();
    labelled.assistant = Some(ws_api::AssistantConfig { command: vec!["true".into()], root: cfg.data_dir.clone(), workdir: None, sources: vec![], label: Some("X".into()), author: None, ..Default::default() });
    let out = ws_api::reload::apply(&fx.state, &labelled);
    assert!(out.needs_restart);
    assert_eq!(browser_get(&fx, "/api/features").await.json()["chat_label"], json!(null));
}
