//! Helpers for the import route tests: generated zips and images, raw and
//! multipart requests, and waiting for a job.
#![allow(dead_code)]
use super::*;
use axum::body::Body;
use axum::http::Request;
use std::io::{Cursor, Write};
use std::time::Duration;

pub fn png(seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(40, 50, |x, y| image::Rgb([(x * 5) as u8, (y * 7) as u8, seed.wrapping_mul(37)]));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

pub fn zip_of(names: &[&str]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (i, n) in names.iter().enumerate() {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&png(i as u8)).unwrap();
    }
    z.finish().unwrap().into_inner()
}

pub fn request(method: Method, uri: &str, content_type: Option<&str>, body: Vec<u8>) -> Request<Body> {
    let mut r = Request::builder().method(method).uri(uri).header(header::HOST, DEFAULT_HOST).header(LOGIN_HEADER, LOGIN);
    if let Some(ct) = content_type {
        r = r.header(header::CONTENT_TYPE, ct);
    }
    r.body(Body::from(body)).unwrap()
}

/// `POST /api/import/upload?name=` with the file as the raw body, as the browser user.
pub async fn upload_raw(fx: &Fixture, name: &str, bytes: Vec<u8>) -> Reply {
    send_request(fx.browser(), request(Method::POST, &format!("/api/import/upload?name={name}"), Some("application/octet-stream"), bytes)).await
}

pub const BOUNDARY: &str = "ws-test-boundary";

/// A multipart body of `(file name, bytes)` parts.
pub fn multipart(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, bytes) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

pub async fn upload_multipart(fx: &Fixture, parts: &[(&str, Vec<u8>)]) -> Reply {
    let ct = format!("multipart/form-data; boundary={BOUNDARY}");
    send_request(fx.browser(), request(Method::POST, "/api/import/upload", Some(&ct), multipart(parts))).await
}

pub async fn browser_json(fx: &Fixture, method: Method, uri: &str, body: Option<Value>) -> Reply {
    send(fx.browser(), method, uri, &[(LOGIN_HEADER, LOGIN)], body).await
}

pub async fn agent_json(fx: &Fixture, method: Method, uri: &str, body: Option<Value>) -> Reply {
    let bearer = fx.bearer();
    send(fx.agent(), method, uri, &[("Authorization", bearer.as_str())], body).await
}

pub fn inbox(fx: &Fixture) -> std::path::PathBuf {
    fx.state.cfg.data_dir.join("inbox")
}

/// Directories now in the inbox.
pub fn inbox_dirs(fx: &Fixture) -> Vec<String> {
    std::fs::read_dir(inbox(fx)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// Poll until `cond` is true (up to 30 s).
pub async fn until(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..300 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Wait for the job to finish; returns its final status.
pub async fn wait_job(fx: &Fixture, id: u64) -> Value {
    wait_job_as(fx, id, false).await
}

/// A second allowed browser login, who is not the user of the fixture's jobs.
pub const OTHER_LOGIN: &str = "other@example.com";

/// A router of the browser listener that also allows [`OTHER_LOGIN`] (as `mallory`).
pub fn browser_with_other(fx: &Fixture) -> axum::Router {
    let mut cfg = (*fx.state.cfg).clone();
    cfg.allow_logins.insert(OTHER_LOGIN.to_string(), "mallory".to_string());
    let mut state = fx.state.clone();
    state.cfg = std::sync::Arc::new(cfg);
    ws_api::browser_router(state)
}

pub async fn as_other(fx: &Fixture, method: Method, uri: &str, body: Option<Value>) -> Reply {
    send(browser_with_other(fx), method, uri, &[(LOGIN_HEADER, OTHER_LOGIN)], body).await
}

pub async fn wait_job_as(fx: &Fixture, id: u64, agent: bool) -> Value {
    for _ in 0..300 {
        let r = if agent { agent_json(fx, Method::GET, &format!("/api/import/jobs/{id}"), None).await } else { browser_get(fx, &format!("/api/import/jobs/{id}")).await };
        assert_eq!(r.status, StatusCode::OK);
        let job = r.json()["job"].clone();
        if matches!(job["state"].as_str(), Some("done" | "failed" | "cancelled")) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("job {id} did not finish");
}

/// A discovery with no sources, so that no test can reach the network.
pub fn no_sources() -> ws_discover::Discover {
    ws_discover::Discover::with_sources(&ws_discover::DiscoverConfig::default(), Default::default(), Vec::new(), Vec::new())
}
