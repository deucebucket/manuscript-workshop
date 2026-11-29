//! Read routes, tile files and the static web app.
mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::json;
use std::path::Path;

fn tile_uri(rest: &str) -> String {
    format!("/iiif/{MS}/{PAGE}/{rest}")
}

#[tokio::test]
async fn lists_manuscripts_and_pages() {
    let fx = Fixture::new();
    let ms = browser_get(&fx, "/api/manuscripts").await.json();
    assert_eq!(ms.as_array().unwrap().len(), 1);
    assert_eq!(ms[0]["title"], "Sample Codex");

    let pages = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages")).await.json();
    assert_eq!(pages.as_array().unwrap().len(), 1);
    assert_eq!(pages[0]["page"], PAGE);
    assert_eq!(pages[0]["image"]["width"], 1000);

    let bearer = fx.bearer();
    let via_agent = get(fx.agent(), &format!("/api/manuscripts/{MS}/pages"), &[("Authorization", &bearer)]).await;
    assert_eq!(via_agent.json(), pages);
}

#[tokio::test]
async fn page_detail_has_tiles_url_and_original_path() {
    let fx = Fixture::new();
    let r = browser_get(&fx, &format!("/api/manuscripts/{MS}/pages/{PAGE}")).await;
    assert_eq!(r.status, StatusCode::OK);
    let page = r.json();
    assert_eq!(page["page"], PAGE);
    assert_eq!(page["label"], "1r");
    assert_eq!(page["image"], json!({"sha256": SHA, "width": 1000, "height": 777,
        "rel_path": format!("manuscripts/{MS}/source/0001-f1r.jpg")}));
    assert_eq!(page["tiles_url"], format!("/iiif/{MS}/{PAGE}"));

    let original = Path::new(page["original_path"].as_str().unwrap());
    assert!(original.is_absolute());
    assert!(original.starts_with(fx.library()));
    assert_eq!(std::fs::read(original).unwrap(), ORIGINAL_BYTES);

    // The tiles_url is the info.json @id, and info.json lives under it.
    let info = browser_get(&fx, &format!("{}/info.json", page["tiles_url"].as_str().unwrap())).await;
    assert_eq!(info.json()["@id"], page["tiles_url"]);
}

#[tokio::test]
async fn unknown_manuscript_or_page_is_404_json() {
    let fx = Fixture::new();
    for uri in [
        "/api/manuscripts/nope/pages".to_string(),
        format!("/api/manuscripts/nope/pages/{PAGE}"),
        format!("/api/manuscripts/{MS}/pages/nope"),
        "/api/nope".to_string(),
    ] {
        let r = browser_get(&fx, &uri).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(r.json()["error"].is_string(), "{uri}");
    }
}

#[tokio::test]
async fn iiif_serves_comma_paths_unchanged() {
    let fx = Fixture::new();
    let bearer = fx.bearer();
    for rest in ["0,0,512,512/512,/0/default.jpg", "full/250,/0/default.jpg"] {
        let r = browser_get(&fx, &tile_uri(rest)).await;
        assert_eq!(r.status, StatusCode::OK, "{rest}");
        assert_eq!(r.body, TILE_BYTES, "{rest}");
        assert_eq!(r.content_type, "image/jpeg");
        let via_agent = get(fx.agent(), &tile_uri(rest), &[("Authorization", &bearer)]).await;
        assert_eq!(via_agent.body, TILE_BYTES);
    }
    // A client that encodes the commas reaches the same file.
    let encoded = browser_get(&fx, &tile_uri("0%2C0%2C512%2C512/512%2C/0/default.jpg")).await;
    assert_eq!(encoded.body, TILE_BYTES);

    let info = browser_get(&fx, &tile_uri("info.json")).await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!(info.content_type, "application/json");
}

#[tokio::test]
async fn iiif_path_traversal_blocked() {
    let fx = Fixture::new();
    // The target exists: only the traversal guard keeps it from being served.
    assert!(fx.library().join("manuscripts").join(MS).join("source/0001-f1r.jpg").is_file());
    let attempts = [
        tile_uri("../../source/0001-f1r.jpg"),
        tile_uri("full/../../../source/0001-f1r.jpg"),
        tile_uri("%2e%2e/%2e%2e/source/0001-f1r.jpg"),
        tile_uri("%2E%2E%2F%2E%2E%2Fsource%2F0001-f1r.jpg"),
        tile_uri("..%2F..%2Fsource%2F0001-f1r.jpg"),
        tile_uri("%252e%252e/%252e%252e/source/0001-f1r.jpg"),
        tile_uri("..%5C..%5Csource%5C0001-f1r.jpg"),
        tile_uri("./info.json"),
        tile_uri("full//250,/0/default.jpg"),
        tile_uri("%00"),
        tile_uri("%ff"),
        // Traversal through the manuscript and page segments.
        format!("/iiif/{MS}/../source/0001-f1r.jpg"),
        format!("/iiif/{MS}/%2e%2e/source/0001-f1r.jpg"),
        format!("/iiif/{MS}%2Fsource/..%2F..%2F{MS}/source/0001-f1r.jpg"),
        format!("/iiif/%2e%2e/{MS}/source/0001-f1r.jpg"),
    ];
    for uri in attempts {
        let r = browser_get(&fx, &uri).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert_ne!(r.body, ORIGINAL_BYTES, "{uri}");
    }
}

