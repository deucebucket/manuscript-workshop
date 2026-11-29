//! Shared by the ws-import tests: generated images, a local HTTP server
//! (on a background thread, so the sync importer API can be called freely),
//! and a throwaway store and library.
#![allow(dead_code)]
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ws_import::{ImportCtx, JobId, JobState, JobStatus, PreviewCtx};
use ws_library::mirror::RetryPolicy;
use ws_library::net_policy::NetPolicy;
use ws_store::Store;
use ws_tiles::TileCache;

pub const LOCAL: NetPolicy = NetPolicy { allow_private: true };

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

pub fn image_bytes(w: u32, h: u32, seed: u8, format: ImageFormat) -> Vec<u8> {
    let img = RgbImage::from_fn(w, h, |x, y| Rgb([(x * 5 % 256) as u8, (y * 7 % 256) as u8, seed.wrapping_mul(37)]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(img).write_to(&mut out, format).unwrap();
    out.into_inner()
}

pub fn jpeg(seed: u8) -> Vec<u8> {
    image_bytes(40, 50, seed, ImageFormat::Jpeg)
}

pub fn write_image(path: &Path, w: u32, h: u32, seed: u8) {
    std::fs::write(path, image_bytes(w, h, seed, ImageFormat::from_path(path).unwrap())).unwrap();
}

type Shared = (Arc<Routes>, Arc<Mutex<Vec<String>>>);
pub type Routes = HashMap<String, (String, Vec<u8>)>;

pub struct Server {
    pub base: String,
    pub hits: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn hit_count(&self, path: &str) -> usize {
        self.hits.lock().unwrap().iter().filter(|h| h.as_str() == path).count()
    }
}

/// Serve what `build(base)` returns: path -> (content type, body). Unknown paths answer 404.
pub fn serve(build: impl FnOnce(&str) -> Routes + Send + 'static) -> Server {
    use axum::extract::{Request, State};
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;
    let hits = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    let hits2 = hits.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let routes = Arc::new(build(&base));
            tx.send(base).unwrap();
            let handler = |State((routes, hits)): State<Shared>, req: Request| async move {
                let path = req.uri().path().to_string();
                hits.lock().unwrap().push(path.clone());
                match routes.get(&path) {
                    Some((ct, body)) => ([(header::CONTENT_TYPE, ct.clone())], body.clone()).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            };
            let app = axum::Router::new().fallback(handler).with_state((routes, hits2));
            axum::serve(listener, app).await.unwrap();
        });
    });
    Server { base: rx.recv().unwrap(), hits }
}

pub fn json_route(routes: &mut Routes, base: &str, path: &str, fixture_name: &str) {
    routes.insert(path.to_string(), ("application/json".into(), fixture(fixture_name).replace("{BASE}", base).into_bytes()));
}

/// The sample manifests, collections and their images.
pub fn iiif_server() -> Server {
    serve(|base| {
        let mut r = Routes::new();
        json_route(&mut r, base, "/v2/manifest", "manifest_v2.json");
        json_route(&mut r, base, "/v3/manifest", "manifest_v3.json");
        json_route(&mut r, base, "/collection/v2", "collection_v2.json");
        json_route(&mut r, base, "/collection/v2-sub", "collection_v2_sub.json");
        json_route(&mut r, base, "/collection/v3", "collection_v3.json");
        json_route(&mut r, base, "/collection/v3-sub", "collection_v3_sub.json");
        for n in 1..=2u8 {
            r.insert(format!("/img/{n}.jpg"), ("image/jpeg".into(), jpeg(n)));
        }
        for (path, name) in [("/page/link", "page_link.html"), ("/page/viewer", "page_viewer.html"), ("/page/none", "page_none.html"), ("/private/page", "page_link.html")] {
            r.insert(path.into(), ("text/html".into(), fixture(name).replace("{BASE}", base).into_bytes()));
        }
        r.insert("/robots.txt".into(), ("text/plain".into(), b"User-agent: *\nDisallow: /private/\n".to_vec()));
        r
    })
}

pub struct Env {
    pub dir: tempfile::TempDir,
    pub store: Store,
    pub library: PathBuf,
    pub ctx: ImportCtx,
}

pub fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("ws.db")).unwrap();
    let library = dir.path().join("library");
    let tiles = TileCache::new(&library, dir.path().join("layers"), 64 << 20);
    let mut ctx = ImportCtx::new(store.clone(), library.clone(), tiles, LOCAL);
    ctx.retry = RetryPolicy { retries: 1, base_delay: Duration::from_millis(5) };
    Env { dir, store, library, ctx }
}

pub fn preview_ctx() -> PreviewCtx {
    PreviewCtx { net: LOCAL, retry: Some(RetryPolicy { retries: 0, base_delay: Duration::from_millis(1) }), ..PreviewCtx::default() }
}

pub fn wait(id: JobId) -> JobStatus {
    let start = Instant::now();
    loop {
        let s = ws_import::job(id).expect("job exists");
        if s.state.is_finished() {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "job did not finish: {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn done(id: JobId) -> JobStatus {
    let s = wait(id);
    assert_eq!(s.state, JobState::Done, "{s:?}");
    s
}
