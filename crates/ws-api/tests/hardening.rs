//! Defences around the routes: Host and Origin checks, the body cap, web
//! app containment, and that nothing answers without a credential.
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::*;
use serde_json::json;

const HOST_REFUSED: &str = "host not allowed";

fn note() -> serde_json::Value {
    json!({"kind": "note", "body": "x"})
}

#[tokio::test]
async fn browser_refuses_hosts_outside_the_list() {
    let fx = Fixture::new();
    let refused = [
        "evil.example",
        "evil.example:8460",
        "127.0.0.1",
        "127.0.0.1:8461",
        "localhost",
        "[::1]:8460",
        "workshop.example.org:443",
        "workshop.example.org.evil.example",
        "",
    ];
    for host in refused {
        // A valid login does not help, and the refusal comes before the identity check.
        for headers in [vec![("Host", host), (LOGIN_HEADER, LOGIN)], vec![("Host", host)]] {
            let r = get(fx.browser(), "/api/manuscripts", &headers).await;
            assert_error(&r, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);
        }
        let r = get(fx.browser(), "/", &[("Host", host), (LOGIN_HEADER, LOGIN)]).await;
        assert_error(&r, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);
    }
    let r = send(fx.browser(), Method::POST, &annotations_uri(), &[("Host", "evil.example"), (LOGIN_HEADER, LOGIN)], Some(note())).await;
    assert_error(&r, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
}

#[tokio::test]
async fn browser_refuses_missing_repeated_or_contradicted_host() {
    let fx = Fixture::new();
    let request = || Request::builder().uri("/api/manuscripts").header(LOGIN_HEADER, LOGIN);
    let missing = request().body(Body::empty()).unwrap();
    assert_error(&send_request(fx.browser(), missing).await, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);

    let repeated = request().header("Host", DEFAULT_HOST).header("Host", "evil.example").body(Body::empty()).unwrap();
    assert_error(&send_request(fx.browser(), repeated).await, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);

    // An absolute request target names the host too; it must be allowed as well.
    let absolute = Request::builder()
        .uri("http://evil.example/api/manuscripts")
        .header("Host", DEFAULT_HOST)
        .header(LOGIN_HEADER, LOGIN)
        .body(Body::empty())
        .unwrap();
    assert_error(&send_request(fx.browser(), absolute).await, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);
}

#[tokio::test]
async fn browser_accepts_listed_hosts() {
    let fx = Fixture::new();
    for host in BROWSER_HOSTS.into_iter().chain(["LOCALHOST:8460", "Workshop.Example.org"]) {
        let r = get(fx.browser(), "/api/manuscripts", &[("Host", host), (LOGIN_HEADER, LOGIN)]).await;
        assert_eq!(r.status, StatusCode::OK, "{host}");
        assert_unauthorized(&get(fx.browser(), "/api/manuscripts", &[("Host", host)]).await);
    }
}

#[tokio::test]
async fn agent_requires_a_loopback_host() {
    let fx = Fixture::new();
    let bearer = fx.bearer();
    let refused = [
        "evil.example",
        "evil.example:8461",
        PROXY_HOST,
        "workshop.example.org:8460",
        "127.0.0.1.evil.example",
        "localhost.evil.example:8461",
        "127.0.0.2:8461",
        "192.168.1.5:8461",
        "localhost:",
        "localhost:x",
        "localhost:99999",
        "[::1]x",
        "::1",
        "",
    ];
    for host in refused {
        for headers in [vec![("Host", host), ("Authorization", bearer.as_str())], vec![("Host", host)]] {
            let r = get(fx.agent(), "/api/manuscripts", &headers).await;
            assert_error(&r, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);
        }
    }
    let missing = Request::builder().uri("/api/manuscripts").header("Authorization", &bearer).body(Body::empty());
    assert_error(&send_request(fx.agent(), missing.unwrap()).await, StatusCode::MISDIRECTED_REQUEST, HOST_REFUSED);

    for host in ["127.0.0.1:8461", "localhost:8461", "[::1]:8461", "LocalHost:8461", "127.0.0.1:40123", "127.0.0.1"] {
        let r = get(fx.agent(), "/api/manuscripts", &[("Host", host), ("Authorization", &bearer)]).await;
        assert_eq!(r.status, StatusCode::OK, "{host}");
        assert_unauthorized(&get(fx.agent(), "/api/manuscripts", &[("Host", host)]).await);
    }
}

#[tokio::test]
async fn browser_refuses_cross_origin_writes() {
    let mut fx = Fixture::new();
    let created = send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(note())).await;
    assert_eq!(created.status, StatusCode::CREATED, "a write with no Origin passes");
    let one = format!("/api/annotations/{}", created.json()["id"]);
    fx.bus_rx.try_recv().unwrap();

    let cross = [
        "https://evil.example",
        "http://evil.example:8460",
        "null",
        "",
        // http is only an origin of the loopback names.
        "http://workshop.example.org:8460",
        "http://workshop.example.org",
        "https://workshop.example.org:443",
        "https://workshop.example.org.evil.example",
        "https://workshop.example.org/",
        "https://user@workshop.example.org",
        "ftp://localhost:8460",
        "localhost:8460",
        "http://127.0.0.1:8461",
    ];
    for origin in cross {
        let h = [(LOGIN_HEADER, LOGIN), ("Origin", origin)];
        for (method, uri) in [(Method::POST, annotations_uri()), (Method::PATCH, one.clone()), (Method::PUT, one.clone()), (Method::DELETE, one.clone())] {
            let r = send(fx.browser(), method.clone(), &uri, &h, Some(json!({"kind": "note", "body": "forged"}))).await;
            assert_error(&r, StatusCode::FORBIDDEN, "bad_origin");
        }
        // Reads are not state-changing.
        assert_eq!(get(fx.browser(), &annotations_uri(), &h).await.status, StatusCode::OK, "{origin}");
    }
    let repeated = [(LOGIN_HEADER, LOGIN), ("Origin", "https://workshop.example.org"), ("Origin", "https://evil.example")];
    assert_error(&send(fx.browser(), Method::POST, &annotations_uri(), &repeated, Some(note())).await, StatusCode::FORBIDDEN, "bad_origin");

    let stored = fx.state.store.list_annotations(MS, PAGE).unwrap();
    assert_eq!((stored.len(), stored[0].body.as_str()), (1, "x"), "nothing forged was written");
    assert!(fx.bus_rx.try_recv().is_err());
}

