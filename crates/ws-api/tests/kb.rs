//! Knowledge-base routes: relayed JSON, argument safety, 404 without `[kb]`.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use ws_api::KbConfig;

/// A stand-in KB program: prints its arguments back as JSON.
const FAKE_KB: &str = r#"
import json, sys
args = sys.argv[1:]
if args and args[0] == "boom":
    print("not json"); sys.exit(3)
print(json.dumps({"args": args}))
"#;

fn with_kb(fx: &mut Fixture) {
    let dir = fx.dir.path().join("kb");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fake_kb.py"), FAKE_KB).unwrap();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.kb = Some(KbConfig {
        command: vec!["python3".into(), "fake_kb.py".into()],
        workdir: dir,
        timeout_secs: 20,
        idea_timeout_secs: 20,
    });
    fx.state.cfg = std::sync::Arc::new(cfg);
}

#[tokio::test]
async fn without_a_kb_status_says_disabled_and_the_rest_is_404() {
    let fx = Fixture::new();
    let r = browser_get(&fx, "/api/kb/status").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json(), serde_json::json!({"enabled": false}));
    assert_eq!(browser_get(&fx, "/api/kb/search?q=x").await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn search_passes_query_after_double_dash() {
    let mut fx = Fixture::new();
    with_kb(&mut fx);
    let r = browser_get(&fx, "/api/kb/search?q=--root%3D%2Fetc%20daiin&k=99&page=f1r&type=report,finding").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let args: Vec<String> = serde_json::from_value(r.json()["args"].clone()).unwrap();
    assert_eq!(args, ["search", "--json", "-k", "30", "--type=report,finding", "--page=f1r", "--", "--root=/etc daiin"]);
}

#[tokio::test]
async fn bad_identifiers_and_kinds_are_refused() {
    let mut fx = Fixture::new();
    with_kb(&mut fx);
    for uri in ["/api/kb/known?kind=page&value=--root", "/api/kb/known?kind=shell&value=x", "/api/kb/search?q=x&page=a%20b"] {
        let r = browser_get(&fx, uri).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{uri}");
    }
    let r = browser_get(&fx, "/api/kb/known?kind=symbol&value=sign%20of%20four").await;
    assert_eq!(r.json()["args"], json!(["known", "--json", "--symbol=sign of four"]));
}

#[tokio::test]
async fn idea_is_posted_and_can_skip_the_model() {
    let mut fx = Fixture::new();
    with_kb(&mut fx);
    let r = send(fx.browser(), Method::POST, "/api/kb/idea",
        &[(LOGIN_HEADER, LOGIN), ("Origin", "http://127.0.0.1:8460"), ("Content-Type", "application/json")],
        Some(json!({"text": "the tall letters are page numbers", "summarise": false}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["args"], json!(["idea", "--json", "--no-llm", "--", "the tall letters are page numbers"]));
}

#[tokio::test]
async fn agents_can_search_with_a_token() {
    let mut fx = Fixture::new();
    with_kb(&mut fx);
    let bearer = fx.bearer();
    let r = get(fx.agent(), "/api/kb/search?q=closed%20lines", &[("Authorization", &bearer)]).await;
    assert_eq!(r.status, StatusCode::OK);
}
