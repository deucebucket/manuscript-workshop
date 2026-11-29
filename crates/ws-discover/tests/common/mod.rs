//! A local server playing a host: fixed replies per path, and a log of what it was asked.
#![allow(dead_code)]
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ws_discover::DiscoverConfig;
use ws_library::net_policy::NetPolicy;

/// The test server is on 127.0.0.1, which only this policy may reach.
pub const LOCAL: NetPolicy = NetPolicy { allow_private: true };

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub ctype: &'static str,
    pub body: String,
    pub headers: Vec<(&'static str, &'static str)>,
    pub delay: Duration,
}

impl Reply {
    pub fn json(body: impl Into<String>) -> Reply {
        Reply { status: 200, ctype: "application/json", body: body.into(), headers: vec![], delay: Duration::ZERO }
    }
    pub fn text(body: impl Into<String>) -> Reply {
        Reply { ctype: "text/plain", ..Reply::json(body) }
    }
    pub fn status(status: u16) -> Reply {
        Reply { status, ctype: "text/plain", body: String::new(), headers: vec![], delay: Duration::ZERO }
    }
    pub fn html(status: u16, body: &str) -> Reply {
        Reply { status, ctype: "text/html", body: body.into(), headers: vec![], delay: Duration::ZERO }
    }
    pub fn with_header(mut self, k: &'static str, v: &'static str) -> Reply {
        self.headers.push((k, v));
        self
    }
    pub fn after(mut self, d: Duration) -> Reply {
        self.delay = d;
        self
    }
}

pub struct Logged {
    pub path: String,
    pub query: String,
    pub at: Instant,
    pub user_agent: String,
}

pub struct Site {
    routes: HashMap<String, Reply>,
    pub log: Mutex<Vec<Logged>>,
    in_flight: AtomicUsize,
    pub max_in_flight: AtomicUsize,
}

impl Site {
    /// How many requests `path` got.
    pub fn count(&self, path: &str) -> usize {
        self.log.lock().unwrap().iter().filter(|l| l.path == path).count()
    }
    pub fn times(&self, path: &str) -> Vec<Instant> {
        self.log.lock().unwrap().iter().filter(|l| l.path == path).map(|l| l.at).collect()
    }
    pub fn query_of(&self, path: &str) -> String {
        self.log.lock().unwrap().iter().find(|l| l.path == path).map(|l| l.query.clone()).unwrap_or_default()
    }
}

async fn handle(State(site): State<Arc<Site>>, uri: Uri, headers: HeaderMap) -> Response {
    let ua = headers.get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    site.log.lock().unwrap().push(Logged { path: uri.path().into(), query: uri.query().unwrap_or("").into(), at: Instant::now(), user_agent: ua });
    let now = site.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
    site.max_in_flight.fetch_max(now, Ordering::SeqCst);
    let reply = site.routes.get(uri.path()).cloned();
    if let Some(r) = &reply {
        tokio::time::sleep(r.delay).await;
    }
    site.in_flight.fetch_sub(1, Ordering::SeqCst);
    let Some(r) = reply else { return StatusCode::NOT_FOUND.into_response() };
    let mut resp = (StatusCode::from_u16(r.status).unwrap(), [("content-type", r.ctype)], r.body).into_response();
    for (k, v) in r.headers {
        resp.headers_mut().insert(k, v.parse().unwrap());
    }
    resp
}

/// Serve `routes` (path to reply); any other path is a 404. Returns the site and its base URL.
pub async fn serve(routes: Vec<(&str, Reply)>) -> (Arc<Site>, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let site = Arc::new(Site {
        routes: routes.into_iter().map(|(p, r)| (p.to_string(), r)).collect(),
        log: Mutex::new(Vec::new()),
        in_flight: AtomicUsize::new(0),
        max_in_flight: AtomicUsize::new(0),
    });
    let app = Router::new().fallback(handle).with_state(site.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (site, base)
}

/// Fast config for tests that are not about timing.
pub fn quick() -> DiscoverConfig {
    DiscoverConfig { min_interval_ms: 0, ..DiscoverConfig::default() }
}

pub fn fixture(name: &str) -> serde_json::Value {
    let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}