#[tokio::test]
async fn browser_accepts_same_origin_writes() {
    let fx = Fixture::new();
    let same = [
        "https://workshop.example.org:8460",
        "https://workshop.example.org",
        "HTTPS://Workshop.Example.org",
        "http://127.0.0.1:8460",
        "http://localhost:8460",
    ];
    for origin in same {
        let h = [(LOGIN_HEADER, LOGIN), ("Origin", origin)];
        let r = send(fx.browser(), Method::POST, &annotations_uri(), &h, Some(note())).await;
        assert_eq!(r.status, StatusCode::CREATED, "{origin}");
    }
    assert_eq!(fx.state.store.list_annotations(MS, PAGE).unwrap().len(), same.len());
}

#[tokio::test]
async fn agent_ignores_origin() {
    let fx = Fixture::new();
    let bearer = fx.bearer();
    let h = [("Authorization", bearer.as_str()), ("Origin", "https://evil.example")];
    let r = send(fx.agent(), Method::POST, &annotations_uri(), &h, Some(note())).await;
    assert_eq!(r.status, StatusCode::CREATED);
}

fn post_raw(content_type: Option<&str>, body: Vec<u8>) -> Request<Body> {
    let mut req = Request::builder()
        .method(Method::POST)
        .uri(annotations_uri())
        .header(header::HOST, DEFAULT_HOST)
        .header(LOGIN_HEADER, LOGIN);
    if let Some(ct) = content_type {
        req = req.header(header::CONTENT_TYPE, ct);
    }
    req.body(Body::from(body)).unwrap()
}

fn note_of_size(bytes: usize) -> Vec<u8> {
    let frame = json!({"kind": "note", "body": ""}).to_string().len();
    let body = json!({"kind": "note", "body": "a".repeat(bytes - frame)}).to_string().into_bytes();
    assert_eq!(body.len(), bytes);
    body
}

#[tokio::test]
async fn oversize_body_is_413() {
    const CAP: usize = 256 * 1024;
    let fx = Fixture::new();
    let r = send_request(fx.browser(), post_raw(Some("application/json"), note_of_size(CAP + 1))).await;
    assert_error(&r, StatusCode::PAYLOAD_TOO_LARGE, "request body too large");
    assert!(r.content_type.starts_with("application/json"));
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());

    // Without a Content-Length the cap still holds.
    let chunks: Vec<_> = note_of_size(CAP + 1).chunks(4096).map(|c| Ok::<_, std::io::Error>(c.to_vec())).collect();
    let mut streamed = post_raw(Some("application/json"), Vec::new());
    *streamed.body_mut() = Body::from_stream(futures_util::stream::iter(chunks));
    assert_error(&send_request(fx.browser(), streamed).await, StatusCode::PAYLOAD_TOO_LARGE, "request body too large");

    let bearer = fx.bearer();
    let mut via_agent = post_raw(Some("application/json"), note_of_size(CAP + 1));
    via_agent.headers_mut().insert(header::AUTHORIZATION, bearer.parse().unwrap());
    assert_error(&send_request(fx.agent(), via_agent).await, StatusCode::PAYLOAD_TOO_LARGE, "request body too large");

    // A body of exactly the cap is accepted.
    let r = send_request(fx.browser(), post_raw(Some("application/json"), note_of_size(CAP))).await;
    assert_eq!(r.status, StatusCode::CREATED);
}

