//! Local mode, proxy mode (configs in the format written before local mode existed keep
//! behaving as they did) and the browser-friendly 401 page.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use std::sync::Arc;
use ws_api::Config;

fn local(fx: &mut Fixture) {
    let mut cfg = (*fx.state.cfg).clone();
    cfg.local_mode = true;
    cfg.local_user = "owner".into();
    fx.state.cfg = Arc::new(cfg);
}

const HTML: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";

#[tokio::test]
async fn local_mode_trusts_a_loopback_browser_without_a_login() {
    let mut fx = Fixture::new();
    local(&mut fx);
    for host in ["127.0.0.1:8460", "localhost:8460"] {
        let r = get(fx.browser(), "/api/me", &[("Host", host)]).await;
        assert_eq!((r.status, r.json()), (StatusCode::OK, json!({"author": "owner"})), "{host}");
    }
    let r = get(fx.browser(), "/", &[("Accept", HTML)]).await;
    assert_eq!((r.status, r.body.as_slice()), (StatusCode::OK, INDEX_HTML.as_bytes()), "the web app");
    // Writes are the owner's; a cross-site write is still refused.
    let w = send(fx.browser(), Method::POST, &annotations_uri(), &[], Some(json!({"kind": "note", "body": "x"}))).await;
    assert_eq!(w.status, StatusCode::CREATED);
    assert_eq!(w.json()["author"], "owner");
    let evil = send(fx.browser(), Method::POST, &annotations_uri(), &[("Origin", "https://evil.example")], Some(json!({"kind": "note", "body": "x"}))).await;
    assert_error(&evil, StatusCode::FORBIDDEN, "bad_origin");
    assert_eq!(features_mode(&fx).await, "local");
}

