//! Multi-turn chat through a fake client: auth, queueing, context, storage.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

/// A client that answers with the last message it was sent (so tests can see the context).
const ECHO: &str = r#"#!/usr/bin/env python3
import json, sys
msgs = json.load(open(sys.argv[sys.argv.index("--messages") + 1]))
last = msgs[-1]["content"]
if "please refuse" in last:
    print(json.dumps({"refused": "GPU busy: test"})); sys.stderr.write("refused: GPU busy\n"); sys.exit(1)
print(json.dumps({"delta": "turns=%d grounded=%s | " % (len(msgs), "--grounded" in sys.argv)}))
print(json.dumps({"delta": last}))
print(json.dumps({"done": True, "looped": False}))
"#;

fn with_assistant(mut fx: Fixture) -> Fixture {
    let script = fx.dir.path().join("fake-chat");
    std::fs::write(&script, ECHO).unwrap();
    let mut p = std::fs::metadata(&script).unwrap().permissions();
    p.set_mode(0o755);
    std::fs::set_permissions(&script, p).unwrap();
    std::fs::create_dir_all(fx.dir.path().join("docs")).unwrap();
    std::fs::write(fx.dir.path().join("docs/OVERVIEW.md"), "SOURCE TEXT").unwrap();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.assistant = Some(ws_api::AssistantConfig {
        command: vec![script.to_string_lossy().into_owned()],
        root: fx.dir.path().to_path_buf(),
        workdir: None,
        sources: vec!["docs/OVERVIEW.md".into()], label: None, author: None, args: Some(vec!["chat".into(), "--messages".into(), "{messages}".into(), "{grounded}".into()]), grounded_args: Some(vec!["--grounded".into()]) });
    fx.state.cfg = std::sync::Arc::new(cfg);
    fx
}

async fn post(fx: &Fixture, conv: &str, body: Value) -> Reply {
    send(fx.browser(), Method::POST, &format!("/api/chat/{conv}/messages"), &[(LOGIN_HEADER, LOGIN)], Some(body)).await
}

