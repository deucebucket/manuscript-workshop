//! The download guard: which addresses, URLs and redirects a mirror
//! import may reach.
mod common {
    pub mod http_server;
}
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use common::http_server::*;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ws_library::mirror::{import_iiif, ImportError, ManifestSource};
use ws_library::net_policy::{blocked_reason, NetPolicy, MAX_REDIRECTS};

const STRICT: NetPolicy = NetPolicy { allow_private: false };

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap_or_else(|e| panic!("{s}: {e}"))
}

#[test]
fn default_policy_is_strict() {
    assert_eq!(NetPolicy::default(), STRICT);
}

#[test]
fn denies_every_non_public_range() {
    let denied = [
        ("loopback", vec!["127.0.0.1", "127.255.255.254", "::1"]),
        ("private", vec!["10.0.0.1", "172.16.0.1", "172.31.255.255", "192.168.1.1", "fc00::1", "fd7a:115c:a1e0::1"]),
        ("link-local", vec!["169.254.169.254", "fe80::1"]),
        ("shared (CGNAT)", vec!["100.64.0.1", "100.100.100.100", "100.127.255.255"]),
        ("unspecified", vec!["0.0.0.0", "::"]),
        ("multicast", vec!["224.0.0.1", "239.255.255.255", "ff02::1"]),
        ("broadcast", vec!["255.255.255.255"]),
        ("documentation", vec!["192.0.2.1", "198.51.100.1", "203.0.113.1", "2001:db8::1"]),
        ("reserved", vec!["0.1.2.3", "240.0.0.1", "198.18.0.1"]),
    ];
    for (class, addrs) in denied {
        for a in addrs {
            let err = STRICT.check_ip(ip(a)).expect_err(a).to_string();
            assert!(err.contains(class), "{a}: expected {class:?} in {err:?}");
            assert!(LOCAL.check_ip(ip(a)).is_ok(), "{a} is reachable once private addresses are allowed");
        }
    }
}

#[test]
fn denies_ipv4_embedded_in_ipv6() {
    for a in [
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:100.64.0.1",
        "::ffff:0.0.0.0",
        "::127.0.0.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::1",
    ] {
        assert!(STRICT.check_ip(ip(a)).is_err(), "{a}");
    }
    // The same forms of a public address are fine.
    for a in ["::ffff:93.184.216.34", "64:ff9b::5db8:d822"] {
        assert!(STRICT.check_ip(ip(a)).is_ok(), "{a}");
    }
}

#[test]
fn allows_public_addresses() {
    for a in ["93.184.216.34", "1.1.1.1", "172.15.255.255", "172.32.0.1", "100.63.255.255", "100.128.0.1", "2606:4700::1111"] {
        assert!(STRICT.check_ip(ip(a)).is_ok(), "{a}");
    }
}

#[test]
fn url_check_covers_scheme_and_ip_literals() {
    for url in [
        "file:///etc/passwd",
        "ftp://example.org/a.jpg",
        "gopher://example.org/",
        "data:text/plain,hi",
        "not a url",
        "http://127.0.0.1/a.jpg",
        "http://127.0.0.1:8461/api/manuscripts",
        "https://[::1]/a.jpg",
        "http://[::ffff:10.0.0.1]/a.jpg",
        "http://169.254.169.254/latest/meta-data/",
        "http://100.100.100.100/",
        // Other spellings of 127.0.0.1.
        "http://2130706433/",
        "http://0x7f.0.0.1/",
        "http://0177.0.0.1/",
        "http://0.0.0.0:8460/",
    ] {
        assert!(STRICT.check_url(url).is_err(), "{url}");
    }
    for url in ["https://example.org/iiif/manifest.json", "http://example.org:8080/a.jpg", "https://93.184.216.34/a.jpg"] {
        assert!(STRICT.check_url(url).is_ok(), "{url}");
    }
    // Allowing private addresses does not allow other schemes.
    assert!(LOCAL.check_url("http://127.0.0.1:1/a.jpg").is_ok());
    assert!(LOCAL.check_url("file:///etc/passwd").is_err());
}

/// `import_iiif` under the strict policy for a manifest URL; the error text.
async fn strict_manifest_error(url: String) -> String {
    let e = env();
    let started = Instant::now();
    let err = import_iiif(&e.store, &e.library, SLUG, ManifestSource::Url(url), STRICT).await.unwrap_err();
    // A refusal is permanent: the default retry policy would wait 2 s before a second try.
    assert!(started.elapsed() < Duration::from_millis(1500), "a blocked request must not be retried");
    assert!(matches!(err, ImportError::Manifest { .. }), "{err:?}");
    assert!(e.store.list_manuscripts().unwrap().is_empty());
    err.to_string()
}

#[tokio::test]
async fn import_refuses_ip_literal_manifest_url() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let err = strict_manifest_error(format!("{base}/manifest.json")).await;
    assert!(err.contains("blocked") && err.contains("loopback"), "{err}");
    assert!(server.user_agents.lock().unwrap().is_empty(), "nothing was requested");
}

