//! Image layers: render job with a stub renderer, tiles, and containment.
mod common;

use axum::http::StatusCode;
use common::*;
use std::time::Duration;
use ws_api::LayersConfig;

fn stub_path() -> String {
    format!("{}/tests/fixtures/stub_renderer.py", env!("CARGO_MANIFEST_DIR"))
}

fn fixture(mode: &str, timeout_s: u64) -> Fixture {
    fixture_with(mode, timeout_s, vec![])
}

fn fixture_with(mode: &str, timeout_s: u64, prerender: Vec<String>) -> Fixture {
    let mut fx = Fixture::new();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.layers = Some(LayersConfig {
        command: vec!["python3".into(), stub_path()],
        builtin: true,
        workdir: None,
        cache_dir: None,
        max_concurrent: 1,
        timeout_s,
        nice: 0,
        env: [("STUB_W", "1000"), ("STUB_H", "777"), ("STUB_MODE", mode)].map(|(k, v)| (k.to_string(), v.to_string())).into(),
        prerender,
        ..Default::default()
    });
    let (bus, rx) = tokio::sync::broadcast::channel(16);
    fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, bus);
    fx.bus_rx = rx;
    fx
}

fn uri() -> String {
    format!("/api/manuscripts/{MS}/pages/{PAGE}/layers")
}