/// Wait until the conversation has `n` messages.
async fn wait_for(fx: &Fixture, conv: &str, n: usize) -> Value {
    for _ in 0..100 {
        let r = browser_get(fx, &format!("/api/chat/{conv}")).await.json();
        if r.as_array().unwrap().len() >= n {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("conversation {conv} never reached {n} messages");
}

#[tokio::test]
async fn chat_routes_are_browser_only_authenticated_and_404_without_assistant() {
    let fx = Fixture::new();
    assert_eq!(browser_get(&fx, "/api/chat").await.status, StatusCode::NOT_FOUND);
    let fx = with_assistant(fx);
    assert_unauthorized(&get(fx.browser(), "/api/chat", &[]).await);
    assert_unauthorized(&send(fx.browser(), Method::POST, "/api/chat/c1/messages", &[], Some(json!({"text": "x"}))).await);
    // Not on the agent listener at all.
    let r = get(fx.agent(), "/api/chat", &[("Authorization", &fx.bearer())]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(post(&fx, "bad%20id", json!({"text": "x"})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(post(&fx, "c1", json!({"text": "  "})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(post(&fx, "c1", json!({"text": "x", "source": "../etc/passwd"})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(post(&fx, "c1", json!({"text": "x", "attach_page": true, "page_id": format!("{MS}/nope")})).await.status, StatusCode::NOT_FOUND);
    assert!(browser_get(&fx, "/api/chat/c1").await.json().as_array().unwrap().is_empty(), "nothing stored for refused requests");
}

#[tokio::test]
async fn a_conversation_keeps_history_and_attaches_page_context() {
    let fx = with_assistant(Fixture::new());
    // Page context: a note and a text layer.
    send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(json!({"kind": "note", "body": "NOTE ON PAGE"}))).await;
    send(fx.agent(), Method::PUT, &format!("/api/manuscripts/{MS}/pages/{PAGE}/text/diplomatic"), &[("Authorization", &fx.bearer())],
         Some(json!({"label": "Diplomatic", "lines": [{"n": "1", "text": "lorem ipsum"}]}))).await;

    let r = post(&fx, "c1", json!({"text": "first?", "page_id": format!("{MS}/{PAGE}"), "attach_page": true, "source": "docs/OVERVIEW.md"})).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["position"], json!(0));
    let msgs = wait_for(&fx, "c1", 2).await;
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(msgs[0]["author"], "alice");
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["author"], "model:assistant");
    let answer = msgs[1]["content"].as_str().unwrap();
    assert!(answer.starts_with("turns=1 grounded=True"), "{answer}");
    for needle in ["SOURCE TEXT", "NOTE ON PAGE", "lorem ipsum", "Question: first?"] {
        assert!(answer.contains(needle), "missing {needle}: {answer}");
    }
    // Second turn, no context: history goes along, ungrounded.
    post(&fx, "c1", json!({"text": "second?"})).await;
    let msgs = wait_for(&fx, "c1", 4).await;
    let answer = msgs[3]["content"].as_str().unwrap();
    assert!(answer.starts_with("turns=3 grounded=False | second?"), "{answer}");
    let convs = browser_get(&fx, "/api/chat").await.json();
    assert_eq!((convs[0]["id"].clone(), convs[0]["title"].clone(), convs[0]["messages"].clone()), (json!("c1"), json!("first?"), json!(4)));
}

#[tokio::test]
async fn a_refusal_is_stored_as_a_notice() {
    let fx = with_assistant(Fixture::new());
    post(&fx, "c2", json!({"text": "please refuse"})).await;
    let msgs = wait_for(&fx, "c2", 2).await;
    assert_eq!(msgs[1]["role"], "notice");
    assert_eq!(msgs[1]["content"], "The assistant is busy, try again in a bit.");
    assert_eq!(msgs[1]["meta"]["refused"], json!(true));
    let status = browser_get(&fx, "/api/chat/status").await.json();
    assert_eq!(status["queue"], json!([]));
}

#[tokio::test]
async fn conversations_are_private_to_their_owner() {
    let mut fx = with_assistant(Fixture::new());
    let mut cfg = (*fx.state.cfg).clone();
    cfg.allow_logins.insert("ana@example.com".into(), "ana".into());
    fx.state.cfg = std::sync::Arc::new(cfg);
    let ana = [(LOGIN_HEADER, "ana@example.com")];
    post(&fx, "c-alice", json!({"text": "mine"})).await;
    wait_for(&fx, "c-alice", 2).await;
    assert_eq!(get(fx.browser(), "/api/chat/c-alice", &ana).await.status, StatusCode::NOT_FOUND);
    let r = send(fx.browser(), Method::POST, "/api/chat/c-alice/messages", &ana, Some(json!({"text": "intrude"}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(get(fx.browser(), "/api/chat", &ana).await.json(), json!([]));
    assert_eq!(browser_get(&fx, "/api/chat/c-alice").await.json().as_array().unwrap().len(), 2, "nothing was added");
}

#[tokio::test]
async fn a_composition_can_be_attached() {
    let fx = with_assistant(Fixture::new());
    let auth = [("Authorization", fx.bearer())];
    let h: Vec<(&str, &str)> = auth.iter().map(|(k, v)| (*k, v.as_str())).collect();
    send(fx.agent(), Method::PUT, &format!("/api/manuscripts/{MS}/symbols/parts"), &h, Some(json!({"name": "Parts"}))).await;
    send(fx.agent(), Method::PUT, &format!("/api/manuscripts/{MS}/symbols/parts/loop"), &h,
         Some(json!({"name": "loop", "svg": "<svg viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\"/></svg>"}))).await;
    send(fx.agent(), Method::PUT, &format!("/api/manuscripts/{MS}/compositions/c1"), &h,
         Some(json!({"name": "my try", "notes": "loop on top", "layers": [{"symbol": "parts:loop", "x": 3, "y": 4, "rotation": 90, "flip_x": true}]}))).await;
    let r = post(&fx, "c-comp", json!({"text": "what is this?", "composition": format!("{MS}/c1")})).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", String::from_utf8_lossy(&r.body));
    let msgs = wait_for(&fx, "c-comp", 2).await;
    let answer = msgs[1]["content"].as_str().unwrap();
    for needle in ["Symbol composition \"my try\"", "Notes: loop on top", "- loop (parts:loop) at (3, 4), scale 1.00, rotated 90 deg, mirrored"] {
        assert!(answer.contains(needle), "missing {needle:?}: {answer}");
    }
    assert_eq!(post(&fx, "c-comp", json!({"text": "x", "composition": format!("{MS}/none")})).await.status, StatusCode::NOT_FOUND);
    send(fx.agent(), Method::PUT, &format!("/api/manuscripts/{MS}/equations/e1"), &h,
         Some(json!({"name": "loop sum", "left": [{"kind": "symbol", "ref": "parts:loop"}, {"kind": "symbol", "ref": "parts:loop", "flip_x": true}],
                     "ops": ["+"], "result": {"kind": "composition", "ref": "c1"}}))).await;
    post(&fx, "c-eq", json!({"text": "does it add up?", "equation": format!("{MS}/e1")})).await;
    let msgs = wait_for(&fx, "c-eq", 2).await;
    let answer = msgs[1]["content"].as_str().unwrap();
    assert!(answer.contains("Symbol equation \"loop sum\": loop [Parts] + loop [Parts] (mirrored) = composition c1"), "{answer}");
}
