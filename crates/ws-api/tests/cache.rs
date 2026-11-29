//! Pull-once caching: versioned immutable tile URLs, overlay ETags, the binary overlay form, gzip.
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::*;
use serde_json::json;
use tower::ServiceExt;

/// A request as the browser user; returns status, headers and body.
async fn fetch(fx: &Fixture, uri: &str, extra: &[(&str, &str)]) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().method(Method::GET).uri(uri).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN);
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let res = fx.browser().oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let body = axum::body::to_bytes(res.into_body(), 64 << 20).await.unwrap().to_vec();
    (status, headers, body)
}

/// Give the fixture page a real `info.json` and the `source.sha256` marker `ws tiles` writes.
fn make_current(fx: &Fixture) {
    let tiles = fx.library().join("manuscripts").join(MS).join("tiles").join(PAGE);
    let info = json!({"@context": "http://iiif.io/api/image/2/context.json", "@id": format!("/iiif/{MS}/{PAGE}"), "width": 1000, "height": 777,
        "profile": ["http://iiif.io/api/image/2/level0.json"], "tiles": [{"width": 512, "scaleFactors": [1, 2, 4]}], "sizes": []});
    std::fs::write(tiles.join("info.json"), info.to_string()).unwrap();
    std::fs::write(tiles.join("source.sha256"), SHA).unwrap();
}

#[tokio::test]
async fn versioned_tiles_are_immutable_and_follow_the_image() {
    let fx = Fixture::new();
    let page = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}")).await.json();
    assert!(page.get("tiles_versioned").is_none(), "no marker: no versioned URL");
    make_current(&fx);
    let page = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}")).await.json();
    let base = page["tiles_versioned"].as_str().unwrap().to_string();
    assert_eq!(base, format!("/tiles/{MS}/{PAGE}/{SHA}"));
    assert_eq!(page["tiles_url"], format!("/iiif/{MS}/{PAGE}"), "the old URL stays");

    let (s, h, body) = fetch(&fx, &format!("{base}/info.json"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));
    let info: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(info["@id"], base);
    assert_eq!(info["width"], 1000);

    let (s, h, body) = fetch(&fx, &format!("{base}/0,0,512,512/512,/0/default.jpg"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, TILE_BYTES);
    assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().contains("max-age=31536000"));

    for bad in [
        format!("/tiles/{MS}/{PAGE}/other/info.json"),
        format!("{base}/../info.json"),
        format!("{base}/0,0,512,512/512,/0/missing.jpg"),
        format!("{base}/9,9,9,9/9,/0/default.jpg"),
        format!("/tiles/{MS}/nope/{SHA}/info.json"),
    ] {
        assert_eq!(fetch(&fx, &bad, &[]).await.0, StatusCode::NOT_FOUND, "{bad}");
    }
    // Unauthenticated callers get nothing.
    let anon = fx.browser().oneshot(Request::get(format!("{base}/info.json")).header(header::HOST, DEFAULT_HOST).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);
}

fn ink(n: usize) -> serde_json::Value {
    let items: Vec<_> = (0..n).map(|i| json!({"id": format!("s{i}"), "class": if i % 2 == 0 { "text" } else { "other" }, "pts": [1, 2, 3, 50, 60, 4, 70, 80, 2], "info": {"conf": 0.5}})).collect();
    json!({"label": "Ink trace", "width": 100, "height": 100, "legend": "demo", "styles": {"text": "#d0302f"}, "items": items})
}

#[tokio::test]
async fn overlays_have_etags_and_a_merged_binary_form() {
    let fx = Fixture::new();
    let u = format!("/api/manuscripts/{MS}/pages/{PAGE}/overlays");
    assert_eq!(agent_put_status(&fx, &format!("{u}/ink"), ink(300)).await, StatusCode::OK);
    assert_eq!(agent_put_status(&fx, &format!("{u}/ink.part2"), ink(5)).await, StatusCode::OK);

    // the list counts items without decoding bodies
    let list = browser_get(&fx, &u).await.json();
    assert_eq!(list.as_array().unwrap().len(), 2);
    let base = list.as_array().unwrap().iter().find(|l| l["layer"] == "ink").unwrap();
    assert_eq!((base["items"].clone(), base["width"].clone(), base["label"].clone()), (json!(300), json!(100), json!("Ink trace")));

    // JSON record: ETag, then 304
    let (s, h, _) = fetch(&fx, &format!("{u}/ink"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    let etag = h[header::ETAG].to_str().unwrap().to_string();
    let (s, _, body) = fetch(&fx, &format!("{u}/ink"), &[("If-None-Match", &etag)]).await;
    assert_eq!((s, body.len()), (StatusCode::NOT_MODIFIED, 0));

    // binary: both parts merged
    let (s, h, body) = fetch(&fx, &format!("{u}/ink/bin"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "application/x-wsov");
    let g = ws_overlay::decode(&body).unwrap();
    assert_eq!(g.n_items(), 305);
    assert_eq!(g.meta.parts.len(), 2);
    assert_eq!(g.extra().unwrap().ids[300], "s0");
    let etag = h[header::ETAG].to_str().unwrap().to_string();
    assert_eq!(fetch(&fx, &format!("{u}/ink/bin"), &[("If-None-Match", &etag)]).await.0, StatusCode::NOT_MODIFIED);
    // a new part version changes the tag
    assert_eq!(agent_put_status(&fx, &format!("{u}/ink.part2"), ink(6)).await, StatusCode::OK);
    let (s, h, body) = fetch(&fx, &format!("{u}/ink/bin"), &[("If-None-Match", &etag)]).await;
    assert_eq!(s, StatusCode::OK);
    assert_ne!(h[header::ETAG].to_str().unwrap(), etag);
    assert_eq!(ws_overlay::decode(&body).unwrap().n_items(), 306);
    assert_eq!(fetch(&fx, &format!("{u}/none/bin"), &[]).await.0, StatusCode::NOT_FOUND);
    // geometry alone, then the ids and info on demand
    let (s, _, lean) = fetch(&fx, &format!("{u}/ink/bin?extra=0"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(lean.len() < body.len());
    assert_eq!(ws_overlay::decode(&lean).unwrap().n_items(), 306);
    let (s, _, extra) = fetch(&fx, &format!("{u}/ink/extra"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    let extra: serde_json::Value = serde_json::from_slice(&extra).unwrap();
    assert_eq!(extra["ids"].as_array().unwrap().len(), 306);

    // gzip when asked for
    let (s, h, body) = fetch(&fx, &format!("{u}/ink"), &[("Accept-Encoding", "gzip")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_ENCODING], "gzip");
    let mut text = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&body[..]), &mut text).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["items"].as_array().unwrap().len(), 300);
}

async fn agent_put_status(fx: &Fixture, uri: &str, body: serde_json::Value) -> StatusCode {
    send(fx.agent(), Method::PUT, uri, &[("Authorization", &fx.bearer())], Some(body)).await.status
}