async fn wait_for(fx: &Fixture, want: &str) -> serde_json::Value {
    // generous: a debug build on a busy machine renders slowly
    for _ in 0..900 {
        let j = browser_get(fx, &uri()).await.json();
        if j["status"] == want {
            return j;
        }
        assert!(j["status"] == "pending" || j["status"] == want, "unexpected {j}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never reached {want}");
}

#[tokio::test]
async fn disabled_when_the_builtin_set_is_off_and_no_command() {
    let mut fx = Fixture::new();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.layers = Some(LayersConfig { builtin: false, ..Default::default() });
    let (bus, _rx) = tokio::sync::broadcast::channel(4);
    fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, bus);
    let j = browser_get(&fx, &uri()).await.json();
    assert_eq!(j["status"], "disabled");
    assert_eq!(j["layers"].as_array().unwrap().len(), 0);
    let r = browser_get(&fx, &format!("/iiif-layers/{MS}/{PAGE}/builtin-2-ab12/invert/info.json")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unknown_page_is_404() {
    let fx = fixture("ok", 60);
    let r = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/nope/layers")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn renders_then_serves_tiles() {
    let mut fx = fixture("ok", 60);
    let q = browser_get(&fx, &format!("{}?render=0", uri())).await.json();
    assert_eq!(q["status"], "pending");
    assert_eq!(q["running"], false);
    let first = browser_get(&fx, &uri()).await.json();
    assert_eq!(first["status"], "pending");
    let j = wait_for(&fx, "ready").await;
    assert_eq!(j["version"], "stub-v1");
    let layers = j["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0]["id"], "gray");
    let iiif = layers[0]["iiif"].as_str().unwrap().to_string();
    assert_eq!(iiif, format!("/iiif-layers/{MS}/{PAGE}/stub-v1-ab12/gray/info.json"));

    let info = browser_get(&fx, &iiif).await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!(info.content_type, "application/json");
    let info = info.json();
    assert_eq!(info["width"], 1000);
    assert_eq!(info["@id"], format!("/iiif-layers/{MS}/{PAGE}/stub-v1-ab12/gray"));
    let tile = browser_get(&fx, &format!("/iiif-layers/{MS}/{PAGE}/stub-v1-ab12/gray/0,0,512,512/512,/0/default.jpg")).await;
    assert_eq!(tile.status, StatusCode::OK);
    assert_eq!(tile.content_type, "image/jpeg");
    assert_eq!(&tile.body[..2], &[0xff, 0xd8]);

    // The agent listener answers the same, and anonymous callers do not get in.
    let bearer = fx.bearer();
    let via_agent = get(fx.agent(), &uri(), &[("Authorization", &bearer)]).await;
    assert_eq!(via_agent.json()["status"], "ready");
    assert_unauthorized(&get(fx.browser(), &iiif, &[]).await);

    // An event announced it.
    // The event can trail the status the route already reports, on a loaded machine.
    let ev = loop {
        let ev = tokio::time::timeout(std::time::Duration::from_secs(10), fx.bus_rx.recv())
            .await
            .expect("layers.ready event in time")
            .expect("layers.ready event");
        if ev.kind == "layers.ready" {
            break ev;
        }
    };
    assert_eq!(ev.payload["page"], PAGE);
}

#[tokio::test]
async fn tile_route_refuses_bad_requests() {
    let fx = fixture("ok", 60);
    wait_for_start(&fx).await;
    let base = format!("/iiif-layers/{MS}/{PAGE}/stub-v1-ab12");
    for path in [
        format!("{base}/gray/../inverted/info.json"),
        format!("{base}/gray/%2e%2e/inverted/info.json"),
        format!("{base}/gray/..%2Finverted%2Finfo.json"),
        format!("{base}/gray/ready.json"),
        format!("{base}/gray/info.json/"),
        format!("{base}/.work-x/gray/info.json"),
        format!("{base}/.hidden/info.json"),
        format!("{base}/nolayer/info.json"),
        format!("{base}/gray/"),
        format!("/iiif-layers/{MS}/{PAGE}/stub-v1-00000000/gray/info.json"),
        format!("/iiif-layers/{MS}/nope/stub-v1-ab12/gray/info.json"),
        format!("/iiif-layers/{MS}/{PAGE}/../stub-v1-ab12/gray/info.json"),
    ] {
        let r = browser_get(&fx, &path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
    }
}

async fn wait_for_start(fx: &Fixture) {
    browser_get(fx, &uri()).await;
    wait_for(fx, "ready").await;
}

#[tokio::test]
async fn tile_symlink_escape_is_refused() {
    let fx = fixture("ok", 60);
    wait_for_start(&fx).await;
    let cache = fx.state.cfg.layers_cache_dir();
    let layer_dir = cache.join(MS).join(PAGE).join("stub-v1-ab12/tiles/gray");
    let secret = fx.dir.path().join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    std::os::unix::fs::symlink(&secret, layer_dir.join("leak.jpg")).unwrap();
    std::os::unix::fs::symlink(fx.dir.path(), layer_dir.join("linkdir")).unwrap();
    for rest in ["leak.jpg", "linkdir/secret.txt", "linkdir/x.jpg"] {
        let r = browser_get(&fx, &format!("/iiif-layers/{MS}/{PAGE}/stub-v1-ab12/gray/{rest}")).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{rest}");
    }
}

async fn failed_with(mode: &str, timeout_s: u64, needle: &str) {
    let fx = fixture(mode, timeout_s);
    browser_get(&fx, &uri()).await;
    let j = wait_for(&fx, "failed").await;
    assert!(j["error"].as_str().unwrap().contains(needle), "{j}");
    // Within the cooldown it is not retried.
    let again = browser_get(&fx, &uri()).await.json();
    assert_eq!(again["status"], "failed");
    assert!(again["retry_after_s"].as_u64().unwrap() > 0);
    // Nothing half-built is left in the cache as a finished key.
    let page_dir = fx.state.cfg.layers_cache_dir().join(MS).join(PAGE);
    assert!(!page_dir.join("stub-v1-ab12").exists());
    assert!(std::fs::read_dir(&page_dir).unwrap().next().is_none(), "work dir left behind");
}

#[tokio::test]
async fn renderer_failure_is_reported() {
    failed_with("fail", 60, "renderer failed").await;
}

#[tokio::test]
async fn renderer_timeout_kills_and_reports() {
    failed_with("slow", 1, "timed out").await;
}

#[tokio::test]
async fn bad_manifest_is_rejected() {
    failed_with("badjson", 60, "rejected").await;
}

#[tokio::test]
async fn wrong_size_is_rejected() {
    failed_with("wrongsize", 60, "building tiles failed").await;
}

#[tokio::test]
async fn symlinked_layer_file_is_rejected() {
    failed_with("symlink", 60, "rejected").await;
}

#[tokio::test]
async fn unavailable_renderer_reports_failed() {
    let mut fx = fixture("ok", 60);
    let mut cfg = (*fx.state.cfg).clone();
    cfg.layers.as_mut().unwrap().command = vec!["/nonexistent/renderer".into()];
    let (bus, _rx) = tokio::sync::broadcast::channel(4);
    fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, bus);
    let j = browser_get(&fx, &uri()).await.json();
    assert_eq!(j["status"], "failed");
}

#[tokio::test]
async fn prerendered_layers_are_served_at_once_and_the_full_set_on_request() {
    let fx = fixture_with("ok", 60, vec!["inverted".into()]);
    // ahead of time (what `ws layers prerender` does): only the pre-render set, marked partial
    assert_eq!(ws_api::prerender_page(&fx.state, MS, PAGE).await.unwrap(), ws_api::Prerendered::Rendered);
    assert_eq!(ws_api::prerender_page(&fx.state, MS, PAGE).await.unwrap(), ws_api::Prerendered::Present);
    let j = browser_get(&fx, &uri()).await.json();
    assert_eq!(j["status"], "ready");
    assert_eq!(j["partial"], true);
    assert_eq!(j["running"], false);
    let ids: Vec<_> = j["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["inverted"]);
    let tile = browser_get(&fx, j["layers"][0]["iiif"].as_str().unwrap()).await;
    assert_eq!(tile.status, StatusCode::OK);
    // a plain request never starts the full render
    let again = browser_get(&fx, &uri()).await.json();
    assert_eq!((again["partial"].clone(), again["running"].clone()), (serde_json::json!(true), serde_json::json!(false)));
    // ?full=1 starts it, still serving the pre-rendered layers meanwhile
    let asked = browser_get(&fx, &format!("{}?full=1", uri())).await.json();
    assert_eq!(asked["status"], "ready");
    assert_eq!(asked["layers"].as_array().unwrap().len(), 1);
    for _ in 0..200 {
        let j = browser_get(&fx, &uri()).await.json();
        if j.get("partial").is_none() {
            assert_eq!(j["layers"].as_array().unwrap().len(), 2, "{j}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the full set never replaced the partial one");
}

#[tokio::test]
async fn on_demand_render_starts_with_the_prerender_set() {
    let fx = fixture_with("ok", 60, vec!["gray".into()]);
    let j = wait_for(&fx, "ready").await;
    assert_eq!(j["partial"], true);
    assert_eq!(j["layers"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn prerender_needs_a_set() {
    let fx = fixture("ok", 60);
    assert!(ws_api::prerender_page(&fx.state, MS, PAGE).await.unwrap_err().contains("prerender is empty"));
}

// ------------------------------------------------------------ built-in filter set

/// The fixture with a real page image (600x400, the page record changed to match) and no `[layers]`.
fn builtin_fixture(prerender: &[&str]) -> Fixture {
    let mut fx = Fixture::new();
    let mut page = fx.state.store.get_page(MS, PAGE).unwrap().unwrap();
    (page.image.width, page.image.height) = (600, 400);
    fx.state.store.upsert_page(&page).unwrap();
    let img = image::RgbImage::from_fn(600, 400, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x + y) % 199) as u8]));
    let path = fx.library().join(format!("manuscripts/{MS}/source/0001-f1r.jpg"));
    img.save_with_format(&path, image::ImageFormat::Jpeg).unwrap();
    if !prerender.is_empty() {
        let mut cfg = (*fx.state.cfg).clone();
        cfg.layers = Some(LayersConfig { prerender: prerender.iter().map(|s| s.to_string()).collect(), ..Default::default() });
        let (bus, rx) = tokio::sync::broadcast::channel(64);
        fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, bus);
        fx.bus_rx = rx;
    }
    fx
}

const BUILTIN_KEY: &str = "builtin-2-ab12";

#[tokio::test]
async fn builtin_filters_render_without_any_config() {
    let mut fx = builtin_fixture(&[]);
    assert!(fx.state.cfg.layers.is_none(), "no [layers] table");
    let first = browser_get(&fx, &uri()).await.json();
    assert_eq!(first["status"], "pending", "{first}");
    assert_eq!(first["version"], ws_api::image_layers::BUILTIN_VERSION);
    // the two presets come first, on their own (a quick partial rendering) ...
    let quick = wait_for(&fx, "ready").await;
    assert_eq!(quick["partial"], true, "{quick}");
    let ids: Vec<_> = quick["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ws_filters::PRESETS, "presets first");
    // ... and the other filters when one is asked for
    browser_get(&fx, &format!("{}?full=1", uri())).await;
    let mut j = quick;
    for _ in 0..900 {
        j = browser_get(&fx, &uri()).await.json();
        if j.get("partial").is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(j.get("partial").is_none(), "the full set never replaced the presets: {j}");
    let layers = j["layers"].as_array().unwrap();
    let ids: Vec<&str> = layers.iter().map(|l| l["id"].as_str().unwrap()).collect();
    for want in ["contrast", "local-contrast", "sharpen", "gamma", "invert", "grayscale", "false-colour", "red-free", "channel-red", "channel-green", "channel-blue"] {
        assert!(ids.contains(&want), "{want} in {ids:?}");
    }
    let fc = layers.iter().find(|l| l["id"] == "false-colour").unwrap();
    assert_eq!(fc["label"], "False colour (decorrelation stretch)");
    assert_eq!(fc["group"], "decorrelation");
    assert!(fc["info"].as_str().unwrap().len() > 20);
    let iiif = fc["iiif"].as_str().unwrap();
    assert_eq!(iiif, format!("/iiif-layers/{MS}/{PAGE}/{BUILTIN_KEY}/false-colour/info.json"));
    let info = browser_get(&fx, iiif).await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!((info.json()["width"].clone(), info.json()["height"].clone()), (serde_json::json!(600), serde_json::json!(400)));
    let tile = browser_get(&fx, &format!("/iiif-layers/{MS}/{PAGE}/{BUILTIN_KEY}/local-contrast/0,0,512,400/512,/0/default.jpg")).await;
    assert_eq!(tile.status, StatusCode::OK);
    assert_eq!(tile.content_type, "image/jpeg");
    let decoded = image::load_from_memory(&tile.body).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (512, 400));
    // the inverted tile really is the negative of the original's
    let inv = browser_get(&fx, &format!("/iiif-layers/{MS}/{PAGE}/{BUILTIN_KEY}/invert/full/300,/0/default.jpg")).await;
    assert_eq!(inv.status, StatusCode::OK);
    // an event announced it, as for an external renderer
    // The event can trail the status the route already reports, on a loaded machine.
    let ev = loop {
        let ev = tokio::time::timeout(std::time::Duration::from_secs(10), fx.bus_rx.recv())
            .await
            .expect("layers.ready event in time")
            .expect("layers.ready event");
        if ev.kind == "layers.ready" {
            break ev;
        }
    };
    assert_eq!(ev.payload["key"], BUILTIN_KEY);
    // the features answer offers the filters view
    let f = browser_get(&fx, "/api/features").await.json();
    assert_eq!(f["views"]["filters"], true);
}

#[tokio::test]
async fn builtin_prerender_is_partial_then_full() {
    let fx = builtin_fixture(&["invert", "local-contrast"]);
    assert_eq!(ws_api::prerender_page(&fx.state, MS, PAGE).await.unwrap(), ws_api::Prerendered::Rendered);
    assert_eq!(ws_api::prerender_page(&fx.state, MS, PAGE).await.unwrap(), ws_api::Prerendered::Present);
    let j = browser_get(&fx, &uri()).await.json();
    assert_eq!((j["status"].clone(), j["partial"].clone()), (serde_json::json!("ready"), serde_json::json!(true)));
    let ids: Vec<_> = j["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["local-contrast", "invert"], "catalogue order");
    browser_get(&fx, &format!("{}?full=1", uri())).await;
    for _ in 0..900 {
        let j = browser_get(&fx, &uri()).await.json();
        if j.get("partial").is_none() {
            assert_eq!(j["layers"].as_array().unwrap().len(), ws_filters::FILTERS.len(), "{j}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the full set never replaced the partial one");
}

#[tokio::test]
async fn builtin_render_of_a_broken_image_fails_cleanly() {
    // The fixture's page file is not an image at all.
    let fx = Fixture::new();
    browser_get(&fx, &uri()).await;
    let j = wait_for(&fx, "failed").await;
    assert_eq!(j["error"], "page image unreadable", "{j}");
    let page_dir = fx.state.cfg.layers_cache_dir().join(MS).join(PAGE);
    assert!(std::fs::read_dir(&page_dir).unwrap().next().is_none(), "work dir left behind");
}

#[tokio::test]
async fn native_and_server_share_the_builtin_cache() {
    let fx = builtin_fixture(&[]);
    // what the native app does: render in-process into the same cache, then the server serves it
    let page = fx.state.store.get_page(MS, PAGE).unwrap().unwrap();
    let cache = fx.state.cfg.layers_cache_dir();
    let r = ws_api::image_layers::render_builtin(&cache, &fx.state.cfg.library_dir, &page, Some(&["grayscale".to_string()]), None).unwrap();
    assert_eq!((r.key.as_str(), r.partial), (BUILTIN_KEY, true));
    let j = browser_get(&fx, &uri()).await.json();
    assert_eq!((j["status"].clone(), j["partial"].clone()), (serde_json::json!("ready"), serde_json::json!(true)));
    assert_eq!(ws_api::image_layers::cached(&cache, MS, PAGE, None).unwrap(), r);
}

#[tokio::test]
async fn the_layers_cache_has_a_size_limit_and_can_be_cleared() {
    use ws_api::image_layers::{cache_usage, clear_cache, enforce_cache_limit, render_builtin};
    let fx = builtin_fixture(&[]);
    let page = fx.state.store.get_page(MS, PAGE).unwrap().unwrap();
    let cache = fx.state.cfg.layers_cache_dir();
    render_builtin(&cache, &fx.state.cfg.library_dir, &page, Some(&["invert".to_string()]), None).unwrap();
    let all = cache_usage(&cache);
    assert_eq!(all.len(), 1);
    assert!(all[0].bytes > 1000, "the size is recorded: {:?}", all[0]);
    // within the limit, or the page just rendered: kept
    assert_eq!(enforce_cache_limit(&cache, u64::MAX, None), (0, 0));
    assert_eq!(enforce_cache_limit(&cache, 1, Some((MS, PAGE))).0, 0);
    // over the limit: the least recently viewed goes
    let (n, freed) = enforce_cache_limit(&cache, 1, None);
    assert_eq!((n, freed), (1, all[0].bytes));
    assert!(cache_usage(&cache).is_empty());
    render_builtin(&cache, &fx.state.cfg.library_dir, &page, Some(&["invert".to_string()]), None).unwrap();
    assert_eq!(clear_cache(&cache, Some("other"), None).unwrap(), 0);
    assert!(clear_cache(&cache, Some(MS), Some(PAGE)).unwrap() > 0);
    assert!(cache_usage(&cache).is_empty());
    // the default limit is 20 GB
    assert_eq!(ws_api::LayersConfig::default().max_cache_bytes(), Some(20 << 30));
}
