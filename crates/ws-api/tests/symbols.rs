//! Reference symbols: symbol sets, symbols, compositions, and the assistant context.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};

async fn agent_put(fx: &Fixture, uri: &str, body: Value) -> Reply {
    send(fx.agent(), Method::PUT, uri, &[("Authorization", &fx.bearer())], Some(body)).await
}
const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 20"><path d="M5 0V20"/></svg>"#;

#[tokio::test]
async fn sets_symbols_and_compositions() {
    let fx = Fixture::new();
    let base = format!("/api/manuscripts/{MS}/symbols");
    // A symbol needs its set first.
    assert_eq!(agent_put(&fx, &format!("{base}/parts/stem"), json!({"name": "stem", "svg": SVG})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(agent_put(&fx, &format!("{base}/parts"), json!({"name": "Glyph parts", "order": 2})).await.status, StatusCode::OK);
    let r = agent_put(&fx, &format!("{base}/parts/stem"), json!({"name": "stem", "svg": SVG, "anchors": [{"name": "top", "x": 0.5, "y": 0.0}], "tags": ["stroke"]})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    for bad in [json!({"name": "x", "svg": "<svg onload=\"x()\"/>"}), json!({"name": "x", "svg": "<p/>"}),
                json!({"name": "x", "svg": SVG, "anchors": [{"x": 2.0, "y": 0.0}]})] {
        assert_eq!(agent_put(&fx, &format!("{base}/parts/bad"), bad.clone()).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(agent_put(&fx, &format!("{base}/a:b"), json!({"name": "x"})).await.status, StatusCode::BAD_REQUEST);
    let r = agent_put(&fx, &format!("{base}/parts/hook"), json!({"name": "hook", "svg": SVG, "bbox": [2.0, 3.0, 8.0, 18.0]})).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(agent_put(&fx, &format!("{base}/parts/bad"), json!({"name": "x", "svg": SVG, "bbox": [5.0, 3.0, 1.0, 18.0]})).await.status, StatusCode::BAD_REQUEST);
    let sets = browser_get(&fx, &base).await.json();
    assert_eq!(sets[0]["items"][0]["bbox"], json!([2.0, 3.0, 8.0, 18.0]));
    assert_eq!((sets[0]["id"].clone(), sets[0]["items"][1]["id"].clone(), sets[0]["items"][1]["key"].clone()), (json!("parts"), json!("stem"), json!("parts:stem")));

    // Provenance is optional, must be an object within limits, and comes back unchanged.
    let prov = json!({"citation": "Briquet 1907 no. 1234", "url": "https://example.org/x", "date_start": 1375, "date_end": 1375,
                      "date_confidence": "high", "verified": true, "flags": ["f1"], "meaning": null});
    let r = agent_put(&fx, &format!("{base}/parts/dated"), json!({"name": "dated", "svg": SVG, "provenance": prov.clone()})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    for bad in [json!("x"), json!([1]), json!({"citation": "x".repeat(2001)}), json!({"flags": vec!["f"; 21]}), json!({"flags": "x"}),
                json!({"a": "y".repeat(1900), "b": "y".repeat(1900), "c": "y".repeat(1900), "d": "y".repeat(1900), "e": "y".repeat(1900),
                       "f": "y".repeat(1900), "g": "y".repeat(1900), "h": "y".repeat(1900), "i": "y".repeat(1900)})] {
        assert_eq!(agent_put(&fx, &format!("{base}/parts/badp"), json!({"name": "x", "svg": SVG, "provenance": bad.clone()})).await.status, StatusCode::BAD_REQUEST);
    }
    let sets = browser_get(&fx, &base).await.json();
    let dated = sets[0]["items"].as_array().unwrap().iter().find(|i| i["id"] == "dated").unwrap().clone();
    assert_eq!(dated["provenance"], prov);
    assert!(sets[0]["items"].as_array().unwrap().iter().find(|i| i["id"] == "stem").unwrap().get("provenance").is_none());

    // A set can be archived (kept, hidden by default); the flag comes back in the list and is optional.
    assert_eq!(agent_put(&fx, &format!("{base}/old"), json!({"name": "Old release", "archived": true})).await.status, StatusCode::OK);
    let sets = browser_get(&fx, &base).await.json();
    let old = sets.as_array().unwrap().iter().find(|s| s["id"] == "old").unwrap().clone();
    let parts = sets.as_array().unwrap().iter().find(|s| s["id"] == "parts").unwrap().clone();
    assert_eq!((old["archived"].clone(), parts.get("archived").is_none()), (json!(true), true));

    // A composition, compared with a crop of the page.
    let c = format!("/api/manuscripts/{MS}/compositions/try-1");
    let comp = json!({"name": "tall letter try", "notes": "two stems and a loop", "layers": [
        {"symbol": "parts:stem", "x": 10, "y": 20, "scale": 1.5, "rotation": 15, "flip_x": true, "opacity": 0.8, "color": "#aa3300"}],
        "crop": {"page": PAGE, "x": 0.1, "y": 0.1, "w": 0.2, "h": 0.1, "opacity": 0.5, "mode": "under"}});
    let r = send(fx.browser(), Method::PUT, &c, &[(LOGIN_HEADER, LOGIN)], Some(comp.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let mut bad = comp.clone();
    bad["layers"][0]["color"] = json!("red");
    assert_eq!(send(fx.browser(), Method::PUT, &c, &[(LOGIN_HEADER, LOGIN)], Some(bad)).await.status, StatusCode::BAD_REQUEST);
    let mut bad = comp.clone();
    bad["crop"]["page"] = json!("nope");
    assert_eq!(send(fx.browser(), Method::PUT, &c, &[(LOGIN_HEADER, LOGIN)], Some(bad)).await.status, StatusCode::NOT_FOUND);
    // An equation: stem + stem -> composition = crop.
    let e = format!("/api/manuscripts/{MS}/equations/eq-1");
    let eq = json!({"name": "two stems", "notes": "n", "left": [
        {"kind": "symbol", "ref": "parts:stem", "label": "stem", "set_name": "Glyph parts", "date": "c. 1520", "z": 2},
        {"kind": "symbol", "ref": "parts:stem", "rotation": 90, "flip_x": true},
        {"kind": "composition", "ref": "try-1", "opacity": 0.5}],
        "ops": ["+", "→"],
        "result": {"kind": "crop", "crop": {"page": PAGE, "x": 0.1, "y": 0.1, "w": 0.1, "h": 0.1}}, "overlay_opacity": 0.4});
    let r = send(fx.browser(), Method::PUT, &e, &[(LOGIN_HEADER, LOGIN)], Some(eq.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    for (path, bad) in [("/ops", json!(["+"])), ("/ops", json!(["+", "*"])), ("/left/0/kind", json!("word")), ("/left/0/ref", Value::Null),
                        ("/result/crop/page", json!("nope"))] {
        let mut b = eq.clone();
        *b.pointer_mut(path).unwrap() = bad.clone();
        let st = send(fx.browser(), Method::PUT, &e, &[(LOGIN_HEADER, LOGIN)], Some(b)).await.status;
        assert!(st == StatusCode::BAD_REQUEST || st == StatusCode::NOT_FOUND, "{path} {bad} -> {st}");
    }
    let eqs = send(fx.agent(), Method::GET, &format!("/api/manuscripts/{MS}/equations"), &[("Authorization", &fx.bearer())], None).await.json();
    assert_eq!((eqs[0]["key"].clone(), eqs[0]["data"]["ops"][1].clone()), (json!("eq-1"), json!("→")));
    assert_eq!((eqs[0]["data"]["left"][0]["label"].clone(), eqs[0]["data"]["left"][0]["set_name"].clone(), eqs[0]["data"]["left"][0]["z"].clone()),
               (json!("stem"), json!("Glyph parts"), json!(2)));
    let list = browser_get(&fx, &format!("/api/manuscripts/{MS}/compositions")).await.json();
    assert_eq!((list[0]["key"].clone(), list[0]["data"]["layers"][0]["flip_x"].clone()), (json!("try-1"), json!(true)));
}

/// The symbol list is built once per change, sent gzipped when the browser accepts it, and
/// revalidated with an ETag (304), so the 30 MB list is not downloaded again on every visit.
#[tokio::test]
async fn symbol_list_is_cached_gzipped_and_revalidated() {
    use axum::body::Body;
    use axum::http::{header, Request};
    use tower::ServiceExt;
    let fx = Fixture::new();
    let base = format!("/api/manuscripts/{MS}/symbols");
    assert_eq!(agent_put(&fx, &format!("{base}/parts"), json!({"name": "Glyph parts"})).await.status, StatusCode::OK);
    assert_eq!(agent_put(&fx, &format!("{base}/parts/stem"), json!({"name": "stem", "svg": SVG})).await.status, StatusCode::OK);
    let router = fx.browser();
    let fetch = |inm: Option<String>, gz: bool| {
        let router = router.clone();
        let base = base.clone();
        async move {
            let mut req = Request::builder().uri(&base).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN);
            if gz { req = req.header(header::ACCEPT_ENCODING, "gzip, deflate, br"); }
            if let Some(t) = inm { req = req.header(header::IF_NONE_MATCH, t); }
            let res = router.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
            let h = res.headers().clone();
            let body = axum::body::to_bytes(res.into_body(), 1 << 22).await.unwrap().to_vec();
            ((), h, body)
        }
    };
    // Plain request: JSON with an ETag and no-cache (always revalidate).
    let (_, h, plain) = fetch(None, false).await;
    let etag = h.get(header::ETAG).unwrap().to_str().unwrap().to_string();
    assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), "private, no-cache");
    assert!(h.get(header::CONTENT_ENCODING).is_none());
    let v: Value = serde_json::from_slice(&plain).unwrap();
    assert_eq!(v[0]["items"][0]["key"], json!("parts:stem"));
    // gzip when accepted: the same JSON.
    let (_, h, gz) = fetch(None, true).await;
    assert_eq!(h.get(header::CONTENT_ENCODING).unwrap(), "gzip");
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&gz[..]), &mut out).unwrap();
    assert_eq!(out, plain);
    // Revalidation with the current ETag: 304, no body.
    let req = Request::builder().uri(&base).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN)
        .header(header::IF_NONE_MATCH, &etag).body(Body::empty()).unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_MODIFIED);
    // A change to a symbol moves the ETag and the list.
    assert_eq!(agent_put(&fx, &format!("{base}/parts/hook"), json!({"name": "hook", "svg": SVG})).await.status, StatusCode::OK);
    let (_, h2, plain2) = fetch(Some(etag.clone()), false).await;
    assert_ne!(h2.get(header::ETAG).unwrap().to_str().unwrap(), etag);
    let v2: Value = serde_json::from_slice(&plain2).unwrap();
    assert_eq!(v2[0]["items"].as_array().unwrap().len(), 2);
    // A delete moves it too.
    let r = send(fx.agent(), Method::DELETE, &format!("{base}/parts/hook"), &[("Authorization", &fx.bearer())], None).await;
    assert!(r.status.is_success(), "{:?}", r.status);
    let (_, _, plain3) = fetch(None, false).await;
    let v3: Value = serde_json::from_slice(&plain3).unwrap();
    assert_eq!(v3[0]["items"].as_array().unwrap().len(), 1);
}
