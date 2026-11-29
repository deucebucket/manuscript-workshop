//! Shared fixture: a temp library with one manuscript, one page and its tiles.
#![allow(dead_code)]
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use std::path::PathBuf;
use tempfile::TempDir;
use tokio::sync::broadcast;
use tower::ServiceExt;
use ws_api::{AppState, Config};
use ws_core::{Event, ImageVersion, Manuscript, Page, Source};
use ws_store::Store;

pub mod import;

pub const LOGIN_HEADER: &str = "X-Workshop-Login";
pub const LOGIN: &str = "reader@example.com";
/// A name the machine could have behind an authenticating proxy.
pub const PROXY_HOST: &str = "workshop.example.org";
pub const BROWSER_HOSTS: [&str; 4] =
    ["127.0.0.1:8460", "localhost:8460", "workshop.example.org:8460", "workshop.example.org"];
/// Sent by [`send`] unless the caller gives a `Host`; fine on both listeners.
pub const DEFAULT_HOST: &str = "127.0.0.1:8460";
pub const MS: &str = "sample-codex";
pub const PAGE: &str = "f1r";
pub const SHA: &str = "ab12";
pub const TILE_BYTES: &[u8] = b"tile-bytes";
pub const ORIGINAL_BYTES: &[u8] = b"original-bytes";
pub const INDEX_HTML: &str = "<!doctype html><title>workshop</title>";

pub struct Fixture {
    pub dir: TempDir,
    pub state: AppState,
    pub token: String,
    pub bus_rx: broadcast::Receiver<Event>,
}

impl Fixture {
    pub fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let library = root.join("library");
        let ms_dir = library.join("manuscripts").join(MS);
        let source = ms_dir.join("source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("0001-f1r.jpg"), ORIGINAL_BYTES).unwrap();

        let tiles = ms_dir.join("tiles").join(PAGE);
        for sub in ["0,0,512,512/512,/0", "full/250,/0"] {
            std::fs::create_dir_all(tiles.join(sub)).unwrap();
            std::fs::write(tiles.join(sub).join("default.jpg"), TILE_BYTES).unwrap();
        }
        std::fs::write(tiles.join("info.json"), format!(r#"{{"@id":"/iiif/{MS}/{PAGE}"}}"#)).unwrap();

        let web_dist = root.join("dist");
        std::fs::create_dir_all(&web_dist).unwrap();
        std::fs::write(web_dist.join("index.html"), INDEX_HTML).unwrap();

        let data_dir = root.join("var");
        std::fs::create_dir_all(&data_dir).unwrap();
        let store = Store::open(&data_dir.join("workshop.db")).unwrap();
        store
            .upsert_manuscript(&Manuscript {
                slug: MS.into(),
                title: "Sample Codex".into(),
                source: Source::Folder { path: "/nowhere".into() },
                license: None,
                imported_ms: 1,
            })
            .unwrap();
        store
            .upsert_page(&Page {
                manuscript: MS.into(),
                page: PAGE.into(),
                label: "1r".into(),
                order: 1,
                image: ImageVersion {
                    sha256: SHA.into(),
                    width: 1000,
                    height: 777,
                    rel_path: format!("manuscripts/{MS}/source/0001-f1r.jpg"),
                },
            })
            .unwrap();
        let token = store.add_agent_token("scribe").unwrap();

        let cfg = Config {
            library_dir: library,
            data_dir,
            cache_dir: None,
            web_dist,
            browser_bind: "127.0.0.1:8460".parse().unwrap(),
            agent_bind: "127.0.0.1:8461".parse().unwrap(),
            browser_hosts: BROWSER_HOSTS.iter().map(|h| h.to_string()).collect(),
            allow_logins: [(LOGIN.to_string(), "alice".to_string())].into(),
            local_mode: false,
            local_user: "me".into(),
            date_cutoff: Some(1300),
            proxy_login_header: Some(LOGIN_HEADER.to_string()),
            agent_api: true,
            views: Default::default(),
            backup: Default::default(),
            assistant: None,
            layers: None,
            discover: ws_discover::DiscoverConfig { enabled: vec![], ..Default::default() },
            import: Default::default(),
            counts: ws_api::CountsConfig { fields: vec!["figures".into(), "initials".into(), "ornaments".into()], ..Default::default() },
        };
        // Large enough that an import's progress events never push the ones a test waits for out.
        let (bus, bus_rx) = broadcast::channel(1024);
        // font checks run in the real worker program (built with this crate), as `ws` runs its own
        let fonts = ws_api::fontguard::FontChecker::new(
            ws_api::fontguard::WorkerCmd { program: env!("CARGO_BIN_EXE_ws-font-worker").into(), args: vec![] },
            "core",
            ws_api::fontguard::WorkerLimits::CORE,
        )
        .with_cache_dir(dir.path().join("cache/font-verdicts"));
        Fixture { dir, state: AppState::new(store, cfg, bus).with_font_checker(fonts), token, bus_rx }
    }

    pub fn library(&self) -> PathBuf {
        self.state.cfg.library_dir.clone()
    }

    pub fn browser(&self) -> Router {
        ws_api::browser_router(self.state.clone())
    }

    pub fn agent(&self) -> Router {
        ws_api::agent_router(self.state.clone())
    }

    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("body is not JSON ({e}): {:?}", String::from_utf8_lossy(&self.body)))
    }
}

/// Send one request. `headers` are (name, value) pairs; `body` is sent as
/// JSON. `Host` is [`DEFAULT_HOST`] unless `headers` names one.
pub async fn send(router: Router, method: Method, uri: &str, headers: &[(&str, &str)], body: Option<Value>) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req = req.header(header::HOST, DEFAULT_HOST);
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = match body {
        Some(v) => req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())),
        None => req.body(Body::empty()),
    };
    send_request(router, req.unwrap()).await
}

/// Send a request exactly as built.
pub async fn send_request(router: Router, req: Request<Body>) -> Reply {
    let res = router.oneshot(req).await.unwrap();
    let status = res.status();
    let content_type =
        res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let body = axum::body::to_bytes(res.into_body(), 16 << 20).await.unwrap().to_vec();
    Reply { status, content_type, body }
}

pub async fn get(router: Router, uri: &str, headers: &[(&str, &str)]) -> Reply {
    send(router, Method::GET, uri, headers, None).await
}

/// GET as the allowlisted browser user.
pub async fn browser_get(fx: &Fixture, uri: &str) -> Reply {
    get(fx.browser(), uri, &[(LOGIN_HEADER, LOGIN)]).await
}

pub fn annotations_uri() -> String {
    format!("/api/manuscripts/{MS}/pages/{PAGE}/annotations")
}

pub fn assert_unauthorized(r: &Reply) {
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json(), serde_json::json!({"error": "unauthorized"}));
}

pub fn assert_error(r: &Reply, status: StatusCode, error: &str) {
    assert_eq!(r.status, status, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json(), serde_json::json!({ "error": error }));
}