#[tokio::test]
async fn iiif_missing_files_and_directories_are_404() {
    let fx = Fixture::new();
    for uri in [tile_uri("full/250,/0/missing.jpg"), tile_uri("full/250,/0"), tile_uri("full/250,/0/"), format!("/iiif/{MS}/nope/info.json"), format!("/iiif/nope/{PAGE}/info.json")] {
        let r = browser_get(&fx, &uri).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(r.json()["error"].is_string(), "{uri}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn iiif_symlink_out_of_tiles_is_blocked() {
    let fx = Fixture::new();
    let ms_dir = fx.library().join("manuscripts").join(MS);
    let tiles = ms_dir.join("tiles").join(PAGE);
    std::os::unix::fs::symlink(ms_dir.join("source/0001-f1r.jpg"), tiles.join("leak.jpg")).unwrap();
    std::os::unix::fs::symlink(ms_dir.join("source"), tiles.join("leakdir")).unwrap();
    std::os::unix::fs::symlink(tiles.join("info.json"), tiles.join("inside.json")).unwrap();
    for rest in ["leak.jpg", "leakdir/0001-f1r.jpg"] {
        let r = browser_get(&fx, &tile_uri(rest)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{rest}");
    }
    // A link that stays inside the page's tiles is fine.
    assert_eq!(browser_get(&fx, &tile_uri("inside.json")).await.status, StatusCode::OK);
}

#[tokio::test]
async fn web_app_is_served_by_the_browser_router_only() {
    let fx = Fixture::new();
    let r = browser_get(&fx, "/").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body, INDEX_HTML.as_bytes());
    assert!(r.content_type.starts_with("text/html"));
    assert_eq!(browser_get(&fx, "/../var/workshop.db").await.status, StatusCode::NOT_FOUND);
    assert_eq!(browser_get(&fx, "/%2e%2e/var/workshop.db").await.status, StatusCode::NOT_FOUND);

    let bearer = fx.bearer();
    for uri in ["/", "/index.html"] {
        let r = get(fx.agent(), uri, &[("Authorization", &bearer)]).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert_ne!(r.body, INDEX_HTML.as_bytes());
    }
}

#[tokio::test]
async fn serves_both_listeners_over_tcp() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn status_line(addr: std::net::SocketAddr, extra_header: &str) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let req = format!("GET /api/manuscripts HTTP/1.1\r\nHost: {DEFAULT_HOST}\r\nConnection: close\r\n{extra_header}\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out.lines().next().unwrap_or_default().to_string()
    }

    let fx = Fixture::new();
    let browser = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let agent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (browser_addr, agent_addr) = (browser.local_addr().unwrap(), agent.local_addr().unwrap());
    let server = tokio::spawn(ws_api::serve_on(fx.state.clone(), browser, Some(agent)));

    let login = format!("{LOGIN_HEADER}: {LOGIN}\r\n");
    let bearer = format!("Authorization: {}\r\n", fx.bearer());
    assert_eq!(status_line(browser_addr, &login).await, "HTTP/1.1 200 OK");
    assert_eq!(status_line(browser_addr, &bearer).await, "HTTP/1.1 401 Unauthorized");
    assert_eq!(status_line(agent_addr, &bearer).await, "HTTP/1.1 200 OK");
    assert_eq!(status_line(agent_addr, &login).await, "HTTP/1.1 401 Unauthorized");
    server.abort();
}

#[tokio::test]
async fn entry_page_is_revalidated_and_hashed_assets_are_kept() {
    use axum::body::Body;
    use axum::http::{header, Request};
    use tower::ServiceExt;
    let fx = Fixture::new();
    let assets = fx.state.cfg.web_dist.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("index-abc.js"), "x").unwrap();
    for (uri, want) in [("/", "no-cache"), ("/index.html", "no-cache"), ("/assets/index-abc.js", "private, max-age=31536000, immutable")] {
        let req = Request::builder().uri(uri).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN).body(Body::empty()).unwrap();
        let res = fx.browser().oneshot(req).await.unwrap();
        assert_eq!(res.headers().get(header::CACHE_CONTROL).unwrap(), want, "{uri}");
    }
}
