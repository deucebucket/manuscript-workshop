//! The event feed (`GET /api/events`) and what `POST /api/focus` refuses.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};
use ws_core::Author;

fn fill(fx: &Fixture, n: i64) {
    for i in 1..=n {
        fx.state.store.append_event(&Author::Agent("scribe".into()), "focus", json!({ "n": i })).unwrap();
    }
}

fn seqs(r: &Reply) -> Vec<i64> {
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    r.json().as_array().unwrap().iter().map(|e| e["seq"].as_i64().unwrap()).collect()
}

async fn focus(fx: &Fixture, body: Value) -> Reply {
    send(fx.browser(), Method::POST, "/api/focus", &[(LOGIN_HEADER, LOGIN)], Some(body)).await
}

fn rect(image: &str, x: f64) -> Value {
    json!({"image": image, "shape": {"type": "rect", "x": x, "y": 0.1, "w": 0.2, "h": 0.2}})
}

#[tokio::test]
async fn events_default_to_the_first_100() {
    let fx = Fixture::new();
    fill(&fx, 120);
    let r = browser_get(&fx, "/api/events").await;
    assert_eq!(seqs(&r), (1..=100).collect::<Vec<_>>());
    assert_eq!(r.json()[0], json!({"seq": 1, "ts_ms": r.json()[0]["ts_ms"], "author": "agent:scribe", "kind": "focus", "payload": {"n": 1}}));
}

#[tokio::test]
async fn events_since_and_limit() {
    let fx = Fixture::new();
    fill(&fx, 10);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?since=7").await), [8, 9, 10]);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?since=2&limit=3").await), [3, 4, 5]);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?since=10").await), [] as [i64; 0]);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?since=99").await), [] as [i64; 0]);
    let agent = get(fx.agent(), "/api/events?limit=2", &[("Authorization", &fx.bearer())]).await;
    assert_eq!(seqs(&agent), [1, 2]);
}

#[tokio::test]
async fn events_limit_is_capped_at_500() {
    let fx = Fixture::new();
    fill(&fx, 510);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?limit=500").await).len(), 500);
    assert_eq!(seqs(&browser_get(&fx, "/api/events?limit=501").await), (1..=500).collect::<Vec<_>>());
    assert_eq!(seqs(&browser_get(&fx, "/api/events?limit=4000000000&since=5").await), (6..=505).collect::<Vec<_>>());
}

#[tokio::test]
async fn events_bad_params_are_400_json() {
    let fx = Fixture::new();
    fill(&fx, 3);
    let bad = [
        "since=abc",
        "since=-1",
        "since=1.5",
        "since=",
        "limit=abc",
        "limit=0",
        "limit=-3",
        "limit=",
        "limit=99999999999999999999",
        "since=1&since=2",
    ];
    for query in bad {
        let r = browser_get(&fx, &format!("/api/events?{query}")).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{query}");
        assert!(r.json()["error"].is_string(), "{query}");
    }
}

#[tokio::test]
async fn events_and_focus_require_the_listeners_credential() {
    let fx = Fixture::new();
    let body = json!({"manuscript": MS, "page": PAGE});
    assert_unauthorized(&get(fx.browser(), "/api/events", &[]).await);
    assert_unauthorized(&get(fx.agent(), "/api/events", &[(LOGIN_HEADER, LOGIN)]).await);
    assert_unauthorized(&send(fx.browser(), Method::POST, "/api/focus", &[], Some(body.clone())).await);
    assert_unauthorized(&send(fx.agent(), Method::POST, "/api/focus", &[(LOGIN_HEADER, LOGIN)], Some(body)).await);
    assert!(fx.state.store.events_since(0, 10).unwrap().is_empty());
}

#[tokio::test]
async fn focus_without_a_region_is_attributed_to_the_caller() {
    let mut fx = Fixture::new();
    let r = focus(&fx, json!({"manuscript": MS, "page": PAGE, "author": "agent:scribe"})).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let event = r.json();
    assert_eq!(event["author"], "reader");
    assert_eq!(event["payload"], json!({"manuscript": MS, "page": PAGE, "region": null}));
    assert_eq!(serde_json::to_value(fx.bus_rx.try_recv().unwrap()).unwrap(), event);
    assert_eq!(serde_json::to_value(fx.state.store.events_since(0, 10).unwrap()).unwrap(), json!([event]));
}

#[tokio::test]
async fn focus_refusals_append_nothing() {
    let mut fx = Fixture::new();
    let r = focus(&fx, json!({"manuscript": "no-such", "page": PAGE})).await;
    assert_error(&r, StatusCode::NOT_FOUND, "no page \"f1r\" in manuscript \"no-such\"");
    let r = focus(&fx, json!({"manuscript": MS, "page": "f99v"})).await;
    assert_error(&r, StatusCode::NOT_FOUND, "no page \"f99v\" in manuscript \"sample-codex\"");

    let r = focus(&fx, json!({"manuscript": MS, "page": PAGE, "region": rect(SHA, 0.9)})).await;
    assert_error(&r, StatusCode::BAD_REQUEST, "invalid region: rect exceeds image bounds");
    // An out-of-range region is a bad request even on a stale image.
    let r = focus(&fx, json!({"manuscript": MS, "page": PAGE, "region": rect("old", 0.9)})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    let r = focus(&fx, json!({"manuscript": MS, "page": PAGE, "region": rect("old", 0.1)})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json(), json!({"error": "stale_image", "current": SHA}));

    for body in [json!({"manuscript": MS}), json!({"page": PAGE}), json!({"manuscript": MS, "page": 7}), json!([])] {
        assert_eq!(focus(&fx, body).await.status, StatusCode::BAD_REQUEST);
    }
    let bad_shape = json!({"manuscript": MS, "page": PAGE, "region": {"image": SHA, "shape": {"type": "blob"}}});
    assert_eq!(focus(&fx, bad_shape).await.status, StatusCode::BAD_REQUEST);

    let foreign = [(LOGIN_HEADER, LOGIN), ("Origin", "https://evil.example")];
    let r = send(fx.browser(), Method::POST, "/api/focus", &foreign, Some(json!({"manuscript": MS, "page": PAGE}))).await;
    assert_error(&r, StatusCode::FORBIDDEN, "bad_origin");

    assert!(fx.state.store.events_since(0, 10).unwrap().is_empty());
    assert!(fx.bus_rx.try_recv().is_err());
}
