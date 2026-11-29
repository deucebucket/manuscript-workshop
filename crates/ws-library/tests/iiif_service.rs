//! Full-size images from an IIIF image service: the manifest's resource is a preview, the
//! service behind it serves the whole image (or only tiles of it).
mod common {
    pub mod http_server;
}
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use common::http_server::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::{json, Value};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use ws_library::mirror::{import_iiif_with_options, ManifestSource, RetryPolicy};

const FULL: (u32, u32) = (1200, 1600);
const NO_RETRY: RetryPolicy = RetryPolicy { retries: 0, base_delay: std::time::Duration::from_millis(1) };

/// A virtual image of `FULL` pixels behind an Image API endpoint: a smooth gradient, so a stitched
/// result can be checked pixel by pixel.
struct Svc {
    max_width: Option<u32>,
    /// Every request path under `/svc/`, in order.
    hits: Mutex<Vec<String>>,
    /// Answer 404 to everything under `/svc/`.
    down: bool,
}

fn color(fx: f64, fy: f64) -> Rgb<u8> {
    Rgb([(fx * 255.0 / FULL.0 as f64) as u8, (fy * 255.0 / FULL.1 as f64) as u8, 90])
}

fn jpeg(img: RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(img).write_to(&mut out, ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn nums(s: &str) -> Vec<u32> {
    s.split(',').filter_map(|n| n.parse().ok()).collect()
}

async fn svc_handler(State(s): State<Arc<Svc>>, UrlPath(rest): UrlPath<String>) -> axum::response::Response {
    s.hits.lock().unwrap().push(rest.clone());
    if s.down {
        return StatusCode::NOT_FOUND.into_response();
    }
    if rest == "info.json" {
        let mut v = json!({"@context": "http://iiif.io/api/image/2/context.json", "width": FULL.0, "height": FULL.1,
            "profile": ["http://iiif.io/api/image/2/level1.json", {"maxWidth": s.max_width}],
            "tiles": [{"width": 512, "scaleFactors": [1, 2, 4]}]});
        if s.max_width.is_none() {
            v["profile"] = json!("http://iiif.io/api/image/2/level2.json");
        }
        return ([(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response();
    }
    let parts: Vec<&str> = rest.split('/').collect();
    let [region, size, "0", "default.jpg"] = parts[..] else { return StatusCode::NOT_FOUND.into_response() };
    let (rx, ry, rw, rh) = match region {
        "full" => (0, 0, FULL.0, FULL.1),
        r => match nums(r)[..] {
            [x, y, w, h] => (x, y, w, h),
            _ => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let (ow, oh) = match size {
        "full" | "max" => (rw, rh),
        z if z.starts_with('!') => match nums(&z[1..])[..] {
            [w, h] => {
                let f = (w as f64 / rw as f64).min(h as f64 / rh as f64);
                ((rw as f64 * f) as u32, (rh as f64 * f) as u32)
            }
            _ => return StatusCode::BAD_REQUEST.into_response(),
        },
        z if z.ends_with(',') => {
            let w = nums(z)[0];
            (w, (rh as f64 * w as f64 / rw as f64).round() as u32)
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    if s.max_width.is_some_and(|m| ow > m) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let img = RgbImage::from_fn(ow, oh, |x, y| {
        color(rx as f64 + (x as f64 + 0.5) * rw as f64 / ow as f64, ry as f64 + (y as f64 + 0.5) * rh as f64 / oh as f64)
    });
    ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(img)).into_response()
}

async fn preview_handler() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(RgbImage::from_pixel(768, 1024, Rgb([200, 0, 0]))))
}

async fn serve_svc(max_width: Option<u32>, down: bool) -> (Arc<Svc>, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let svc = Arc::new(Svc { max_width, hits: Mutex::new(Vec::new()), down });
    let app = Router::new()
        .route("/svc/{*rest}", get(svc_handler))
        .route("/preview/a.jpg", get(preview_handler))
        .with_state(svc.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (svc, base)
}

fn v2_manifest(base: &str, profile: &str) -> Value {
    json!({"@context": "http://iiif.io/api/presentation/2/context.json", "@id": format!("{base}/manifest"), "@type": "sc:Manifest", "label": "Sized",
        "sequences": [{"canvases": [{"@id": format!("{base}/canvas/1"), "label": "1r", "width": FULL.0, "height": FULL.1,
            "images": [{"resource": {"@id": format!("{base}/preview/a.jpg"), "width": 768, "height": 1024,
                "service": {"@context": "http://iiif.io/api/image/2/context.json", "@id": format!("{base}/svc/"), "profile": profile}}}]}]}]})
}

fn v3_manifest(base: &str) -> Value {
    json!({"@context": "http://iiif.io/api/presentation/3/context.json", "id": format!("{base}/manifest"), "type": "Manifest", "label": {"en": ["V3"]},
        "items": [{"id": format!("{base}/canvas/1"), "type": "Canvas", "label": {"none": ["1r"]}, "width": FULL.0, "height": FULL.1,
            "items": [{"type": "AnnotationPage", "items": [{"type": "Annotation", "motivation": "painting", "body": {
                "id": format!("{base}/preview/a.jpg"), "type": "Image", "width": 768, "height": 1024,
                "service": [{"id": format!("{base}/svc"), "type": "ImageService3", "profile": "level2"}]}}]}]}]})
}

async fn run(manifest: Value, max_px: u32) -> (Env, Value, Vec<(String, String)>) {
    let e = env();
    let path = e.library.parent().unwrap().join("m.json");
    std::fs::write(&path, manifest.to_string()).unwrap();
    let report = import_iiif_with_options(&e.store, &e.library, SLUG, ManifestSource::File(path), LOCAL, NO_RETRY, max_px).await.unwrap();
    let prov = provenance(&e.library);
    (e, prov, report.failed)
}

fn size_of(prov: &Value) -> (u64, u64) {
    (prov["pages"][0]["width"].as_u64().unwrap(), prov["pages"][0]["height"].as_u64().unwrap())
}

#[tokio::test]
async fn v2_service_gives_the_full_size_not_the_preview_rendition() {
    let (svc, base) = serve_svc(None, false).await;
    let (_e, prov, failed) = run(v2_manifest(&base, "http://iiif.io/api/image/2/level1.json"), 12_000).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(size_of(&prov), (1200, 1600));
    assert_eq!(prov["pages"][0]["source_url"], format!("{base}/svc/full/full/0/default.jpg"));
    assert!(prov["pages"][0].get("notes").is_none(), "{}", prov["pages"][0]);
    // The default-size path needs no info.json.
    assert_eq!(*svc.hits.lock().unwrap(), ["full/full/0/default.jpg"]);
}

#[tokio::test]
async fn v3_service_uses_full_max() {
    let (svc, base) = serve_svc(None, false).await;
    let (_e, prov, failed) = run(v3_manifest(&base), 12_000).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(size_of(&prov), (1200, 1600));
    assert_eq!(prov["pages"][0]["source_url"], format!("{base}/svc/full/max/0/default.jpg"));
    assert_eq!(*svc.hits.lock().unwrap(), ["full/max/0/default.jpg"]);
}

#[tokio::test]
async fn no_service_keeps_the_resource_url() {
    let (svc, base) = serve_svc(None, false).await;
    let mut m = v2_manifest(&base, "");
    m["sequences"][0]["canvases"][0]["images"][0]["resource"].as_object_mut().unwrap().remove("service");
    let (_e, prov, _) = run(m, 12_000).await;
    assert_eq!(size_of(&prov), (768, 1024));
    assert_eq!(prov["pages"][0]["source_url"], format!("{base}/preview/a.jpg"));
    assert!(svc.hits.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_pixel_cap_asks_for_a_scaled_size() {
    let (svc, base) = serve_svc(None, false).await;
    let mut m = v2_manifest(&base, "http://iiif.io/api/image/2/level2.json");
    m["sequences"][0]["canvases"][0]["images"][0]["resource"]["service"]["@id"] = format!("{base}/svc").into();
    let (_e, prov, _) = run(m, 800).await;
    assert_eq!(size_of(&prov), (600, 800));
    assert_eq!(prov["pages"][0]["source_url"], format!("{base}/svc/full/!600,800/0/default.jpg"));
    let note = prov["pages"][0]["notes"][0].as_str().unwrap();
    assert!(note.starts_with("iiif_max_px:") && note.contains("1200x1600") && note.contains("600x800"), "{note}");
    assert_eq!(*svc.hits.lock().unwrap(), ["full/!600,800/0/default.jpg"]);
}

#[tokio::test]
async fn a_server_that_caps_single_requests_is_read_in_tiles_and_stitched() {
    let (svc, base) = serve_svc(Some(500), false).await;
    // The manifest says nothing of the limit: the full request is refused (403), then `info.json`
    // gives the tiles.
    let (_e, prov, failed) = run(v2_manifest(&base, "http://iiif.io/api/image/2/level1.json"), 12_000).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(size_of(&prov), (1200, 1600), "{prov}");
    let p = &prov["pages"][0];
    assert_eq!(p["source_url"], format!("{base}/svc/info.json#tiled-1200x1600"));
    let notes = p["notes"].as_array().unwrap();
    assert!(notes.iter().any(|n| n.as_str().unwrap().starts_with("iiif_tiled:") && n.as_str().unwrap().contains("stitched into 1200x1600")), "{notes:?}");
    // 500px tiles (the server's limit is below the 512 the tile spec says): 3 x 4 tiles.
    let hits = svc.hits.lock().unwrap().clone();
    assert_eq!(hits.iter().filter(|h| h.contains(",") && !h.starts_with("full")).count(), 12, "{hits:?}");
    // Stitched pixels match the gradient (JPEG is lossy: a few levels of slack).
    let file = _e.library.join(format!("manuscripts/{SLUG}/source/{}", source_names(&_e.library)[0]));
    let img = image::open(file).unwrap().to_rgb8();
    for (x, y) in [(10u32, 10u32), (700, 900), (1190, 1590), (499, 500), (500, 499)] {
        let want = color(x as f64 + 0.5, y as f64 + 0.5);
        let got = img.get_pixel(x, y);
        assert!(got.0.iter().zip(want.0).all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= 6), "({x},{y}): {got:?} vs {want:?}");
    }
}

#[tokio::test]
async fn a_declared_limit_goes_straight_to_info_json() {
    let (svc, base) = serve_svc(Some(500), false).await;
    let mut m = v3_manifest(&base);
    m["items"][0]["items"][0]["items"][0]["body"]["service"][0]["maxWidth"] = 500.into();
    let (_e, prov, _) = run(m, 12_000).await;
    assert_eq!(size_of(&prov), (1200, 1600));
    // No refused full-size request first.
    assert_eq!(svc.hits.lock().unwrap()[0], "info.json");
}

#[tokio::test]
async fn above_the_cap_a_limited_server_is_asked_for_a_scaled_size_instead_of_tiles() {
    let (_svc, base) = serve_svc(Some(500), false).await;
    let (_e, prov, _) = run(v2_manifest(&base, "http://iiif.io/api/image/2/level1.json"), 1000).await;
    // Cap 1000px (750x1000) beats the server's 500px width: scaled to what the server serves.
    assert_eq!(size_of(&prov), (375, 500), "maxHeight defaults to maxWidth");
}

#[tokio::test]
async fn a_dead_service_falls_back_to_the_manifests_own_image() {
    let (_svc, base) = serve_svc(None, true).await;
    let (_e, prov, failed) = run(v2_manifest(&base, "http://iiif.io/api/image/2/level1.json"), 12_000).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(size_of(&prov), (768, 1024));
    assert_eq!(prov["pages"][0]["source_url"], format!("{base}/preview/a.jpg"));
    let notes = prov["pages"][0]["notes"].as_array().unwrap();
    assert!(notes.iter().any(|n| n.as_str().unwrap().starts_with("iiif_service_unused:")), "{notes:?}");
}

#[tokio::test]
async fn the_network_policy_still_applies_to_the_service() {
    // A service on a private address is refused under the strict policy; the page is then taken
    // from the manifest's URL, which is refused too, so the page fails and nothing is stored.
    let (_svc, base) = serve_svc(None, false).await;
    let e = env();
    let path = e.library.parent().unwrap().join("m.json");
    std::fs::write(&path, v2_manifest(&base, "http://iiif.io/api/image/2/level1.json").to_string()).unwrap();
    let report = import_iiif_with_options(
        &e.store,
        &e.library,
        SLUG,
        ManifestSource::File(path),
        ws_library::net_policy::NetPolicy::default(),
        NO_RETRY,
        12_000,
    )
    .await
    .unwrap();
    assert_eq!(report.downloaded, 0);
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].1.contains("blocked by network policy"), "{:?}", report.failed);
}

// ---- hostile services ----

use ws_library::mirror::{fetch_page, Http};
use ws_library::provenance::{Layout, PageSpec};

fn spec(base: &str, n: u32, w: u32, h: u32) -> PageSpec {
    PageSpec {
        order: n,
        page: format!("p{n}"),
        label: format!("p{n}"),
        source_url: format!("{base}/preview/a.jpg"),
        file: format!("{n:04}-p{n}.jpg"),
        declared: Some((w, h)),
        service: Some(ws_library::iiif::ImageService {
            id: format!("{base}/svc"),
            version: ws_library::iiif::ApiVersion::V2,
            level: Some(1),
            max_width: None,
            max_height: None,
            max_area: None,
            width: w,
            height: h,
        }),
    }
}

fn layout(e: &Env) -> Layout {
    let l = Layout::new(&e.library, SLUG).unwrap();
    l.create_dirs().unwrap();
    l
}

#[tokio::test]
async fn tiles_are_stitched_within_a_shared_memory_budget() {
    let (_svc, base) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    // Each 1200x1600 canvas is 6 MiB; the budget holds one at a time.
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(8);
    let specs: Vec<PageSpec> = (1..=3).map(|n| spec(&base, n, FULL.0, FULL.1)).collect();
    let results = futures_util::future::join_all(specs.iter().map(|s| fetch_page(&http, &l, s, NO_RETRY))).await;
    for r in &results {
        assert!(r.is_ok(), "{r:?}");
    }
    let peak = http.stitch.peak_bytes();
    assert!(peak > 0 && peak <= 8 << 20, "peak {peak} bytes");
    assert_eq!(http.stitch.used_bytes(), 0, "everything was given back");
}

#[tokio::test]
async fn a_page_larger_than_the_whole_budget_is_refused() {
    let (_svc, base) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(4);
    // Tiling is refused, then the scaled request (<= 500px wide) is what the server can serve.
    let r = fetch_page(&http, &l, &spec(&base, 1, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    assert!(r.width <= 500, "{r:?}");
    assert_eq!(http.stitch.peak_bytes(), 0);
}

#[tokio::test]
async fn info_json_that_disagrees_with_the_canvas_is_not_tiled() {
    let (svc, base) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap();
    // The manifest says 2400x3200; the service says 1200x1600.
    let r = fetch_page(&http, &l, &spec(&base, 1, 2 * FULL.0, 2 * FULL.1), NO_RETRY).await.unwrap();
    assert!(r.width <= 500, "scaled, not stitched: {r:?}");
    assert!(!svc.hits.lock().unwrap().iter().any(|h| h.starts_with("0,0,")), "no tile was requested");
}

#[tokio::test]
async fn a_tile_whose_header_claims_more_than_a_tile_is_refused() {
    use axum::routing::get as g;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    // info.json asks for tiles; every tile is a 4000x4000 JPEG (tiny on disk, large when decoded).
    let big = jpeg(RgbImage::from_pixel(4000, 4000, Rgb([1, 2, 3])));
    let app = Router::new()
        .route(
            "/svc/info.json",
            g(|| async {
                let v = json!({"@context": "http://iiif.io/api/image/2/context.json", "width": 1200, "height": 1600,
                    "profile": ["http://iiif.io/api/image/2/level1.json", {"maxWidth": 500}], "tiles": [{"width": 500, "scaleFactors": [1]}]});
                ([(header::CONTENT_TYPE, "application/json")], v.to_string())
            }),
        )
        .route("/svc/{*rest}", g(move |UrlPath(r): UrlPath<String>| {
            let big = big.clone();
            async move {
                if r.starts_with("full/full") {
                    return StatusCode::FORBIDDEN.into_response();
                }
                if r.starts_with("full/") {
                    return StatusCode::NOT_FOUND.into_response();
                }
                ([(header::CONTENT_TYPE, "image/jpeg")], big).into_response()
            }
        }))
        .route("/preview/a.jpg", get(preview_handler));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap();
    let r = fetch_page(&http, &l, &spec(&base, 1, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    // Every tile was refused on its header; the page came from the manifest's own image.
    assert_eq!((r.width, r.height), (768, 1024));
    let note = r.fetched.unwrap().note.unwrap();
    assert!(note.contains("larger than"), "the refusal is recorded: {note}");
}

#[tokio::test]
async fn a_scaled_request_answered_with_a_larger_image_is_refused() {
    use axum::routing::get as g;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let big = jpeg(RgbImage::from_pixel(FULL.0, FULL.1, Rgb([1, 2, 3])));
    let app = Router::new()
        .route("/svc/{*rest}", g(move |UrlPath(_): UrlPath<String>| {
            let big = big.clone();
            async move { ([(header::CONTENT_TYPE, "image/jpeg")], big) }
        }))
        .route("/preview/a.jpg", get(preview_handler));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap().with_max_px(800);
    let mut s = spec(&base, 1, FULL.0, FULL.1);
    s.service.as_mut().unwrap().level = Some(2);
    // Asked for 600x800, the server answers 1200x1600 whatever it is asked: refused, and the
    // manifest's own image is used.
    let r = fetch_page(&http, &l, &s, NO_RETRY).await.unwrap();
    assert_eq!((r.width, r.height), (768, 1024));
    assert!(r.fetched.unwrap().note.unwrap().contains("larger than the 601x801"));
}

// ---- slow servers ----

use ws_library::iiif_image::TileTimeouts;

/// A service like `serve_svc(Some(500))` whose tile requests sleep `delay` first.
async fn serve_slow(delay: std::time::Duration) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let svc = Arc::new(Svc { max_width: Some(500), hits: Mutex::new(Vec::new()), down: false });
    let inner = svc.clone();
    let app = Router::new()
        .route(
            "/svc/{*rest}",
            get(move |p: UrlPath<String>| {
                let (s, d) = (inner.clone(), delay);
                async move {
                    if p.0.contains(',') && !p.0.starts_with("full") {
                        tokio::time::sleep(d).await;
                    }
                    svc_handler(State(s), p).await
                }
            }),
        )
        .route("/preview/a.jpg", get(preview_handler));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

#[tokio::test]
async fn a_slow_server_does_not_hold_the_budget_while_it_is_slow() {
    // Page 1's tiles take 3 s each (12 tiles, 4 at a time: 9 s or more); the budget holds one
    // canvas. Page 2 comes from a fast server and finishes first: nothing is held during I/O.
    let slow = serve_slow(std::time::Duration::from_secs(3)).await;
    let (_s, fast) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(8);
    let (s1, s2) = (spec(&slow, 1, FULL.0, FULL.1), spec(&fast, 2, FULL.0, FULL.1));
    let fastpage = async { (fetch_page(&http, &l, &s2, NO_RETRY).await, std::time::Instant::now()) };
    let slowpage = async { (fetch_page(&http, &l, &s1, NO_RETRY).await, std::time::Instant::now()) };
    let (b, a) = tokio::join!(fastpage, slowpage);
    assert!(a.0.is_ok() && b.0.is_ok(), "{:?} {:?}", a.0, b.0);
    assert_eq!(b.0.unwrap().width, 1200);
    assert!(b.1 + std::time::Duration::from_secs(2) < a.1, "the fast page finished long before the slow one");
    assert!(http.stitch.peak_bytes() <= 8 << 20);
    assert_eq!(http.stitch.used_bytes(), 0);
}

#[tokio::test]
async fn a_page_whose_tiles_trickle_past_the_deadline_falls_back_and_releases() {
    let slow = serve_slow(std::time::Duration::from_millis(900)).await;
    let e = env();
    let l = layout(&e);
    let to = TileTimeouts { tile: std::time::Duration::from_secs(5), page: std::time::Duration::from_millis(700), acquire: std::time::Duration::from_secs(1) };
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(8).with_tile_timeouts(to);
    let r = fetch_page(&http, &l, &spec(&slow, 1, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    // The tiles were not all fetched in time: the scaled request (<= 500 wide) was used instead.
    assert!(r.width <= 500, "{r:?}");
    assert_eq!(http.stitch.used_bytes(), 0, "everything the page held was released");
    assert!(http.stitch.peak_bytes() < FULL.0 as u64 * FULL.1 as u64 * 3, "no canvas was ever reserved");
    // The budget is free: a canvas-sized permit can still be taken.
    let (_s, fast) = serve_svc(Some(500), false).await;
    let http = http.with_tile_timeouts(TileTimeouts::default());
    let ok = fetch_page(&http, &l, &spec(&fast, 2, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    assert_eq!((ok.width, ok.height), (1200, 1600));
}

#[tokio::test]
async fn waiting_for_the_budget_is_bounded() {
    let (_s, fast) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    let to = TileTimeouts { acquire: std::time::Duration::from_millis(300), ..TileTimeouts::default() };
    let http = std::sync::Arc::new(Http::new(LOCAL).unwrap().with_stitch_budget_mib(8).with_tile_timeouts(to));
    // Another page holds the whole budget.
    let held = http.stitch.hold_for_test(8).await;
    let r = fetch_page(&http, &l, &spec(&fast, 1, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    assert!(r.width <= 500, "fell back to the scaled plan: {r:?}");
    drop(held);
}

#[tokio::test]
async fn a_compressed_tile_far_larger_than_its_pixels_is_refused_and_everything_is_released() {
    use axum::routing::get as g;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    // A valid 500x500 JPEG followed by 2 MB of padding: the header is fine, the size is not.
    let mut fat = jpeg(RgbImage::from_pixel(500, 500, Rgb([1, 2, 3])));
    fat.extend(std::iter::repeat_n(0u8, 2 << 20));
    let app = Router::new()
        .route(
            "/svc/info.json",
            g(|| async {
                let v = json!({"@context": "http://iiif.io/api/image/2/context.json", "width": 1200, "height": 1600,
                    "profile": ["http://iiif.io/api/image/2/level1.json", {"maxWidth": 500}], "tiles": [{"width": 500, "scaleFactors": [1]}]});
                ([(header::CONTENT_TYPE, "application/json")], v.to_string())
            }),
        )
        .route("/svc/{*rest}", g(move |UrlPath(r): UrlPath<String>| {
            let fat = fat.clone();
            async move {
                if r.starts_with("full/full") {
                    return StatusCode::FORBIDDEN.into_response();
                }
                if r.starts_with("full/") {
                    return StatusCode::NOT_FOUND.into_response();
                }
                ([(header::CONTENT_TYPE, "image/jpeg")], fat).into_response()
            }
        }))
        .route("/preview/a.jpg", get(preview_handler));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(16);
    let r = fetch_page(&http, &l, &spec(&base, 1, FULL.0, FULL.1), NO_RETRY).await.unwrap();
    assert_eq!((r.width, r.height), (768, 1024));
    assert!(r.fetched.unwrap().note.unwrap().contains("larger than"));
    assert_eq!(http.stitch.used_bytes(), 0, "the budget is back to zero");
}

#[tokio::test]
async fn fast_and_slow_pages_together_never_exceed_a_small_budget() {
    let slow = serve_slow(std::time::Duration::from_millis(400)).await;
    let (_s, fast) = serve_svc(Some(500), false).await;
    let e = env();
    let l = layout(&e);
    let http = Http::new(LOCAL).unwrap().with_stitch_budget_mib(9);
    let specs: Vec<PageSpec> = (1..=4).map(|n| spec(if n % 2 == 0 { &slow } else { &fast }, n, FULL.0, FULL.1)).collect();
    let results = futures_util::future::join_all(specs.iter().map(|s| fetch_page(&http, &l, s, NO_RETRY))).await;
    for r in &results {
        assert!(r.is_ok(), "{r:?}");
    }
    assert!(http.stitch.peak_bytes() <= 9 << 20, "peak {}", http.stitch.peak_bytes());
    assert_eq!(http.stitch.used_bytes(), 0);
}
