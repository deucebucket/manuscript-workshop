//! "Trace it" tasks, submissions and export; typed overlay corrections export.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};

fn base() -> String {
    format!("/api/manuscripts/{MS}/explore")
}

async fn post_set(fx: &Fixture, body: Value) -> Reply {
    send(fx.agent(), Method::POST, &format!("{}/trace-sets", base()), &[("Authorization", &fx.bearer())], Some(body)).await
}

async fn submit(fx: &Fixture, body: Value) -> Reply {
    send(fx.browser(), Method::POST, &format!("{}/trace-submissions", base()), &[(LOGIN_HEADER, LOGIN)], Some(body)).await
}

fn set(ids: &[&str]) -> Value {
    let tasks: Vec<Value> = ids.iter().map(|i| json!({"id": i, "page": PAGE, "box": [100, 100, 300, 180], "hint": "a loop"})).collect();
    json!({"manuscript": MS, "set": "stroketrace-v2", "tasks": tasks})
}

#[tokio::test]
async fn set_becomes_tasks_and_replaces() {
    let fx = Fixture::new();
    let r = post_set(&fx, set(&["t1", "t2"])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["tasks"], json!(2));
    let tasks = browser_get(&fx, &format!("{}/tasks", base())).await.json();
    assert_eq!(tasks.as_array().unwrap().len(), 2);
    assert_eq!(tasks[0]["key"], json!("trace:stroketrace-v2:t1"));
    assert_eq!(tasks[0]["data"]["kind"], json!("trace"));
    assert_eq!(tasks[0]["data"]["trace"]["box"], json!([100.0, 100.0, 300.0, 180.0]));
    // Fractions of the 1000x777 page.
    assert!((tasks[0]["data"]["region"]["x"].as_f64().unwrap() - 0.1).abs() < 1e-9);
    // Re-posting replaces: t2 goes, t3 comes.
    let r = post_set(&fx, set(&["t1", "t3"])).await;
    assert_eq!((r.json()["tasks"].clone(), r.json()["removed"].clone()), (json!(2), json!(1)));
    let keys: Vec<String> = browser_get(&fx, &format!("{}/tasks", base())).await.json().as_array().unwrap().iter().map(|t| t["key"].as_str().unwrap().to_string()).collect();
    assert_eq!(keys, vec!["trace:stroketrace-v2:t1", "trace:stroketrace-v2:t3"]);
}

