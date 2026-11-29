//! The page bundle (one request per page turn) and versioned thumbnails in the page list.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

fn bundle_uri() -> String {
    format!("/api/manuscripts/{MS}/pages/{PAGE}/bundle")
}

#[tokio::test]
async fn the_bundle_holds_every_part_of_a_page_turn() {
    let fx = Fixture::new();
    let note = send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(json!({"kind": "note", "body": "hello"}))).await;
    assert_eq!(note.status, StatusCode::CREATED, "{:?}", String::from_utf8_lossy(&note.body));
    let r = browser_get(&fx, &bundle_uri()).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let b = r.json();
    // Each part is what its own route returns.
    for (part, route) in [
        ("page", format!("/api/manuscripts/{MS}/pages/{PAGE}")),
        ("annotations", annotations_uri()),
        ("overlays", format!("/api/manuscripts/{MS}/pages/{PAGE}/overlays")),
        ("texts", format!("/api/manuscripts/{MS}/pages/{PAGE}/text")),
        ("counts", format!("/api/manuscripts/{MS}/pages/{PAGE}/counts")),
        ("tests", format!("/api/manuscripts/{MS}/pages/{PAGE}/tests")),
    ] {
        assert_eq!(b[part], browser_get(&fx, &route).await.json(), "{part}");
    }
    assert_eq!(b["annotations"][0]["body"], "hello");
    assert_eq!(b["page"]["page"], PAGE);
}

#[tokio::test]
async fn the_bundle_has_an_etag_that_changes_with_the_page() {
    let fx = Fixture::new();
    let res = fx.browser();
    let req = |etag: &str| {
        axum::http::Request::builder()
            .uri(bundle_uri())
            .header("host", DEFAULT_HOST)
            .header(LOGIN_HEADER, LOGIN)
            .header("if-none-match", etag)
            .body(axum::body::Body::empty())
            .unwrap()
    };
    let raw = tower::ServiceExt::oneshot(res.clone(), req("\"nothing\"")).await.unwrap();
    let etag = raw.headers().get("etag").expect("an etag").to_str().unwrap().to_string();
    assert_eq!(raw.headers().get("cache-control").unwrap(), "private, no-cache");
    let again = tower::ServiceExt::oneshot(res.clone(), req(&etag)).await.unwrap();
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    // A new note is a new bundle.
    send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(json!({"kind": "note", "body": "changed"}))).await;
    let after = tower::ServiceExt::oneshot(res, req(&etag)).await.unwrap();
    assert_eq!(after.status(), StatusCode::OK);
    assert_ne!(after.headers().get("etag").unwrap().to_str().unwrap(), etag);
}

#[tokio::test]
async fn parts_can_be_chosen_and_follow_features() {
    let mut fx = Fixture::new();
    let only = browser_get(&fx, &format!("{}?parts=annotations", bundle_uri())).await.json();
    assert!(only["annotations"].is_array() && only["page"].is_object());
    for part in ["overlays", "texts", "counts", "tests"] {
        assert!(only[part].is_null(), "{part} was not asked for");
    }
    assert_eq!(browser_get(&fx, &format!("{}?parts=secrets", bundle_uri())).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/nope/bundle")).await.status, StatusCode::NOT_FOUND);
    // No count fields and the tests view switched off: those parts are null.
    let mut cfg = (*fx.state.cfg).clone();
    cfg.counts.fields.clear();
    cfg.views.tests = Some(false);
    fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, fx.state.bus.clone());
    let b = browser_get(&fx, &bundle_uri()).await.json();
    assert!(b["counts"].is_null() && b["tests"].is_null() && b["annotations"].is_array());
}

/// Give the fixture page a real image and build its pyramid.
fn real_pyramid(fx: &Fixture) {
    let page = fx.state.store.get_page(MS, PAGE).unwrap().unwrap();
    let img = image::RgbImage::from_fn(page.image.width, page.image.height, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
    let src = fx.library().join(&page.image.rel_path);
    image::DynamicImage::ImageRgb8(img).save_with_format(&src, image::ImageFormat::Jpeg).unwrap();
    std::fs::remove_dir_all(fx.library().join("manuscripts").join(MS).join("tiles").join(PAGE)).unwrap();
    fx.state.tiles.ensure_original(&page, &format!("/iiif/{MS}/{PAGE}")).unwrap();
}

#[tokio::test]
async fn page_list_entries_carry_a_versioned_thumbnail() {
    let fx = Fixture::new();
    let before = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages")).await.json();
    assert!(before[0].get("thumb").is_none(), "no current pyramid, no thumb: {before}");
    assert_eq!(before[0]["page"], PAGE);
    let fx2 = fx;
    real_pyramid(&fx2);
    let list = browser_get(&fx2, &format!("/api/manuscripts/{MS}/pages")).await.json();
    let thumb = list[0]["thumb"].as_str().expect("a thumb").to_string();
    let version = ws_tiles::TileCache::original_version(&fx2.state.store.get_page(MS, PAGE).unwrap().unwrap());
    let prefix = format!("/tiles/{MS}/{PAGE}/{version}/full/");
    assert!(thumb.starts_with(&prefix) && thumb.ends_with(",/0/default.jpg"), "{thumb}");
    let r = browser_get(&fx2, &thumb).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.content_type, "image/jpeg");
    assert!(image::load_from_memory(&r.body).unwrap().width() <= 512);
}
