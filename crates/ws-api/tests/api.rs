//! Identity on the two listeners, and annotation writes.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use ws_core::Author;

fn note(body: &str) -> serde_json::Value {
    json!({"manuscript": MS, "page": PAGE, "region": null, "kind": "note", "body": body, "tags": ["t"], "parent": null})
}

#[tokio::test]
async fn browser_in_proxy_mode_requires_the_login_header() {
    let fx = Fixture::new();
    assert_unauthorized(&get(fx.browser(), "/api/manuscripts", &[]).await);
    assert_unauthorized(&send(fx.browser(), Method::POST, &annotations_uri(), &[], Some(note("x"))).await);
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
}

#[tokio::test]
async fn browser_rejects_unlisted_login() {
    let fx = Fixture::new();
    for login in ["stranger@example.com", "READER@EXAMPLE.COM", "reader", ""] {
        assert_unauthorized(&get(fx.browser(), "/api/manuscripts", &[(LOGIN_HEADER, login)]).await);
    }
}

#[tokio::test]
async fn browser_rejects_repeated_login_header() {
    let fx = Fixture::new();
    let headers = [(LOGIN_HEADER, LOGIN), (LOGIN_HEADER, "stranger@example.com")];
    assert_unauthorized(&get(fx.browser(), "/api/manuscripts", &headers).await);
}

#[tokio::test]
async fn browser_accepts_listed_login() {
    let fx = Fixture::new();
    let r = browser_get(&fx, "/api/manuscripts").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()[0]["slug"], MS);
}

#[tokio::test]
async fn browser_does_not_accept_agent_tokens() {
    let fx = Fixture::new();
    let bearer = fx.bearer();
    assert_unauthorized(&get(fx.browser(), "/api/manuscripts", &[("Authorization", &bearer)]).await);
}

#[tokio::test]
async fn browser_guards_tiles_and_web_app() {
    let fx = Fixture::new();
    assert_unauthorized(&get(fx.browser(), &format!("/iiif/{MS}/{PAGE}/info.json"), &[]).await);
    assert_unauthorized(&get(fx.browser(), "/", &[]).await);
}

#[tokio::test]
async fn agent_rejects_bad_token() {
    let fx = Fixture::new();
    let lowercase_scheme_wrong_token = format!("bearer {}x", fx.token);
    let basic = format!("Basic {}", fx.token);
    for auth in ["Bearer nope", "Bearer ", "Bearer", &fx.token, &basic, &lowercase_scheme_wrong_token] {
        assert_unauthorized(&get(fx.agent(), "/api/manuscripts", &[("Authorization", auth)]).await);
    }
    assert_unauthorized(&get(fx.agent(), "/api/manuscripts", &[]).await);
    assert_unauthorized(&get(fx.agent(), &format!("/iiif/{MS}/{PAGE}/info.json"), &[]).await);
}

#[tokio::test]
async fn agent_ignores_the_login_header() {
    let fx = Fixture::new();
    // A valid allowlisted login and no bearer token: still unauthorized here.
    assert_unauthorized(&get(fx.agent(), "/api/manuscripts", &[(LOGIN_HEADER, LOGIN)]).await);
    let r = send(fx.agent(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(note("x"))).await;
    assert_unauthorized(&r);
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
}

#[tokio::test]
async fn author_in_body_is_ignored() {
    let fx = Fixture::new();
    let bearer = fx.bearer();
    let mut body = note("from an agent");
    body["author"] = json!("reader");
    // Even with an allowlisted login header alongside, the token decides.
    let headers = [("Authorization", bearer.as_str()), (LOGIN_HEADER, LOGIN)];
    let r = send(fx.agent(), Method::POST, &annotations_uri(), &headers, Some(body)).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json()["author"], "agent:scribe");
    let stored = fx.state.store.list_annotations(MS, PAGE).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].author, Author::Agent("scribe".into()));
}

