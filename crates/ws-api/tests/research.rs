//! Findings, tests, text layers and fonts over HTTP.
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::*;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn agent_put(fx: &Fixture, uri: &str, body: Value) -> Reply {
    send(fx.agent(), Method::PUT, uri, &[("Authorization", &fx.bearer())], Some(body)).await
}

fn finding_uri(key: &str) -> String {
    format!("/api/manuscripts/{MS}/findings/{key}")
}

#[tokio::test]
async fn research_routes_need_credentials() {
    let fx = Fixture::new();
    for (method, u) in [
        (Method::GET, format!("/api/manuscripts/{MS}/findings")),
        (Method::PUT, finding_uri("k")),
        (Method::GET, format!("/api/manuscripts/{MS}/tests")),
        (Method::GET, format!("/api/manuscripts/{MS}/pages/{PAGE}/text")),
        (Method::GET, format!("/api/manuscripts/{MS}/font")),
    ] {
        assert_unauthorized(&send(fx.browser(), method.clone(), &u, &[], None).await);
        assert_unauthorized(&send(fx.agent(), method, &u, &[("Authorization", "Bearer wrong")], None).await);
    }
}

#[tokio::test]
async fn findings_are_idempotent_versioned_and_searchable() {
    let mut fx = Fixture::new();
    let body = json!({"page": null, "title": "Round 1", "body": "Openers are *unique*.", "source": "REPORT.md",
                      "tags": ["round"], "status": "supported", "round": "1"});
    let r = agent_put(&fx, &finding_uri("finding-1"), body.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!((r.json()["version"].clone(), r.json()["author"].clone()), (json!(1), json!("agent:scribe")));
    assert_eq!(fx.bus_rx.try_recv().unwrap().kind, "record.updated");
    // Same again: same version, no event.
    let r = agent_put(&fx, &finding_uri("finding-1"), body.clone()).await;
    assert_eq!(r.json()["version"], json!(1));
    assert!(fx.bus_rx.try_recv().is_err());
    // A page finding.
    let r = agent_put(&fx, &finding_uri("p"), json!({"page": PAGE, "title": "Plant count", "status": "info", "tags": ["plants"]})).await;
    assert_eq!(r.status, StatusCode::OK);
    let all = browser_get(&fx, &format!("/api/manuscripts/{MS}/findings")).await.json();
    assert_eq!(all.as_array().unwrap().len(), 2);
    let on_page = browser_get(&fx, &format!("/api/manuscripts/{MS}/findings?page={PAGE}")).await.json();
    assert_eq!(on_page[0]["key"], json!("p"));
    let book = browser_get(&fx, &format!("/api/manuscripts/{MS}/findings?scope=book")).await.json();
    assert_eq!(book[0]["key"], json!("finding-1"));
    let hit = browser_get(&fx, &format!("/api/manuscripts/{MS}/findings?q=UNIQUE")).await.json();
    assert_eq!(hit.as_array().unwrap().len(), 1);
    let tagged = browser_get(&fx, &format!("/api/manuscripts/{MS}/findings?tag=plants")).await.json();
    assert_eq!(tagged[0]["key"], json!("p"));
    // Update keeps the history.
    let mut b2 = body.clone();
    b2["status"] = json!("mixed");
    assert_eq!(agent_put(&fx, &finding_uri("finding-1"), b2).await.json()["version"], json!(2));
    let hist = browser_get(&fx, &format!("{}/history", finding_uri("finding-1"))).await.json();
    assert_eq!(hist.as_array().unwrap().len(), 2);
    // Delete hides it.
    let r = send(fx.agent(), Method::DELETE, &finding_uri("p"), &[("Authorization", &fx.bearer())], None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(browser_get(&fx, &format!("/api/manuscripts/{MS}/findings?page={PAGE}")).await.json().as_array().unwrap().is_empty());
}

#[tokio::test]
async fn bad_findings_are_refused() {
    let fx = Fixture::new();
    let ok = json!({"title": "t", "status": "info"});
    assert_eq!(agent_put(&fx, &finding_uri("bad%20key"), ok.clone()).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(agent_put(&fx, "/api/manuscripts/none/findings/k", ok.clone()).await.status, StatusCode::NOT_FOUND);
    assert_eq!(agent_put(&fx, &finding_uri("k"), json!({"page": "nope", "title": "t", "status": "info"})).await.status, StatusCode::NOT_FOUND);
    for bad in [json!({"title": "t", "status": "great"}), json!({"title": "", "status": "info"}), json!({"title": "t", "status": "info", "author": "x"})] {
        assert_eq!(agent_put(&fx, &finding_uri("k"), bad.clone()).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let region = json!({"image": "other", "shape": {"type": "point", "x": 0.5, "y": 0.5}});
    let r = agent_put(&fx, &finding_uri("k"), json!({"page": PAGE, "title": "t", "status": "info", "region": region})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "stale image");
    let r = agent_put(&fx, &finding_uri("k"), json!({"title": "t", "status": "info", "region": region})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "region without page");
}

#[tokio::test]
async fn tests_have_definitions_book_and_page_results() {
    let fx = Fixture::new();
    let t = format!("/api/manuscripts/{MS}/tests/test-21");
    let res = format!("{t}/results");
    // A result before its test is refused.
    assert_eq!(agent_put(&fx, &res, json!({"verdict": "pass"})).await.status, StatusCode::NOT_FOUND);
    let def = json!({"name": "Plant key", "round": "21", "explanation": "Counts parts.", "controls": "Shuffles.",
                     "rule": "z > 3", "source": "scripts21/REPORT.md", "order": 21, "tags": []});
    assert_eq!(agent_put(&fx, &t, def).await.status, StatusCode::OK);
    let book = json!({"page": null, "verdict": "fail", "summary": "No order.", "numbers": {"z": 1.2},
                      "chart": {"kind": "bar", "title": "z", "labels": ["sample", "control"], "values": [1.2, 5.0]}, "source": null});
    assert_eq!(agent_put(&fx, &res, book.clone()).await.status, StatusCode::OK);
    let page = json!({"page": PAGE, "verdict": "info", "summary": "3 leaves", "numbers": {"leaves": 3}});
    assert_eq!(agent_put(&fx, &res, page).await.status, StatusCode::OK);
    assert_eq!(agent_put(&fx, &res, json!({"page": "nope", "verdict": "info"})).await.status, StatusCode::NOT_FOUND);
    // A rerun with a new verdict is a new version, visible in the history.
    let mut rerun = book.clone();
    rerun["verdict"] = json!("mixed");
    agent_put(&fx, &res, rerun).await;

    let list = browser_get(&fx, &format!("/api/manuscripts/{MS}/tests")).await.json();
    assert_eq!(list[0]["key"], json!("test-21"));
    assert_eq!(list[0]["result"]["data"]["verdict"], json!("mixed"));
    assert_eq!(list[0]["pages_with_results"], json!(1));
    let detail = browser_get(&fx, &t).await.json();
    assert_eq!(detail["history"].as_array().unwrap().len(), 2);
    assert_eq!(detail["page_results"][0]["page"], json!(PAGE));
    let pt = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}/tests")).await.json();
    assert_eq!((pt[0]["name"].clone(), pt[0]["result"]["data"]["numbers"]["leaves"].clone()), (json!("Plant key"), json!(3.0)));
}

#[tokio::test]
async fn text_layers_per_page() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/pages/{PAGE}/text");
    let layer = json!({"label": "Diplomatic", "font": true, "lines": [{"n": "1", "text": "sample", "box": {"x": 0.1, "y": 0.1, "w": 0.5, "h": 0.05}}, {"n": "2", "text": "ykal", "box": null}]});
    assert_eq!(agent_put(&fx, &format!("{u}/diplomatic"), layer).await.status, StatusCode::OK);
    assert_eq!(agent_put(&fx, &format!("{u}/a@b"), json!({"label": "x", "lines": []})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(agent_put(&fx, &format!("{u}/bad"), json!({"label": "x", "lines": [{"n": "1", "text": "a", "box": {"x": 0.9, "y": 0, "w": 0.5, "h": 0.1}}]})).await.status, StatusCode::BAD_REQUEST);
    let sum = browser_get(&fx, &format!("/api/manuscripts/{MS}/text/summary")).await.json();
    assert_eq!(sum, json!([{"page": PAGE, "layer": "diplomatic", "label": "Diplomatic", "lines": 2, "boxed": 1}]));
    let got = browser_get(&fx, &u).await.json();
    assert_eq!((got[0]["layer"].clone(), got[0]["font"].clone(), got[0]["lines"][1]["text"].clone()), (json!("diplomatic"), json!(true), json!("ykal")));
}

#[tokio::test]
async fn overlay_layers_per_page() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/pages/{PAGE}/overlays");
    let body = json!({"label": "Ink trace", "width": 100, "height": 100, "legend": "demo", "styles": {"text": "#d0302f"},
        "items": [{"id": "s1", "class": "text", "pts": [1, 2, 3, 50, 60, 4], "info": {"line": "10", "conf": 0.5}},
                  {"id": "s2", "class": "other", "pts": [5, 5, 2, 9, 9, 2]}]});
    assert_unauthorized(&send(fx.browser(), Method::GET, &u, &[], None).await);
    let put_r = agent_put(&fx, &format!("{u}/ink"), body.clone()).await;
    assert_eq!(put_r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&put_r.body));
    assert_eq!((put_r.json()["version"].clone(), put_r.json()["items"].clone()), (json!(1), json!(2)));
    assert_eq!(agent_put(&fx, &format!("{u}/ink"), body.clone()).await.json()["version"], json!(1)); // identical: no new version
    assert_eq!(agent_put(&fx, &format!("{u}/a@b"), body.clone()).await.status, StatusCode::BAD_REQUEST);
    let mut off = body.clone();
    off["items"][0]["pts"] = json!([1, 2, 3, 500, 60, 4]);
    assert_eq!(agent_put(&fx, &format!("{u}/bad"), off).await.status, StatusCode::BAD_REQUEST);
    let mut extra = body.clone();
    extra["nope"] = json!(1);
    assert_eq!(agent_put(&fx, &format!("{u}/bad"), extra).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(agent_put(&fx, &format!("/api/manuscripts/{MS}/pages/nope/overlays/ink"), body.clone()).await.status, StatusCode::NOT_FOUND);
    // list: no items, but a count and the version
    let list = browser_get(&fx, &u).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!((list[0]["layer"].clone(), list[0]["label"].clone(), list[0]["items"].clone(), list[0]["version"].clone()),
               (json!("ink"), json!("Ink trace"), json!(2), json!(1)));
    // full body
    let full = browser_get(&fx, &format!("{u}/ink")).await.json();
    assert_eq!((full["items"][1]["id"].clone(), full["styles"]["text"].clone(), full["width"].clone()), (json!("s2"), json!("#d0302f"), json!(100)));
    assert_eq!(browser_get(&fx, &format!("{u}/none")).await.status, StatusCode::NOT_FOUND);
    // delete
    let del = send(fx.agent(), Method::DELETE, &format!("{u}/ink"), &[("Authorization", &fx.bearer())], None).await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    assert_eq!(browser_get(&fx, &u).await.json(), json!([]));
    assert_eq!(browser_get(&fx, &format!("{u}/ink")).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn fonts_upload_and_serve() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/font");
    assert_eq!(browser_get(&fx, &u).await.status, StatusCode::NOT_FOUND);
    let mut ttf = vec![0u8, 1, 0, 0];
    ttf.extend(std::iter::repeat_n(7u8, 300_000)); // over the JSON body cap, under the font cap
    let put = |bytes: Vec<u8>| {
        Request::builder().method(Method::PUT).uri(&u).header(header::HOST, DEFAULT_HOST)
            .header("Authorization", fx.bearer()).header(header::CONTENT_TYPE, "font/ttf").body(Body::from(bytes)).unwrap()
    };
    let r = send_request(fx.agent(), put(b"not a font".to_vec())).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = send_request(fx.agent(), put(ttf.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let r = browser_get(&fx, &u).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.content_type, "font/ttf");
    assert_eq!(r.body, ttf);
    assert_eq!(browser_get(&fx, &format!("{u}/info")).await.json()["data"]["media_type"], json!("font/ttf"));

    // Labelled default font and named variants: metadata comes with the record, variants are listed, files are served by name.
    let put_to = |uri: String, bytes: Vec<u8>| {
        Request::builder().method(Method::PUT).uri(uri).header(header::HOST, DEFAULT_HOST)
            .header("Authorization", fx.bearer()).header(header::CONTENT_TYPE, "font/ttf").body(Body::from(bytes)).unwrap()
    };
    let mut ttf2 = vec![0u8, 1, 0, 0];
    ttf2.extend(std::iter::repeat_n(9u8, 5000));
    let r = send_request(fx.agent(), put_to(format!("{u}?label=Workshop%20font%20v3%20(rc1)&family=SampleFont"), ttf.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let r = send_request(fx.agent(), put_to(format!("{u}?variant=hand_1&label=v3%20Hand%201&family=SampleFont-Hand1&hand=1&borrowed=%E2%82%AC%C3%A9"), ttf2.clone())).await;
    assert_eq!(r.status, StatusCode::OK);
    for bad in ["variant=a.b", "variant=x%20y", "label=%00x"] {
        assert_eq!(send_request(fx.agent(), put_to(format!("{u}?{bad}"), ttf2.clone())).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let info = browser_get(&fx, &format!("{u}/info")).await.json();
    assert_eq!((info["data"]["label"].clone(), info["data"]["family"].clone()), (json!("Workshop font v3 (rc1)"), json!("SampleFont")));
    let vars = browser_get(&fx, &format!("{u}/variants")).await.json();
    assert_eq!((vars.as_array().unwrap().len(), vars[0]["variant"].clone(), vars[1]["variant"].clone(), vars[1]["hand"].clone()), (2, json!("default"), json!("hand_1"), json!("1")));
    assert_eq!(vars[1]["borrowed"], json!("\u{20ac}\u{e9}"));
    let r = browser_get(&fx, &format!("{u}?variant=hand_1")).await;
    assert_eq!(r.body, ttf2);
    assert_eq!(browser_get(&fx, &format!("{u}?variant=nope")).await.status, StatusCode::NOT_FOUND);
    // the default font is untouched by the variant
    assert_eq!(browser_get(&fx, &u).await.body, ttf);
    // a URL that names the hash can be cached for good; the bare URL always revalidates
    let sha = vars[0]["sha256"].as_str().unwrap().to_string();
    let cc = |uri: String| {
        let req = Request::builder().method(Method::GET).uri(uri).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN).body(Body::empty()).unwrap();
        async { fx.browser().oneshot(req).await.unwrap().headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string() }
    };
    assert!(cc(format!("{u}?v={}", &sha[..8])).await.contains("immutable"));
    assert_eq!(cc(u.clone()).await, "private, no-cache");
}

#[tokio::test]
async fn tag_palette_is_manuscript_data() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/presets");
    assert_eq!(browser_get(&fx, &u).await.json(), json!({"groups": [], "templates": [], "version": 0}));
    let pal = json!({"groups": [{"name": "Items", "tags": ["items: ring", "items: cup"]}]});
    let r = send(fx.browser(), Method::PUT, &u, &[(LOGIN_HEADER, LOGIN)], Some(pal.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let got = browser_get(&fx, &u).await.json();
    assert_eq!((got["groups"].clone(), got["version"].clone(), got["author"].clone()), (pal["groups"].clone(), json!(1), json!("reader")));
    for bad in [json!({"groups": [{"name": "", "tags": []}]}), json!({"groups": [{"name": "x", "tags": [" "]}]}), json!({"groups": [], "x": 1})] {
        assert_eq!(send(fx.browser(), Method::PUT, &u, &[(LOGIN_HEADER, LOGIN)], Some(bad.clone())).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_unauthorized(&send(fx.browser(), Method::GET, &u, &[], None).await);
}

#[tokio::test]
async fn templates_ask_for_fields_and_notes_carry_them() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/presets");
    let woman = json!({"name": "Woman", "tag": "woman", "fields": [
        {"key": "in_water", "label": "In water", "type": "choice", "options": ["yes", "no", "unclear"]},
        {"key": "items", "label": "Items", "type": "multi", "options": ["cross", "ring"]},
        {"key": "holding", "label": "Holding", "type": "text"}]});
    // Agents define templates through the agent API too.
    let r = send(fx.agent(), Method::PUT, &u, &[("Authorization", &fx.bearer())], Some(json!({"groups": [], "templates": [woman]}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(browser_get(&fx, &u).await.json()["templates"][0]["fields"][1]["type"], json!("multi"));
    for bad in [
        json!({"name": "W", "tag": "w", "fields": []}),
        json!({"name": "W", "tag": "w", "fields": [{"key": "a", "label": "A", "type": "choice", "options": []}]}),
        json!({"name": "W", "tag": "w", "fields": [{"key": "a", "label": "A", "type": "colour"}]}),
        json!({"name": "W", "tag": "w", "fields": [{"key": "a", "label": "A", "type": "text"}, {"key": "a", "label": "B", "type": "text"}]}),
    ] {
        let r = send(fx.browser(), Method::PUT, &u, &[(LOGIN_HEADER, LOGIN)], Some(json!({"groups": [], "templates": [bad.clone()]}))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    // A note placed from the template stores its fields; blanks may stay blank.
    let fields = json!({"in_water": "yes", "items": ["ring"], "holding": ""});
    let note = json!({"kind": "note", "body": "woman", "fields": fields,
                      "region": {"image": SHA, "shape": {"type": "point", "x": 0.2, "y": 0.3}}});
    let r = send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(note)).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let id = r.json()["id"].as_i64().unwrap();
    assert_eq!(r.json()["fields"], fields);
    let r = send(fx.browser(), Method::PATCH, &format!("/api/annotations/{id}"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"fields": {"in_water": "no"}}))).await;
    assert_eq!(r.json()["fields"], json!({"in_water": "no"}));
    let bad = send(fx.browser(), Method::PATCH, &format!("/api/annotations/{id}"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"fields": [1]}))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    // Export: JSON and CSV (one column per field key).
    let x = browser_get(&fx, &format!("/api/manuscripts/{MS}/notes/export")).await.json();
    assert_eq!((x["notes"][0]["x"].clone(), x["notes"][0]["fields"]["in_water"].clone()), (json!(0.2), json!("no")));
    let csv = browser_get(&fx, &format!("/api/manuscripts/{MS}/notes/export?format=csv")).await;
    let text = String::from_utf8(csv.body).unwrap();
    assert!(text.starts_with("id,page,author,kind,body,x,y,tags,parent,created_ms,field:in_water"), "{text}");
    assert!(text.contains(",no\r\n"), "{text}");
}
