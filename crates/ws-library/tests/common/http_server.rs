//! Shared by the mirror tests: a local server playing an IIIF host with
//! the sample manifest's images, and a throwaway store and library.
#![allow(dead_code)]
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ws_library::net_policy::NetPolicy;
use ws_store::Store;

pub const SLUG: &str = "test-ms";
/// The test server is on 127.0.0.1, which only this policy may reach.
pub const LOCAL: NetPolicy = NetPolicy { allow_private: true };
pub const PAGES: [&str; 7] =
    ["front-cover", "inside-front-cover", "f1r", "f1v", "f2r", "spine", "back-cover"];

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn encode(w: u32, h: u32, seed: u8, format: ImageFormat) -> Vec<u8> {
    let img = RgbImage::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, seed.wrapping_mul(31)]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(img).write_to(&mut out, format).unwrap();
    out.into_inner()
}

pub fn fixture_manifest() -> Value {
    let p = format!("{}/tests/fixtures/iiif_v3_sample.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// The fixture's canvas sizes, scaled down so the served test images stay small.
pub fn small_dims() -> Vec<(u32, u32)> {
    fixture_manifest()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| ((c["width"].as_u64().unwrap() / 20) as u32, (c["height"].as_u64().unwrap() / 20) as u32))
        .collect()
}

/// The fixture manifest with every image pointed at the test server and
/// every canvas declaring `dims`.
pub fn local_manifest(base: &str, dims: &[(u32, u32)]) -> Value {
    let mut m = fixture_manifest();
    for (i, canvas) in m["items"].as_array_mut().unwrap().iter_mut().enumerate() {
        let (w, h) = dims[i];
        canvas["width"] = w.into();
        canvas["height"] = h.into();
        let body = &mut canvas["items"][0]["items"][0]["body"];
        body["id"] = format!("{base}/img/{}/full/full/0/default.jpg", i + 1).into();
        body["width"] = w.into();
        body["height"] = h.into();
        // The image service is the test server's too; its full-size request is the URL above.
        body["service"][0]["@id"] = format!("{base}/img/{}", i + 1).into();
    }
    m
}

pub struct Server {
    manifest: String,
    /// Response body for image `n` (1-based) at index `n - 1`.
    pub bodies: Vec<Vec<u8>>,
    /// How many more times image `n` answers 503.
    fail_503: Mutex<Vec<u32>>,
    hits: Mutex<Vec<u32>>,
    pub user_agents: Mutex<Vec<String>>,
    in_flight: AtomicUsize,
    pub max_in_flight: AtomicUsize,
}

impl Server {
    pub fn hits(&self) -> Vec<u32> {
        self.hits.lock().unwrap().clone()
    }
    pub fn fail_next(&self, n: usize, times: u32) {
        self.fail_503.lock().unwrap()[n - 1] = times;
    }
    fn saw(&self, headers: &HeaderMap) {
        let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        self.user_agents.lock().unwrap().push(ua);
    }
}

async fn manifest_handler(State(s): State<Arc<Server>>, headers: HeaderMap) -> impl IntoResponse {
    s.saw(&headers);
    ([(header::CONTENT_TYPE, "application/json")], s.manifest.clone())
}

async fn image_handler(
    State(s): State<Arc<Server>>,
    UrlPath(n): UrlPath<usize>,
    headers: HeaderMap,
) -> impl IntoResponse {
    s.saw(&headers);
    let now = s.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
    s.max_in_flight.fetch_max(now, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(30)).await;
    s.in_flight.fetch_sub(1, Ordering::SeqCst);

    let Some(body) = n.checked_sub(1).and_then(|i| s.bodies.get(i)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    s.hits.lock().unwrap()[n - 1] += 1;
    {
        let mut fail = s.fail_503.lock().unwrap();
        if fail[n - 1] > 0 {
            fail[n - 1] -= 1;
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    ([(header::CONTENT_TYPE, "image/jpeg")], body.clone()).into_response()
}

/// Serve `bodies` as the fixture's images, with a manifest declaring `dims`.
pub async fn serve(bodies: Vec<Vec<u8>>, dims: &[(u32, u32)]) -> (Arc<Server>, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let n = bodies.len();
    let server = Arc::new(Server {
        manifest: local_manifest(&base, dims).to_string(),
        bodies,
        fail_503: Mutex::new(vec![0; n]),
        hits: Mutex::new(vec![0; n]),
        user_agents: Mutex::new(Vec::new()),
        in_flight: AtomicUsize::new(0),
        max_in_flight: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/manifest.json", get(manifest_handler))
        .route("/img/{n}/full/full/0/default.jpg", get(image_handler))
        .with_state(server.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (server, base)
}

pub fn jpegs(dims: &[(u32, u32)]) -> Vec<Vec<u8>> {
    dims.iter().enumerate().map(|(i, &(w, h))| encode(w, h, i as u8, ImageFormat::Jpeg)).collect()
}

pub struct Env {
    _dir: tempfile::TempDir,
    pub store: Store,
    pub library: PathBuf,
}

pub fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("ws.db")).unwrap();
    let library = dir.path().join("library");
    Env { _dir: dir, store, library }
}

pub fn source_file(library: &Path, order: usize, page: &str, ext: &str) -> PathBuf {
    library.join(format!("manuscripts/{SLUG}/source/{order:04}-{page}.{ext}"))
}

pub fn source_names(library: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(library.join(format!("manuscripts/{SLUG}/source")))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

pub fn provenance(library: &Path) -> Value {
    let p = library.join(format!("manuscripts/{SLUG}/provenance.json"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

pub fn imported_events(store: &Store) -> Vec<Value> {
    let events = store.events_since(0, 1000).unwrap();
    events.into_iter().filter(|e| e.kind == "manuscript.imported").map(|e| e.payload).collect()
}
