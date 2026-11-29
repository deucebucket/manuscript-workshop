//! Texts (preview, then import under a layer name) and discovery through the API.
mod common;

use axum::http::{Method, StatusCode};
use common::import::*;
use common::*;
use serde_json::{json, Value};
use std::sync::Arc;
use ws_discover::{Discover, DiscoverConfig, Hit, Http, Query, Source, SourceError};

const CSV: &str = "page,line,text\n1r,1,first line\n1r,2,second line\n9v,1,no such page\n";

fn texts_uri(tail: &str) -> String {
    format!("/api/manuscripts/{MS}/texts{tail}")
}

async fn post_text(fx: &Fixture, uri: &str, body: &str, agent: bool) -> Reply {
    let (router, who) = if agent { (fx.agent(), ("Authorization", fx.bearer())) } else { (fx.browser(), (LOGIN_HEADER, LOGIN.to_string())) };
    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(axum::http::header::HOST, DEFAULT_HOST)
        .header(axum::http::header::CONTENT_TYPE, "text/plain")
        .header(who.0, who.1)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    send_request(router, req).await
}

#[tokio::test]
async fn text_preview_then_import_round_trip() {
    let fx = Fixture::new();
    let p = post_text(&fx, &texts_uri("/preview?name=lines.csv"), CSV, false).await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&p.body));
    let p = p.json();
    assert_eq!(p["format"], "csv");
    assert_eq!(p["pages"], 2);
    assert_eq!(p["lines"], 3);
    assert_eq!(p["alignment"]["matches"], json!([[0, PAGE]]));
    assert_eq!(p["sample"][0]["sample"][0], "1: first line");
    assert!(p["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("match no manuscript page")), "{p}");
    let text_id = p["text_id"].as_str().unwrap().to_string();

    // A bad layer name is refused and the kept text survives.
    let bad = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": text_id, "layer": "not a name"}))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let ok = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": text_id, "layer": "draft"}))).await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&ok.body));
    assert_eq!(ok.json(), json!({"written": 1, "unchanged": 0}));
    let page = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}/text")).await.json();
    assert!(page.to_string().contains("second line"), "{page}");
    let rec = fx.state.store.get_record("text", MS, &format!("draft@{PAGE}")).unwrap();
    assert_eq!(rec.expect("text record").author.to_string(), "alice");

    // The same text again changes nothing; the first id is spent.
    let spent = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": text_id, "layer": "draft"}))).await;
    assert_eq!(spent.status, StatusCode::NOT_FOUND);
    let p2 = post_text(&fx, &texts_uri("/preview?format=csv"), CSV, false).await.json();
    let again = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": p2["text_id"], "layer": "draft"}))).await;
    assert_eq!(again.json(), json!({"written": 0, "unchanged": 1}));
}