#[tokio::test]
async fn wrong_content_type_is_415_and_malformed_json_is_400() {
    let fx = Fixture::new();
    let body = note().to_string().into_bytes();
    for content_type in [None, Some("text/plain"), Some("application/x-www-form-urlencoded")] {
        let r = send_request(fx.browser(), post_raw(content_type, body.clone())).await;
        assert_error(&r, StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected content-type: application/json");
    }
    for malformed in ["{\"kind\": \"note\", ", "", "not json"] {
        let r = send_request(fx.browser(), post_raw(Some("application/json"), malformed.into())).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{malformed:?}");
        assert!(r.json()["error"].is_string());
    }
    assert!(fx.state.store.list_annotations(MS, PAGE).unwrap().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn web_app_symlink_out_of_dist_is_blocked() {
    use std::os::unix::fs::symlink;
    let fx = Fixture::new();
    let dist = fx.state.cfg.web_dist.clone();
    let outside = dist.parent().unwrap().join("private");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    std::fs::create_dir_all(dist.join("assets")).unwrap();
    std::fs::write(dist.join("assets/app.js"), "app()").unwrap();
    symlink(outside.join("secret.txt"), dist.join("leak.txt")).unwrap();
    symlink(&outside, dist.join("leakdir")).unwrap();
    symlink(dist.join("assets/app.js"), dist.join("inside.js")).unwrap();

    for uri in ["/leak.txt", "/leakdir/secret.txt"] {
        let r = browser_get(&fx, uri).await;
        assert_error(&r, StatusCode::NOT_FOUND, "not found");
    }
    // Ordinary files, and a link that stays inside dist, are served.
    for uri in ["/assets/app.js", "/inside.js"] {
        let r = browser_get(&fx, uri).await;
        assert_eq!((r.status, r.body.as_slice()), (StatusCode::OK, b"app()".as_slice()), "{uri}");
        assert!(r.content_type.contains("javascript"), "{uri}: {}", r.content_type);
    }
    for uri in ["/index.html", "/"] {
        assert_eq!(browser_get(&fx, uri).await.body, INDEX_HTML.as_bytes(), "{uri}");
    }
    for uri in ["/missing.js", "/assets", "/assets/", "/assets/../index.html", "/assets//app.js"] {
        assert_eq!(browser_get(&fx, uri).await.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn nothing_answers_without_a_credential() {
    let fx = Fixture::new();
    let one_tile = format!("/iiif/{MS}/{PAGE}/info.json");
    let cases = [
        // Unknown paths.
        (Method::GET, "/nope"),
        (Method::GET, "/api"),
        (Method::GET, "/api/nope"),
        (Method::GET, "/iiif"),
        (Method::GET, "/iiif/nope"),
        // Trailing-slash variants of real routes.
        (Method::GET, "/api/manuscripts/"),
        (Method::GET, "/api/manuscripts/sample-codex/pages/"),
        (Method::GET, "/index.html/"),
        // Wrong methods on real routes.
        (Method::DELETE, "/api/manuscripts"),
        (Method::POST, "/api/manuscripts"),
        (Method::PUT, "/api/annotations/1"),
        (Method::GET, "/api/annotations/1"),
        (Method::POST, one_tile.as_str()),
        (Method::POST, "/"),
        (Method::OPTIONS, "/api/manuscripts"),
        (Method::HEAD, "/index.html"),
    ];
    for (method, uri) in cases {
        for (name, router) in [("browser", fx.browser()), ("agent", fx.agent())] {
            let r = send(router, method.clone(), uri, &[], None).await;
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{name} {method} {uri}");
            if method != Method::HEAD {
                assert_unauthorized(&r);
            }
        }
    }
}

#[tokio::test]
async fn every_answer_refuses_framing_and_sniffing() {
    use tower::ServiceExt;
    let fx = Fixture::new();
    // The app page, an API answer, a refusal by authentication, and the agent listener.
    let cases = [
        (fx.browser(), "/", vec![(LOGIN_HEADER, LOGIN)]),
        (fx.browser(), "/api/manuscripts", vec![(LOGIN_HEADER, LOGIN)]),
        (fx.browser(), "/api/manuscripts", vec![]),
        (fx.browser(), "/api/manuscripts", vec![("Host", "evil.example")]),
        (fx.agent(), "/api/manuscripts", vec![]),
    ];
    for (router, uri, headers) in cases {
        let mut req = Request::builder().method(Method::GET).uri(uri);
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
            req = req.header(header::HOST, DEFAULT_HOST);
        }
        for (k, v) in &headers {
            req = req.header(*k, *v);
        }
        let res = router.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let h = res.headers();
        let hv = |n: header::HeaderName| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!(hv(header::X_FRAME_OPTIONS), "DENY", "{uri} {headers:?}");
        assert_eq!(hv(header::X_CONTENT_TYPE_OPTIONS), "nosniff", "{uri} {headers:?}");
        let csp = hv(header::CONTENT_SECURITY_POLICY);
        assert!(csp.contains("frame-ancestors 'none'") && csp.contains("script-src 'self'"), "{uri}: {csp}");
    }
}