#[tokio::test]
async fn browser_post_is_authored_by_the_mapped_user() {
    let fx = Fixture::new();
    let mut body = note("from the browser");
    body["author"] = json!("agent:scribe");
    let r = send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(body)).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json()["author"], "reader");
    assert_eq!(fx.state.store.list_annotations(MS, PAGE).unwrap()[0].author, Author::User("reader".into()));
}

#[tokio::test]
async fn post_then_list() {
    let mut fx = Fixture::new();
    let bearer = fx.bearer();
    let headers = [("Authorization", bearer.as_str())];
    let body = json!({
        "kind": "finding", "body": "a mark here", "tags": ["ink"],
        "region": {"image": SHA, "shape": {"type": "rect", "x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4}}
    });
    let created = send(fx.agent(), Method::POST, &annotations_uri(), &headers, Some(body)).await;
    assert_eq!(created.status, StatusCode::CREATED);
    let id = created.json()["id"].as_i64().unwrap();

    // Listed on both listeners.
    let listed = get(fx.agent(), &annotations_uri(), &headers).await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json(), json!([created.json()]));
    assert_eq!(browser_get(&fx, &annotations_uri()).await.json(), json!([created.json()]));

    let ev = fx.bus_rx.try_recv().expect("event on the bus");
    assert_eq!(ev.kind, "annotation.created");
    assert_eq!(ev.author, Author::Agent("scribe".into()));
    assert_eq!(ev.payload["id"], id);
    assert!(fx.bus_rx.try_recv().is_err(), "exactly one event");
}

#[tokio::test]
async fn post_to_unknown_manuscript_or_page_is_404() {
    let mut fx = Fixture::new();
    let h = [(LOGIN_HEADER, LOGIN)];
    for uri in [format!("/api/manuscripts/{MS}/pages/nope/annotations"), format!("/api/manuscripts/nope/pages/{PAGE}/annotations")] {
        let body = json!({"kind": "note", "body": "x"});
        let r = send(fx.browser(), Method::POST, &uri, &h, Some(body)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
        assert!(r.json()["error"].is_string());
        assert_eq!(get(fx.browser(), &uri, &h).await.status, StatusCode::NOT_FOUND);
    }
    assert!(fx.bus_rx.try_recv().is_err(), "no event for a rejected write");
}

#[tokio::test]
async fn post_with_invalid_input_is_400() {
    let mut fx = Fixture::new();
    let h = [(LOGIN_HEADER, LOGIN)];
    let bad_region = json!({"kind": "note", "body": "x",
        "region": {"image": SHA, "shape": {"type": "rect", "x": 0.5, "y": 0.0, "w": 0.6, "h": 0.1}}});
    let r = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(bad_region)).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json(), json!({"error": "invalid region: rect exceeds image bounds"}));

    // The path names the page; a body that names a different one is refused.
    let mut elsewhere = note("x");
    elsewhere["page"] = json!("f2v");
    let cases = [elsewhere, json!({"body": "no kind"}), json!({"kind": "note", "body": "x", "parent": 999})];
    for body in cases {
        let r = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(body)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
        assert!(r.json()["error"].is_string());
    }
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
    assert!(fx.bus_rx.try_recv().is_err());
}