#[tokio::test]
async fn text_routes_refuse_the_unusable() {
    let fx = Fixture::new();
    assert_eq!(post_text(&fx, &texts_uri("/preview"), "", false).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(post_text(&fx, &texts_uri("/preview?format=nope"), "a", false).await.status, StatusCode::BAD_REQUEST);
    let nowhere = post_text(&fx, "/api/manuscripts/missing/texts/preview", "1r\tx", false).await;
    assert_eq!(nowhere.status, StatusCode::NOT_FOUND);
    // Nothing in the text matches this manuscript: it previews with a warning but cannot be imported.
    let p = post_text(&fx, &texts_uri("/preview?format=csv"), "page,line,text\n77,1,x\n78,1,y\n", false).await.json();
    assert!(p["warnings"].to_string().contains("no page"), "{p}");
    let r = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": p["text_id"], "layer": "x"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // A text belongs to who previewed it, and to the manuscript it was previewed against.
    let q = post_text(&fx, &texts_uri("/preview?format=csv"), CSV, false).await.json();
    let theirs = agent_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": q["text_id"], "layer": "x"}))).await;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND);
    let wrong_ms = browser_json(&fx, Method::POST, "/api/manuscripts/other/texts", Some(json!({"text_id": q["text_id"], "layer": "x"}))).await;
    assert_eq!(wrong_ms.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn text_from_an_uploaded_table_and_from_the_agent_listener() {
    let fx = Fixture::new();
    let up = upload_raw(&fx, "t.csv", CSV.as_bytes().to_vec()).await.json();
    let uri = texts_uri("/preview");
    let p = browser_json(&fx, Method::POST, &uri, Some(json!({"upload_id": up["upload_id"]}))).await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&p.body));
    assert_eq!(p.json()["format"], "csv");
    let zip = upload_raw(&fx, "z.zip", zip_of(&["a.png"])).await.json();
    let no = browser_json(&fx, Method::POST, &uri, Some(json!({"upload_id": zip["upload_id"]}))).await;
    assert_eq!(no.status, StatusCode::BAD_REQUEST);

    // An agent may preview and import texts, as itself.
    let a = post_text(&fx, &format!("{uri}?format=csv"), CSV, true).await;
    assert_eq!(a.status, StatusCode::OK);
    let done = agent_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": a.json()["text_id"], "layer": "agent"}))).await;
    assert_eq!(done.status, StatusCode::OK);
    let rec = fx.state.store.get_record("text", MS, &format!("agent@{PAGE}")).unwrap().unwrap();
    assert_eq!(rec.author.to_string(), "agent:scribe");
}

const TWO_PAGES: &str = "first page line\nsecond line\n\x0cnext page line\n";

#[tokio::test]
async fn text_alignment_options_in_the_query_the_body_and_the_import() {
    let fx = Fixture::new();
    // Plain text without markers and a count that differs: nothing matches, and the preview offers
    // the alignment that would.
    let p = post_text(&fx, &texts_uri("/preview?format=plain"), TWO_PAGES, false).await.json();
    assert_eq!(p["alignment"]["matches"], json!([]));
    assert_eq!(p["suggestion"]["align"], "order");
    assert_eq!(p["suggestion"]["start"], PAGE);
    assert!(p["suggestion"]["message"].as_str().unwrap().contains("align by order starting at"), "{p}");

    // Taking it: the query carries `align` and `start`; the import uses what the preview used.
    let q = post_text(&fx, &texts_uri(&format!("/preview?format=plain&align=order&start={PAGE}")), TWO_PAGES, false).await.json();
    assert_eq!(q["alignment"]["matches"], json!([[0, PAGE]]), "{q}");
    assert_eq!(q["alignment"]["how"], "by order, starting at 1r");
    assert!(q["suggestion"].is_null());
    assert!(q["warnings"].to_string().contains("only 1 manuscript page"), "{q}");
    let ok = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": q["text_id"], "layer": "ordered"}))).await;
    assert_eq!(ok.json(), json!({"written": 1, "unchanged": 0}));

    // A bad option is a 400, not a silent default.
    let bad = post_text(&fx, &texts_uri("/preview?format=plain&align=sideways"), TWO_PAGES, false).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // The JSON body (an uploaded table) takes an inline map; the import may override it.
    let up = upload_raw(&fx, "t.csv", b"page,line,text\nunknown,1,mapped text\nother,1,spare\n".to_vec()).await.json();
    let m = browser_json(&fx, Method::POST, &texts_uri("/preview"), Some(json!({"upload_id": up["upload_id"], "map": {"unknown": PAGE}}))).await.json();
    assert_eq!(m["alignment"]["matches"], json!([[0, PAGE]]), "{m}");
    let up = upload_raw(&fx, "t.csv", b"page,line,text\nunknown,1,mapped again\nother,1,spare\n".to_vec()).await.json();
    let plain = browser_json(&fx, Method::POST, &texts_uri("/preview"), Some(json!({"upload_id": up["upload_id"]}))).await.json();
    assert_eq!(plain["alignment"]["matches"], json!([]));
    let r = browser_json(&fx, Method::POST, &texts_uri(""), Some(json!({"text_id": plain["text_id"], "layer": "late", "map": "unknown=1r"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let rec = fx.state.store.get_record("text", MS, &format!("late@{PAGE}")).unwrap().expect("record");
    assert!(rec.body.to_string().contains("mapped again"));
}

struct Stub {
    id: &'static str,
    answer: Result<Vec<Hit>, SourceError>,
}

#[async_trait::async_trait]
impl Source for Stub {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        "Stub catalogue"
    }
    async fn search(&self, q: &Query, _http: &Http) -> Result<Vec<Hit>, SourceError> {
        self.answer.clone().map(|mut hits| {
            for h in &mut hits {
                h.title = format!("{} ({})", h.title, q.text);
            }
            hits
        })
    }
}

fn hit(title: &str) -> Hit {
    Hit {
        source: "stub".into(),
        title: title.into(),
        institution: Some("Example library".into()),
        shelfmark: None,
        date: Some("1400".into()),
        licence: Some("Public domain".into()),
        thumbnail: None,
        manifest_url: "https://example.org/iiif/one/manifest.json".into(),
        landing_url: None,
    }
}

fn with_discover(fx: &mut Fixture) {
    let sources: Vec<Box<dyn Source>> = vec![
        Box::new(Stub { id: "stub", answer: Ok(vec![hit("A herbal")]) }),
        Box::new(Stub { id: "down", answer: Err(SourceError::Unavailable("HTTP 429".into())) }),
    ];
    let discover = Discover::with_sources(&DiscoverConfig::default(), Default::default(), sources, vec![]);
    let imp = ws_api::Importer::new(fx.state.importer.ctx().clone(), discover, inbox(fx), ws_api::ImportLimits { max_upload: 1 << 20, max_files: 10, max_inbox: 1 << 24 }, fx.state.bus.clone());
    fx.state.importer = Arc::new(imp);
}

#[tokio::test]
async fn discover_reports_each_source_separately() {
    let mut fx = Fixture::new();
    with_discover(&mut fx);
    let r = browser_get(&fx, "/api/discover?q=herbal").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let r = r.json();
    assert_eq!(r["available"], json!(["stub", "down"]));
    let by = |id: &str| r["sources"].as_array().unwrap().iter().find(|s| s["source"] == id).cloned().unwrap();
    assert_eq!(by("stub")["hits"][0]["title"], "A herbal (herbal)");
    assert_eq!(by("stub")["hits"][0]["manifest_url"], "https://example.org/iiif/one/manifest.json");
    assert_eq!(by("stub")["error"], Value::Null);
    assert_eq!(by("down")["error"]["kind"], "unavailable");
    assert_eq!(by("down")["hits"], json!([]));

    let only = browser_get(&fx, "/api/discover?q=herbal&source=down&page=2").await.json();
    assert_eq!(only["sources"].as_array().unwrap().len(), 1);
    assert_eq!(only["page"], 2);
    assert_eq!(browser_get(&fx, "/api/discover?q=").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(browser_get(&fx, "/api/discover").await.status, StatusCode::BAD_REQUEST);
    let agent = agent_json(&fx, Method::GET, "/api/discover?q=herbal", None).await;
    assert_eq!(agent.status, StatusCode::OK);
}

#[tokio::test]
async fn oversized_texts_are_refused_before_they_are_parsed() {
    let fx = Fixture::new();
    let max = ws_texts::MAX_INPUT_BYTES;
    // A raw body one byte over the cap never reaches the parser: 413, not a parse error.
    let r = post_text(&fx, &texts_uri("/preview?format=csv"), &"a".repeat(max + 1), false).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE, "{:?}", String::from_utf8_lossy(&r.body));
    // An uploaded table over the cap: refused from its size, 413.
    let mut big = b"page,line,text\n".to_vec();
    big.extend(std::iter::repeat_n(b'x', max));
    let up = upload_raw(&fx, "big.csv", big).await;
    assert_eq!(up.status, StatusCode::OK);
    let r = browser_json(&fx, Method::POST, &texts_uri("/preview"), Some(json!({"upload_id": up.json()["upload_id"]}))).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    // The JSON form is small by nature.
    let r = browser_json(&fx, Method::POST, &texts_uri("/preview"), Some(json!({"upload_id": "x".repeat(10_000)}))).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    // Another login cannot read someone else's upload as a text.
    let small = upload_raw(&fx, "t.csv", CSV.as_bytes().to_vec()).await.json();
    let r = as_other(&fx, Method::POST, &texts_uri("/preview"), Some(json!({"upload_id": small["upload_id"]}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}
