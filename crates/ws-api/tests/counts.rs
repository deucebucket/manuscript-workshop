//! Counts routes: auth, read/write, validation, export.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};

fn uri() -> String {
    format!("/api/manuscripts/{MS}/pages/{PAGE}/counts")
}
fn export_uri(q: &str) -> String {
    format!("/api/manuscripts/{MS}/counts/export{q}")
}
async fn put(fx: &Fixture, body: Value) -> Reply {
    send(fx.browser(), Method::PUT, &uri(), &[(LOGIN_HEADER, LOGIN)], Some(body)).await
}

#[tokio::test]
async fn every_counts_route_needs_credentials() {
    let fx = Fixture::new();
    for (method, u, body) in [
        (Method::GET, uri(), None),
        (Method::PUT, uri(), Some(json!({"figures": 1}))),
        (Method::GET, export_uri(""), None),
    ] {
        assert_unauthorized(&send(fx.browser(), method.clone(), &u, &[], body.clone()).await);
        assert_unauthorized(&send(fx.agent(), method.clone(), &u, &[(LOGIN_HEADER, LOGIN)], body.clone()).await);
        assert_unauthorized(&send(fx.agent(), method, &u, &[("Authorization", "Bearer wrong")], body).await);
    }
}

#[tokio::test]
async fn put_then_get_attributes_the_caller() {
    let fx = Fixture::new();
    let r = browser_get(&fx, &uri()).await;
    assert_eq!(r.status, StatusCode::OK);
    let f0 = &r.json()["fields"][0];
    for (k, v) in [("field", json!("figures")), ("value", Value::Null), ("note", Value::Null), ("author", Value::Null), ("ts_ms", Value::Null)] {
        assert_eq!(f0[k], v, "{k}");
    }

    let r = put(&fx, json!({"figures": 7, "initials": {"value": 2, "note": "faint"}, "author": "agent:evil"})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "unknown keys are not fields");
    let r = put(&fx, json!({"figures": 7, "initials": {"value": 2, "note": "faint"}})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let f = &r.json()["fields"];
    assert_eq!((f[0]["value"].clone(), f[0]["author"].clone()), (json!(7), json!("reader")));
    assert_eq!((f[1]["value"].clone(), f[1]["note"].clone()), (json!(2), json!("faint")));
    assert_eq!(f[2]["value"], Value::Null);

    // An agent writes through the bearer listener, under its own name, and latest wins.
    let r = send(fx.agent(), Method::PUT, &uri(), &[("Authorization", &fx.bearer())], Some(json!({"figures": 8, "initials": null}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = browser_get(&fx, &uri()).await;
    assert_eq!((r.json()["fields"][0]["value"].clone(), r.json()["fields"][0]["author"].clone()), (json!(8), json!("agent:scribe")));
    assert_eq!(r.json()["fields"][1]["value"], Value::Null);
    assert_eq!(r.json()["fields"][1]["note"], json!("faint"), "a bare value keeps the note");
}

#[tokio::test]
async fn bad_writes_are_400_or_404() {
    let fx = Fixture::new();
    for body in [json!({"nope": 1}), json!({}), json!({"figures": -1}), json!({"figures": 1.5}), json!({"figures": "x"})] {
        let r = put(&fx, body.clone()).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}: {:?}", String::from_utf8_lossy(&r.body));
    }
    let r = send(fx.browser(), Method::PUT, &format!("/api/manuscripts/{MS}/pages/none/counts"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"figures": 1}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(browser_get(&fx, "/api/manuscripts/none/counts/export").await.status, StatusCode::NOT_FOUND);
    assert_eq!(browser_get(&fx, &export_uri("?format=xml")).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_write_emits_a_counts_event_only_when_something_changed() {
    let mut fx = Fixture::new();
    put(&fx, json!({"figures": 3})).await;
    let ev = fx.bus_rx.try_recv().unwrap();
    assert_eq!(ev.kind, "counts.updated");
    assert_eq!(ev.payload, json!({"manuscript": MS, "page": PAGE, "fields": ["figures"]}));
    put(&fx, json!({"figures": 3})).await;
    assert!(fx.bus_rx.try_recv().is_err());
}

#[tokio::test]
async fn export_json_and_csv_mark_missing() {
    let fx = Fixture::new();
    put(&fx, json!({"figures": 3, "ornaments": 0})).await;

    let r = browser_get(&fx, &export_uri("")).await;
    assert_eq!(r.status, StatusCode::OK);
    let j = r.json();
    assert_eq!(j["fields"], json!(["figures", "initials", "ornaments"]));
    assert_eq!((j["pages_total"].clone(), j["pages_counted"].clone()), (json!(1), json!(0)));
    assert_eq!(j["pages"][0]["counts"], json!({"figures": 3, "initials": null, "ornaments": 0}));
    assert_eq!(j["pages"][0]["missing"], json!(["initials"]));

    let r = browser_get(&fx, &export_uri("?format=csv")).await;
    assert!(r.content_type.starts_with("text/csv"), "{}", r.content_type);
    assert_eq!(String::from_utf8(r.body).unwrap(), "page,label,figures,initials,ornaments\r\nf1r,1r,3,missing,0\r\n");
    let r = get(fx.agent(), &export_uri("?format=csv&missing=NA"), &[("Authorization", &fx.bearer())]).await;
    assert!(String::from_utf8(r.body).unwrap().contains("f1r,1r,3,NA,0"));

    put(&fx, json!({"initials": 1})).await;
    assert_eq!(browser_get(&fx, &export_uri("")).await.json()["pages_counted"], json!(1));
}