#[tokio::test]
async fn patch_updates_and_broadcasts() {
    let mut fx = Fixture::new();
    let h = [(LOGIN_HEADER, LOGIN)];
    let bearer = fx.bearer();
    let created = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(note("first"))).await.json();
    let uri = format!("/api/annotations/{}", created["id"]);
    fx.bus_rx.try_recv().unwrap();

    // An agent edits the user's note: the note keeps its author, the event names the editor.
    let patch = json!({"body": "second", "status": "resolved", "author": "reader"});
    let r = send(fx.agent(), Method::PATCH, &uri, &[("Authorization", &bearer)], Some(patch)).await;
    assert_eq!(r.status, StatusCode::OK);
    let updated = r.json();
    assert_eq!(updated["body"], "second");
    assert_eq!(updated["status"], "resolved");
    assert_eq!(updated["tags"], json!(["t"]));
    assert_eq!(updated["author"], "reader");
    let ev = fx.bus_rx.try_recv().expect("update event");
    assert_eq!(ev.kind, "annotation.updated");
    assert_eq!(ev.author, Author::Agent("scribe".into()));

    let missing = send(fx.browser(), Method::PATCH, "/api/annotations/999", &h, Some(json!({"body": "x"}))).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert!(missing.json()["error"].is_string());
    let not_a_number = send(fx.browser(), Method::PATCH, "/api/annotations/abc", &h, Some(json!({"body": "x"}))).await;
    assert_eq!(not_a_number.status, StatusCode::BAD_REQUEST);
    assert!(not_a_number.json()["error"].is_string());
    assert_unauthorized(&send(fx.browser(), Method::PATCH, &uri, &[], Some(json!({"body": "x"}))).await);
}

#[tokio::test]
async fn region_must_name_the_current_image() {
    let mut fx = Fixture::new();
    let h = [(LOGIN_HEADER, LOGIN)];
    let on = |image: &str| json!({"kind": "note", "body": "x", "region": {"image": image, "shape": {"type": "point", "x": 0.5, "y": 0.5}}});

    let stale = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(on("0ld5ha"))).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.json(), json!({"error": "stale_image", "current": SHA}));
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
    assert!(fx.bus_rx.try_recv().is_err(), "no event for a rejected write");

    let current = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(on(SHA))).await;
    assert_eq!(current.status, StatusCode::CREATED);
    assert_eq!(current.json()["region"]["image"], SHA);
    assert_eq!(fx.state.store.list_annotations(MS, PAGE).unwrap().len(), 1);
}

#[tokio::test]
async fn me_names_the_caller_on_both_listeners() {
    let fx = Fixture::new();
    assert_eq!(browser_get(&fx, "/api/me").await.json(), serde_json::json!({"author": "reader"}));
    let r = get(fx.agent(), "/api/me", &[("Authorization", &fx.bearer())]).await;
    assert_eq!(r.json(), serde_json::json!({"author": "agent:scribe"}));
    assert_unauthorized(&get(fx.browser(), "/api/me", &[]).await);
}

fn local_mode(fx: &Fixture) -> axum::Router {
    let mut cfg = (*fx.state.cfg).clone();
    cfg.local_mode = true;
    cfg.proxy_login_header = None;
    let (bus, _) = tokio::sync::broadcast::channel(16);
    ws_api::browser_router(ws_api::AppState::new(fx.state.store.clone(), cfg, bus))
}

#[tokio::test]
async fn local_mode_trusts_a_loopback_browser_as_the_local_user() {
    let fx = Fixture::new();
    let r = get(local_mode(&fx), "/api/me", &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["author"], "me");
    let r = send(local_mode(&fx), Method::POST, &annotations_uri(), &[("Origin", "http://127.0.0.1:8460")], Some(note("x"))).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(fx.state.store.list_annotations(MS, PAGE).unwrap()[0].author.to_string(), "me");
}

#[tokio::test]
async fn local_mode_refuses_other_host_names_and_proxied_requests() {
    let fx = Fixture::new();
    // A configured non-loopback name is a proxy's name: no local identity through it.
    assert_unauthorized(&get(local_mode(&fx), "/api/me", &[("Host", PROXY_HOST)]).await);
    for h in ["X-Forwarded-For", "Forwarded", "X-Real-IP", "X-Forwarded-Host"] {
        assert_unauthorized(&get(local_mode(&fx), "/api/me", &[(h, "203.0.113.9")]).await);
    }
    // The agent listener still needs its token.
    assert_unauthorized(&get(fx.agent(), "/api/me", &[]).await);
}