async fn features_mode(fx: &Fixture) -> String {
    get(fx.browser(), "/api/features", &[]).await.json()["mode"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn local_mode_refuses_proxied_and_non_loopback_requests() {
    let mut fx = Fixture::new();
    local(&mut fx);
    // A proxy host name is an allowed host, but it is not loopback: no local identity.
    assert_unauthorized(&get(fx.browser(), "/api/me", &[("Host", PROXY_HOST)]).await);
    for (h, v) in [("X-Forwarded-For", "192.0.2.9"), ("Forwarded", "for=192.0.2.9"), ("X-Real-IP", "192.0.2.9"), ("X-Forwarded-Host", "x"), ("Via", "1.1 proxy.example"), ("X-Forwarded-Server", "proxy.example")] {
        assert_unauthorized(&get(fx.browser(), "/api/me", &[(h, v)]).await);
    }
    // The identity header of proxy mode means nothing here.
    assert_unauthorized(&get(fx.browser(), "/api/me", &[("Host", PROXY_HOST), (LOGIN_HEADER, LOGIN)]).await);
    // DNS rebinding is refused before any identity is considered.
    assert_error(&get(fx.browser(), "/api/me", &[("Host", "evil.example")]).await, StatusCode::MISDIRECTED_REQUEST, "host not allowed");
    // The agent listener never takes the local identity.
    assert_unauthorized(&get(fx.agent(), "/api/me", &[]).await);
}

#[tokio::test]
async fn a_browser_gets_a_page_explaining_the_mode_and_api_clients_get_json() {
    let mut fx = Fixture::new();
    let page = get(fx.browser(), "/", &[("Accept", HTML)]).await;
    assert_eq!(page.status, StatusCode::UNAUTHORIZED);
    assert!(page.content_type.starts_with("text/html"), "{}", page.content_type);
    let text = String::from_utf8_lossy(&page.body).to_string();
    assert!(text.contains("proxy mode") && text.contains("allow_logins"), "{text}");
    assert!(!text.contains(LOGIN) && !text.contains("alice"), "no logins or users named");
    // fetch() and curl get the JSON error, whatever the path.
    for accept in [None, Some("*/*"), Some("application/json")] {
        let headers: Vec<(&str, &str)> = accept.map(|a| vec![("Accept", a)]).unwrap_or_default();
        assert_unauthorized(&get(fx.browser(), "/api/me", &headers).await);
    }
    // A write is never answered with HTML.
    assert_unauthorized(&send(fx.browser(), Method::POST, &annotations_uri(), &[("Accept", HTML)], Some(json!({"kind": "note", "body": "x"}))).await);
    // The agent listener always answers JSON.
    assert_unauthorized(&get(fx.agent(), "/api/me", &[("Accept", HTML)]).await);

    local(&mut fx);
    let page = get(fx.browser(), "/", &[("Accept", HTML), ("X-Forwarded-For", "192.0.2.9")]).await;
    assert_eq!(page.status, StatusCode::UNAUTHORIZED);
    let text = String::from_utf8_lossy(&page.body).to_string();
    assert!(text.contains("local mode") && text.contains("proxy"), "{text}");
}

#[tokio::test]
async fn a_missing_web_app_gets_a_page_saying_so() {
    let mut fx = Fixture::new();
    local(&mut fx);
    std::fs::remove_file(fx.state.cfg.web_dist.join("index.html")).unwrap();
    let r = get(fx.browser(), "/", &[("Accept", HTML)]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert!(r.content_type.starts_with("text/html"));
    assert!(String::from_utf8_lossy(&r.body).contains("npm run build"));
}

fn load(text: &str) -> (tempfile::TempDir, Config) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workshop.toml");
    std::fs::write(&path, text).unwrap();
    let cfg = Config::load(&path).unwrap_or_else(|e| panic!("{e}"));
    (dir, cfg)
}

/// A config exactly as written before local mode, proxy header and agent switch existed.
const TODAYS_CONFIG: &str = r#"
library_dir = "library"
data_dir = "var"
web_dist = "dist"
browser_bind = "127.0.0.1:8460"
agent_bind = "127.0.0.1:8461"
browser_hosts = ["127.0.0.1:8460", "localhost:8460", "workshop.example.org:8460", "workshop.example.org"]

[allow_logins]
"reader@example.com" = "alice"

[counts]
fields = ["figures"]
"#;

#[cfg(not(feature = "legacy-defaults"))]
#[test]
fn a_config_without_the_mode_keys_is_local_first() {
    let (_dir, cfg) = load(TODAYS_CONFIG);
    assert!(cfg.local_mode, "local mode");
    assert!(!cfg.agent_api, "no agent listener");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workshop.toml");
    std::fs::write(&path, format!("local_mode = false\n{TODAYS_CONFIG}")).unwrap();
    let err = Config::load(&path).unwrap_err().to_string();
    assert!(err.contains("proxy_login_header"), "{err}");
}

#[cfg(feature = "legacy-defaults")]
#[tokio::test]
async fn a_config_in_the_old_format_keeps_the_old_auth_behaviour() {
    let (dir, mut cfg) = load(TODAYS_CONFIG);
    assert!(!cfg.local_mode, "proxy mode");
    assert!(cfg.agent_api, "the agent listener still runs");
    let header = ws_api::DEFAULT_LOGIN_HEADER.expect("a default header");
    assert_eq!(cfg.login_header(), header);
    assert_eq!(cfg.web_dist, dir.path().join("dist"), "an explicit web_dist is kept");
    // Serve the fixture's store with this config.
    let fx = Fixture::new();
    cfg.library_dir = fx.state.cfg.library_dir.clone();
    cfg.web_dist = fx.state.cfg.web_dist.clone();
    cfg.data_dir = fx.state.cfg.data_dir.clone();
    let state = ws_api::AppState::new(fx.state.store.clone(), cfg, fx.state.bus.clone());
    let browser = ws_api::browser_router(state.clone());
    let me = get(browser.clone(), "/api/me", &[("Host", PROXY_HOST), (header, LOGIN)]).await;
    assert_eq!((me.status, me.json()), (StatusCode::OK, json!({"author": "alice"})));
    // No header: refused, even from loopback; an unknown login: refused.
    assert_unauthorized(&get(browser.clone(), "/api/me", &[]).await);
    assert_unauthorized(&get(browser.clone(), "/api/me", &[(header, "stranger@example.com")]).await);
    // Another header name means nothing; tokens mean nothing on the browser listener.
    assert_unauthorized(&get(browser.clone(), "/api/me", &[("X-Test-Login", LOGIN)]).await);
    assert_unauthorized(&get(browser.clone(), "/api/me", &[("Authorization", &fx.bearer())]).await);
    // The agent listener takes bearer tokens and ignores the header.
    let agent = ws_api::agent_router(state);
    assert_eq!(get(agent.clone(), "/api/me", &[("Authorization", &fx.bearer())]).await.json(), json!({"author": "agent:scribe"}));
    assert_unauthorized(&get(agent, "/api/me", &[(header, LOGIN)]).await);
}

#[tokio::test]
async fn proxy_login_header_renames_the_identity_header() {
    let (_dir, cfg) = load(&format!("local_mode = false\nproxy_login_header = \"X-Auth-Request-Email\"\n{TODAYS_CONFIG}"));
    assert_eq!(cfg.login_header(), "X-Auth-Request-Email");
    let fx = Fixture::new();
    let mut c = (*fx.state.cfg).clone();
    c.proxy_login_header = cfg.proxy_login_header.clone();
    let state = ws_api::AppState::new(fx.state.store.clone(), c, fx.state.bus.clone());
    let browser = ws_api::browser_router(state);
    assert_eq!(get(browser.clone(), "/api/me", &[("X-Auth-Request-Email", LOGIN)]).await.json(), json!({"author": "alice"}));
    assert_unauthorized(&get(browser, "/api/me", &[(LOGIN_HEADER, LOGIN)]).await);
}

#[test]
fn bad_mode_combinations_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workshop.toml");
    let base = "library_dir = \"l\"\ndata_dir = \"d\"\n";
    for (extra, why) in [
        ("local_mode = true\nproxy_login_header = \"X-User\"\n", "proxy_login_header needs local_mode = false"),
        ("local_mode = false\nproxy_login_header = \"Authorization\"\n", "not a usable header name"),
        ("local_mode = false\nproxy_login_header = \"bad header\"\n", "not a usable header name"),
        ("local_mode = true\nlocal_user = \"agent:x\"\n", "not a plain user name"),
        ("browser_bind = \"0.0.0.0:8470\"\nlocal_mode = true\n", "must be a loopback address"),
    ] {
        std::fs::write(&path, format!("{base}{extra}")).unwrap();
        let e = Config::load(&path).unwrap_err().to_string();
        assert!(e.contains(why), "{extra:?}: {e}");
    }
    std::fs::write(&path, format!("{base}local_mode = true\nagent_api = false\n")).unwrap();
    let cfg = Config::load(&path).unwrap();
    assert!(cfg.local_mode && !cfg.agent_api && cfg.local_user == "me");
    assert!(ws_api::unknown_keys(&format!("{base}local_mode = true\nagent_api = false\nlocal_user = \"x\"\nproxy_login_header = \"y\"\n[views]\nlab = true\n")).is_empty());
}
