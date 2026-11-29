//! Explore mode records: tasks, concepts, ideas and uses.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

#[tokio::test]
async fn explore_records_round_trip() {
    let fx = Fixture::new();
    let base = format!("/api/manuscripts/{MS}/explore");
    let task = json!({"title": "Spot it", "kind": "spot", "why": "One sentence.",
                      "region": {"page": PAGE, "x": 0.1, "y": 0.1, "w": 0.3, "h": 0.2}});
    let r = send(fx.agent(), Method::PUT, &format!("{base}/tasks/spot-1"), &[("Authorization", &fx.bearer())], Some(task.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    // A task on a page that does not exist, a bad kind, an unknown collection.
    let mut bad = task.clone();
    bad["region"]["page"] = json!("nope");
    assert_eq!(send(fx.agent(), Method::PUT, &format!("{base}/tasks/x"), &[("Authorization", &fx.bearer())], Some(bad)).await.status, StatusCode::NOT_FOUND);
    let mut bad = task.clone();
    bad["kind"] = json!("guess");
    assert_eq!(send(fx.agent(), Method::PUT, &format!("{base}/tasks/x"), &[("Authorization", &fx.bearer())], Some(bad)).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(browser_get(&fx, &format!("{base}/secrets")).await.status, StatusCode::NOT_FOUND);
    // The reader's own idea, written from the browser, carries the reader's name.
    let r = send(fx.browser(), Method::PUT, &format!("{base}/ideas/idea-1"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"text": "maybe the tails mean something"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    let ideas = browser_get(&fx, &format!("{base}/ideas")).await.json();
    assert_eq!(ideas.as_array().unwrap().len(), 1);
    assert_eq!(ideas[0]["data"]["text"], json!("maybe the tails mean something"));
    assert!(!ideas[0]["author"].as_str().unwrap().is_empty());
    let tasks = browser_get(&fx, &format!("{base}/tasks")).await.json();
    assert_eq!(tasks[0]["key"], json!("spot-1"));
    // Curated content is for agents only; a reader cannot rewrite it.
    let r = send(fx.browser(), Method::PUT, &format!("{base}/tasks/spot-1"), &[(LOGIN_HEADER, LOGIN)], Some(task.clone())).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(send(fx.browser(), Method::DELETE, &format!("{base}/tasks/spot-1"), &[(LOGIN_HEADER, LOGIN)], None).await.status, StatusCode::FORBIDDEN);
    // A link that would run script is refused.
    let mut bad = task.clone();
    bad["reveal"] = json!({"answer": {"value": 1, "label": "x", "source": "javascript:alert(1)"}});
    assert_eq!(send(fx.agent(), Method::PUT, &format!("{base}/tasks/x"), &[("Authorization", &fx.bearer())], Some(bad)).await.status, StatusCode::BAD_REQUEST);
    // An idea belongs to its author: the reader cannot change or delete an agent's idea.
    let r = send(fx.agent(), Method::PUT, &format!("{base}/ideas/agent-idea"), &[("Authorization", &fx.bearer())], Some(json!({"text": "agent's"}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = send(fx.browser(), Method::PUT, &format!("{base}/ideas/agent-idea"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"text": "mine now"}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(send(fx.browser(), Method::DELETE, &format!("{base}/ideas/agent-idea"), &[(LOGIN_HEADER, LOGIN)], None).await.status, StatusCode::FORBIDDEN);
    // The agent (coordinator) may update the reader's idea, e.g. to mark it queued.
    let r = send(fx.agent(), Method::PUT, &format!("{base}/ideas/idea-1"), &[("Authorization", &fx.bearer())], Some(json!({"text": "maybe the tails mean something", "status": "queued"}))).await;
    assert_eq!(r.status, StatusCode::OK);
    send(fx.agent(), Method::DELETE, &format!("{base}/ideas/agent-idea"), &[("Authorization", &fx.bearer())], None).await;
    let r = send(fx.browser(), Method::DELETE, &format!("{base}/ideas/idea-1"), &[(LOGIN_HEADER, LOGIN)], None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(browser_get(&fx, &format!("{base}/ideas")).await.json().as_array().unwrap().len(), 0);
}
