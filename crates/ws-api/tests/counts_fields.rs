//! User-defined count fields, richer values, history, export and the assistant context.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

fn counts_uri() -> String {
    format!("/api/manuscripts/{MS}/pages/{PAGE}/counts")
}
async fn put(fx: &Fixture, uri: &str, body: Value) -> Reply {
    send(fx.browser(), Method::PUT, uri, &[(LOGIN_HEADER, LOGIN)], Some(body)).await
}
fn field_uri(id: &str) -> String {
    format!("/api/manuscripts/{MS}/count-fields/{id}")
}

#[tokio::test]
async fn fields_can_be_added_renamed_and_merged_from_the_ui() {
    let fx = Fixture::new();
    let r = put(&fx, &field_uri("root_stems"), json!({"name": "root stems", "group": ["Roots"], "kind": "number"})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    // It shows on every page, after the configured fields.
    let c = browser_get(&fx, &counts_uri()).await.json();
    let names: Vec<_> = c["fields"].as_array().unwrap().iter().map(|f| f["field"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["figures", "initials", "ornaments", "root_stems"]);
    assert_eq!(c["fields"][3]["group"], json!(["Roots"]));
    assert_eq!(c["fields"][0]["builtin"], json!(true));
    // A value can be recorded under it.
    assert_eq!(put(&fx, &counts_uri(), json!({"root_stems": 8})).await.status, StatusCode::OK);
    // Rename = a new version, same id.
    let r = put(&fx, &field_uri("root_stems"), json!({"name": "root stem count", "group": ["Roots"], "kind": "number"})).await;
    assert_eq!(r.json()["version"], json!(2));
    // Merge a duplicate field into it: its values fill in where the target has none.
    put(&fx, &field_uri("stems"), json!({"name": "stems", "kind": "number"})).await;
    put(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}/counts"), json!({"stems": 3})).await;
    put(&fx, &field_uri("root_stems"), json!({"name": "root stem count", "group": ["Roots"], "kind": "number"})).await;
    let r = put(&fx, &field_uri("stems"), json!({"name": "stems", "kind": "number", "merged_into": "root_stems"})).await;
    assert_eq!(r.status, StatusCode::OK);
    let c = browser_get(&fx, &counts_uri()).await.json();
    assert!(!c["fields"].as_array().unwrap().iter().any(|f| f["field"] == "stems"), "merged fields are hidden");
    let lib = browser_get(&fx, &format!("/api/manuscripts/{MS}/count-fields")).await.json();
    assert!(lib.as_array().unwrap().iter().any(|f| f["field"] == "stems" && f["merged_into"] == "root_stems"));
    // Bad definitions.
    for bad in [json!({"name": "", "kind": "number"}), json!({"name": "x", "kind": "colour"}), json!({"name": "x", "merged_into": "nope"})] {
        assert_eq!(put(&fx, &field_uri("x"), bad.clone()).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(put(&fx, &field_uri("Bad%20Id"), json!({"name": "x"})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(put(&fx, &counts_uri(), json!({"unknown": 1})).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn items_and_sequences_store_detail_and_total() {
    let fx = Fixture::new();
    put(&fx, &field_uri("leaves_per_vine"), json!({"name": "leaves per vine", "kind": "list"})).await;
    put(&fx, &field_uri("leaf_colours"), json!({"name": "leaf colours", "kind": "sequence", "legend": {"y": "yellow", "g": "green"}})).await;
    let r = put(&fx, &counts_uri(), json!({
        "leaves_per_vine": {"items": [{"label": "left vine", "value": 6}, {"value": 12}, {"value": 20}], "note": "f4v style"},
        "leaf_colours": {"sequence": ["y", "g", "y", "g"]}
    })).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let f = &r.json()["fields"];
    let lpv = f.as_array().unwrap().iter().find(|x| x["field"] == "leaves_per_vine").unwrap().clone();
    assert_eq!(lpv["value"], json!(38));
    assert_eq!(lpv["data"]["items"][0]["label"], json!("left vine"));
    let seq = f.as_array().unwrap().iter().find(|x| x["field"] == "leaf_colours").unwrap().clone();
    assert_eq!((seq["value"].clone(), seq["legend"]["y"].clone()), (json!(4), json!("yellow")));
    assert_eq!(put(&fx, &counts_uri(), json!({"leaf_colours": {"items": [], "sequence": ["y"]}})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(put(&fx, &counts_uri(), json!({"leaves_per_vine": {"items": [{"value": -2}]}})).await.status, StatusCode::BAD_REQUEST);
    // Rapid taps make history; the latest is shown, history keeps all rows.
    for v in [1, 2, 3] {
        put(&fx, &counts_uri(), json!({"figures": v})).await;
    }
    let h = browser_get(&fx, &format!("{}/history", counts_uri())).await.json();
    let figs: Vec<_> = h.as_array().unwrap().iter().filter(|r| r["field"] == "figures").map(|r| r["value"].clone()).collect();
    assert_eq!(figs, [json!(3), json!(2), json!(1)]);
    // Export: JSON carries details, notes and field info; CSV a guarded detail column.
    let x = browser_get(&fx, &format!("/api/manuscripts/{MS}/counts/export")).await.json();
    assert_eq!(x["pages"][0]["counts"]["leaves_per_vine"], json!(38));
    assert_eq!(x["pages"][0]["details"]["leaf_colours"]["sequence"], json!(["y", "g", "y", "g"]));
    assert_eq!(x["pages"][0]["notes"]["leaves_per_vine"], json!("f4v style"));
    assert_eq!(x["field_info"]["leaf_colours"]["kind"], json!("sequence"));
    assert_eq!(x["pages"][0]["missing"], json!(["initials", "ornaments"]), "progress counts configured fields only");
    let csv = browser_get(&fx, &format!("/api/manuscripts/{MS}/counts/export?format=csv")).await;
    let text = String::from_utf8(csv.body).unwrap();
    assert!(text.lines().next().unwrap().ends_with("leaf_colours_detail,leaves_per_vine_detail"), "{text}");
    assert!(text.contains("y g y g") && text.contains("left vine=6;12;20"), "{text}");
}

#[tokio::test]
async fn csv_detail_cells_are_formula_guarded() {
    let fx = Fixture::new();
    put(&fx, &field_uri("seq"), json!({"name": "seq", "kind": "sequence"})).await;
    put(&fx, &counts_uri(), json!({"seq": {"sequence": ["=cmd", "g"]}})).await;
    let csv = browser_get(&fx, &format!("/api/manuscripts/{MS}/counts/export?format=csv")).await;
    assert!(String::from_utf8(csv.body).unwrap().contains("'=cmd g"));
}

#[tokio::test]
async fn the_assistant_context_carries_counts_and_pinned_notes() {
    let mut fx = Fixture::new();
    let script = fx.dir.path().join("fake-chat");
    // Echo the context file back as the answer.
    std::fs::write(&script, "#!/usr/bin/env python3\nimport json,sys\nm=json.load(open(sys.argv[sys.argv.index('--messages')+1]))\nprint(json.dumps({'delta': m[-1]['content']}))\nprint(json.dumps({'done': True, 'looped': False}))\n").unwrap();
    let mut p = std::fs::metadata(&script).unwrap().permissions();
    p.set_mode(0o755);
    std::fs::set_permissions(&script, p).unwrap();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.assistant = Some(ws_api::AssistantConfig { command: vec![script.to_string_lossy().into_owned()], root: fx.dir.path().to_path_buf(), workdir: None, sources: vec![], label: None, author: None, args: Some(vec!["chat".into(), "--messages".into(), "{messages}".into(), "{grounded}".into()]), grounded_args: Some(vec!["--grounded".into()]) });
    fx.state.cfg = std::sync::Arc::new(cfg);

    put(&fx, &field_uri("leaf_colours"), json!({"name": "leaf colours", "group": ["Leaves"], "kind": "sequence", "legend": {"y": "yellow", "g": "green"}})).await;
    put(&fx, &counts_uri(), json!({"figures": {"value": 5, "note": "faint"}, "leaf_colours": {"sequence": ["y", "g", "y"]}})).await;
    let note = json!({"kind": "note", "body": "PINNED NOTE", "region": {"image": SHA, "shape": {"type": "point", "x": 0.1, "y": 0.1}},
                      "fields": {"hair": "covered", "items": ["ring", "cup"], "notes": ""}});
    send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(note)).await;

    let r = send(fx.browser(), Method::POST, "/api/chat/c-counts/messages", &[(LOGIN_HEADER, LOGIN)],
                 Some(json!({"text": "Check my counts", "page_id": format!("{MS}/{PAGE}"), "attach_page": true}))).await;
    assert_eq!(r.status, StatusCode::ACCEPTED);
    let mut answer = String::new();
    for _ in 0..100 {
        let msgs = browser_get(&fx, "/api/chat/c-counts").await.json();
        if let Some(a) = msgs.as_array().unwrap().get(1) {
            answer = a["content"].as_str().unwrap().to_string();
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    for needle in ["Hand counts on this page", "- figures: 5; note: faint", "Leaves > leaf colours: 3 (sequence of 3: y g y); legend g=green, y=yellow",
                   "[upper left, 10% across, 10% down]: PINNED NOTE (fields: hair: covered; items: ring, cup; notes: -)"] {
        assert!(answer.contains(needle), "missing {needle:?} in:\n{answer}");
    }
}