#[tokio::test]
async fn import_refuses_hostname_resolving_to_loopback() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let port = base.rsplit(':').next().unwrap();
    let err = strict_manifest_error(format!("http://localhost:{port}/manifest.json")).await;
    assert!(err.contains("blocked") && err.contains("loopback"), "{err}");
    assert!(server.user_agents.lock().unwrap().is_empty(), "nothing was requested");
    // The same URL works once private addresses are allowed.
    let e = env();
    let url = ManifestSource::Url(format!("http://localhost:{port}/manifest.json"));
    assert_eq!(import_iiif(&e.store, &e.library, SLUG, url, LOCAL).await.unwrap().downloaded, 7);
}

#[tokio::test]
async fn import_refuses_non_http_manifest_url() {
    for url in ["file:///etc/hostname", "ftp://example.org/manifest.json"] {
        let err = strict_manifest_error(url.to_string()).await;
        assert!(err.contains("blocked") && err.contains("scheme"), "{err}");
    }
}

#[tokio::test]
async fn import_refuses_private_image_urls_in_a_manifest() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let manifest_path = e.library.parent().unwrap().join("manifest.json");
    std::fs::write(&manifest_path, local_manifest(&base, &dims).to_string()).unwrap();

    let started = Instant::now();
    let report = import_iiif(&e.store, &e.library, SLUG, ManifestSource::File(manifest_path), STRICT).await.unwrap();
    assert!(started.elapsed() < Duration::from_millis(1500), "a blocked request must not be retried");
    assert_eq!((report.downloaded, report.failed.len()), (0, 7));
    for (page, reason) in &report.failed {
        assert!(reason.contains("blocked") && reason.contains("loopback"), "{page}: {reason}");
    }
    assert_eq!(server.hits(), vec![0; 7]);
    assert!(source_names(&e.library).is_empty());
}

/// A server whose `/hop` redirects to `target` and whose `/secret` counts its hits.
async fn redirecting_server(target: Option<String>) -> (Arc<AtomicUsize>, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let target = target.unwrap_or_else(|| format!("{base}/secret"));
    let app = Router::new()
        .route("/hop", get(move || async move { (StatusCode::FOUND, [(header::LOCATION, target)]).into_response() }))
        .route("/loop", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/loop")]).into_response() }))
        .route(
            "/secret",
            get(|State(hits): State<Arc<AtomicUsize>>| async move {
                hits.fetch_add(1, Ordering::SeqCst);
                "secret"
            }),
        )
        .with_state(hits.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (hits, base)
}

/// The strict client cannot reach a local test server at all, so the
/// redirect rule is exercised on its own: a plain client that carries only
/// the strict policy's redirect check.
fn client_with_redirect_rule(policy: NetPolicy) -> reqwest::Client {
    reqwest::Client::builder().no_proxy().redirect(policy.redirect_policy()).build().unwrap()
}

#[tokio::test]
async fn redirect_to_a_private_ip_literal_is_refused() {
    let (hits, base) = redirecting_server(None).await;
    let err = client_with_redirect_rule(STRICT).get(format!("{base}/hop")).send().await.unwrap_err();
    assert!(err.is_redirect(), "{err:?}");
    let reason = blocked_reason(&err).expect("refused by the policy");
    assert!(reason.contains("loopback"), "{reason}");
    assert_eq!(hits.load(Ordering::SeqCst), 0, "the redirect target was never requested");

    // Control: the same hop is followed when private addresses are allowed.
    let ok = client_with_redirect_rule(LOCAL).get(format!("{base}/hop")).send().await.unwrap();
    assert_eq!(ok.text().await.unwrap(), "secret");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn redirect_to_another_scheme_is_refused() {
    let (_, base) = redirecting_server(Some("ftp://example.org/a.jpg".into())).await;
    for policy in [STRICT, LOCAL] {
        let err = client_with_redirect_rule(policy).get(format!("{base}/hop")).send().await.unwrap_err();
        let reason = blocked_reason(&err).expect("refused by the policy");
        assert!(reason.contains("scheme"), "{reason}");
    }
}

#[tokio::test]
async fn redirects_stop_after_five_hops() {
    assert_eq!(MAX_REDIRECTS, 5);
    let (_, base) = redirecting_server(None).await;
    let err = LOCAL.client().unwrap().get(format!("{base}/loop")).send().await.unwrap_err();
    assert!(err.is_redirect(), "{err:?}");
    assert!(blocked_reason(&err).expect("refused by the policy").contains("redirects"));
}

#[tokio::test]
async fn strict_client_refuses_a_hostname_through_the_resolver() {
    // `localhost` is a hostname, so only the resolver can catch it.
    let err = STRICT.client().unwrap().get("http://localhost:9/").send().await.unwrap_err();
    let reason = blocked_reason(&err).expect("refused by the policy");
    assert!(reason.contains("localhost") && reason.contains("loopback"), "{reason}");
}

#[test]
fn denies_tunnel_and_relay_ranges() {
    // Teredo (2001::/32) and the old 6to4 relay anycast range (192.88.99/24).
    for a in ["2001:0:4136:e378:8000:63bf:3fff:fdd2", "2001::1", "192.88.99.1", "::ffff:192.88.99.1"] {
        assert!(STRICT.check_ip(ip(a)).is_err(), "{a}");
    }
    // Neighbouring public space stays open.
    for a in ["2001:4860:4860::8888", "192.88.98.1", "192.88.100.1"] {
        assert!(STRICT.check_ip(ip(a)).is_ok(), "{a}");
    }
}