#[tokio::test]
async fn set_is_agents_only_and_validated() {
    let fx = Fixture::new();
    let r = send(fx.browser(), Method::POST, &format!("{}/trace-sets", base()), &[(LOGIN_HEADER, LOGIN)], Some(set(&["t1"]))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = send(fx.agent(), Method::POST, &format!("{}/trace-sets", base()), &[], Some(set(&["t1"]))).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    for bad in [
        json!({"set": "s", "tasks": []}),
        json!({"set": "a:b", "tasks": [{"id": "t", "page": PAGE, "box": [1, 1, 5, 5]}]}),
        json!({"set": "s", "tasks": [{"id": "t", "page": "nope", "box": [1, 1, 5, 5]}]}),
        json!({"set": "s", "tasks": [{"id": "t", "page": PAGE, "box": [1, 1, 5000, 5]}]}),
        json!({"set": "s", "tasks": [{"id": "t", "page": PAGE, "box": [9, 1, 5, 5]}]}),
        json!({"set": "s", "tasks": [{"id": "t", "page": PAGE, "box": [1, 1, 5, 5]}, {"id": "t", "page": PAGE, "box": [1, 1, 5, 5]}]}),
        json!({"manuscript": "other", "set": "s", "tasks": [{"id": "t", "page": PAGE, "box": [1, 1, 5, 5]}]}),
    ] {
        let r = post_set(&fx, bad.clone()).await;
        assert!(r.status == StatusCode::BAD_REQUEST || r.status == StatusCode::NOT_FOUND, "{bad} -> {}", r.status);
    }
    assert_eq!(browser_get(&fx, &format!("{}/tasks", base())).await.json().as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn submissions_are_kept_and_exported() {
    let fx = Fixture::new();
    post_set(&fx, set(&["t1"])).await;
    let task = "trace:stroketrace-v2:t1";
    let strokes = json!([{"pts": [[110.123, 120.0], [150.5, 130.25]], "direction_sure": true}, {"pts": [[200, 100]]}]);
    let r = submit(&fx, json!({"task": task, "strokes": strokes, "note": " odd loop ", "viewport": {"w": 390.4, "h": 800}})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    // A second tracing of the same task is a new record, not an overwrite.
    let r2 = submit(&fx, json!({"task": task, "strokes": [{"pts": [[1, 1], [2, 2]]}]})).await;
    assert_eq!(r2.status, StatusCode::OK);
    assert_ne!(r.json()["key"], r2.json()["key"]);
    let sk = submit(&fx, json!({"task": task, "skipped": true, "strokes": [], "note": "cannot see"})).await;
    assert_eq!(sk.status, StatusCode::OK);
    let list = browser_get(&fx, &format!("{}/trace-submissions?set=stroketrace-v2", base())).await.json();
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert!(list[0]["data"].get("strokes").is_none());
    assert_eq!(list[0]["user"], json!("alice"));
    // Rejections.
    assert_eq!(submit(&fx, json!({"task": "trace:none:x", "strokes": strokes})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(submit(&fx, json!({"task": task, "strokes": []})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(submit(&fx, json!({"task": task, "skipped": true, "strokes": strokes})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(submit(&fx, json!({"task": task, "strokes": [{"pts": [[5000, 1]]}]})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(submit(&fx, json!({"task": task, "strokes": [{"pts": []}]})).await.status, StatusCode::BAD_REQUEST);
    // Export.
    let ex = browser_get(&fx, &format!("{}/trace-export?set=stroketrace-v2", base())).await.json();
    assert_eq!(ex["set"], json!("stroketrace-v2"));
    assert_eq!(ex["tracer"], json!("workshop:alice"));
    let sn = ex["snippets"].as_array().unwrap();
    assert_eq!(sn.len(), 3);
    assert_eq!(sn[0]["id"], json!("t1"));
    assert_eq!(sn[0]["page"], json!(PAGE));
    assert_eq!(sn[0]["box"], json!([100.0, 100.0, 300.0, 180.0]));
    assert_eq!(sn[0]["strokes"][0], json!({"id": "s1", "pts": [[110.12, 120.0], [150.5, 130.25]], "direction_sure": true}));
    assert_eq!(sn[0]["strokes"][1]["id"], json!("s2"));
    assert_eq!(sn[0]["strokes"][1]["direction_sure"], json!(false));
    assert_eq!(sn[0]["junctions"], json!([]));
    assert_eq!(sn[0]["notes"], json!("odd loop"));
    assert!(sn[0]["submitted"].as_str().unwrap().ends_with('Z'));
    assert_eq!(sn[2]["skipped"], json!(true));
    // Re-posting the set keeps the submissions.
    post_set(&fx, set(&["t9"])).await;
    let ex = browser_get(&fx, &format!("{}/trace-export?set=stroketrace-v2", base())).await.json();
    assert_eq!(ex["snippets"].as_array().unwrap().len(), 3);
    assert_eq!(browser_get(&fx, &format!("{}/trace-export", base())).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn typed_corrections_export() {
    let fx = Fixture::new();
    let h = [(LOGIN_HEADER, LOGIN)];
    let region = json!({"image": SHA, "shape": {"type": "point", "x": 0.5, "y": 0.5}});
    // An old, untyped note and a new typed one.
    let old = json!({"kind": "note", "body": "overlay ink item s12 marked wrong\ncrosses a line", "tags": ["overlay-correction"], "region": region});
    assert_eq!(send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(old)).await.status, StatusCode::CREATED);
    let typed = json!({"kind": "note", "body": "overlay ink: missing loop", "tags": ["overlay-correction"], "region": region,
        "fields": {"kind": "missing-loop", "stroke": "s3", "x": 480.25, "y": 300.0, "layer": "ink", "layer_version": 4, "comment": "the loop on d"}});
    assert_eq!(send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(typed)).await.status, StatusCode::CREATED);
    let other = json!({"kind": "note", "body": "unrelated", "tags": ["x"]});
    send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(other)).await;
    let rows = browser_get(&fx, &format!("/api/manuscripts/{MS}/overlay-corrections")).await.json();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0]["kind"].clone(), rows[0]["stroke"].clone(), rows[0]["layer"].clone()), (json!("unspecified"), json!("s12"), json!("ink")));
    assert_eq!(rows[0]["comment"], json!("crosses a line"));
    assert_eq!((rows[0]["x"].clone(), rows[0]["y"].clone()), (json!(500.0), json!(388.5)));
    assert_eq!(rows[1]["kind"], json!("missing-loop"));
    assert_eq!((rows[1]["x"].clone(), rows[1]["y"].clone(), rows[1]["layer_version"].clone()), (json!(480.25), json!(300.0), json!(4.0)));
    assert_eq!((rows[1]["page"].clone(), rows[1]["user"].clone(), rows[1]["comment"].clone()), (json!(PAGE), json!("alice"), json!("the loop on d")));
    assert!(rows[1]["created"].is_i64());
}

#[tokio::test]
async fn seed_fixture_posts_cleanly() {
    let fx = Fixture::new();
    let seed: Value = serde_json::from_str(include_str!("fixtures/trace-set-seed.json")).unwrap();
    let r = post_set(&fx, seed).await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["tasks"], json!(2));
}

#[tokio::test]
async fn owned_ink_round_trips_and_is_optional() {
    let fx = Fixture::new();
    let owned = json!({"line": "L7", "strokes": [[110.0, 120.0, 3.0, 150.5, 130.25, 3.5], [200.0, 100.0, 2.0]]});
    let body = json!({"set": "s", "tasks": [
        {"id": "a", "page": PAGE, "box": [100, 100, 300, 180], "owned": owned},
        {"id": "b", "page": PAGE, "box": [100, 100, 300, 180]}]});
    assert_eq!(post_set(&fx, body).await.status, StatusCode::OK);
    let tasks = browser_get(&fx, &format!("{}/tasks", base())).await.json();
    assert_eq!(tasks[0]["data"]["trace"]["owned"], owned);
    assert!(tasks[1]["data"]["trace"].get("owned").is_none());
    // The same task still takes a tracing, and the export is unchanged in shape.
    let r = submit(&fx, json!({"task": "trace:s:a", "strokes": [{"pts": [[110, 120], [150, 130]]}]})).await;
    assert_eq!(r.status, StatusCode::OK);
    let ex = browser_get(&fx, &format!("{}/trace-export?set=s", base())).await.json();
    assert!(ex["snippets"][0].get("owned").is_none());
    for bad in [json!({"line": "", "strokes": []}), json!({"line": "L", "strokes": [[1, 2]]}), json!({"line": "L", "strokes": "x"}), json!({"strokes": [[1, 2, 3]]}), json!({"line": "L", "strokes": [[1, 2, "w"]]})] {
        let r = post_set(&fx, json!({"set": "s", "tasks": [{"id": "a", "page": PAGE, "box": [100, 100, 300, 180], "owned": bad}]})).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
    }
}
