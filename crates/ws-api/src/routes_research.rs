//! Research records over HTTP: findings, tests (definitions and results),
//! page text layers and the manuscript font. Every write is a new version in
//! the record store; an identical write changes nothing.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::routes_overlays::check_layer;
use crate::AppState;
use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ws_core::{
    valid_key, Author, Finding, OverlayLayer, COLLECTION_OVERLAY, TestDef, TestResult, TextLayer, COLLECTION_FINDING, COLLECTION_TEST,
    COLLECTION_TEST_RESULT, COLLECTION_TEXT,
};
use ws_store::{Record, RecordWrite, Store};

/// Collection of the manuscript font record (one per manuscript, key `font`).
const COLLECTION_FONT: &str = "font";
/// Largest font accepted.
pub const MAX_FONT_BYTES: usize = 4 * 1024 * 1024;
/// Largest overlay layer body accepted (20000 items of a few dozen points is about 5 MB).
pub const MAX_OVERLAY_BYTES: usize = 12 * 1024 * 1024;

/// A record as clients see it: identity and version around the stored data.
#[derive(Debug, Serialize)]
pub(crate) struct View {
    key: String,
    page: Option<String>,
    version: i64,
    author: Author,
    ts_ms: i64,
    data: Value,
}

fn view(r: Record) -> View {
    View { key: r.key, page: r.page, version: r.version, author: r.author, ts_ms: r.ts_ms, data: r.body }
}

async fn require_manuscript(store: &Store, m: &str) -> ApiResult<()> {
    let (store, m) = (store.clone(), m.to_string());
    let found = blocking(move || Ok(store.list_manuscripts()?.iter().any(|ms| ms.slug == m))).await?;
    if found { Ok(()) } else { Err(ApiError::not_found("no such manuscript")) }
}

fn check_key(key: &str) -> ApiResult<()> {
    if valid_key(key) { Ok(()) } else { Err(ApiError::BadRequest("key must be 1-128 of A-Z a-z 0-9 . _ : -".into())) }
}

fn parse<T: DeserializeOwned>(v: Value) -> ApiResult<T> {
    serde_json::from_value(v).map_err(|e| ApiError::BadRequest(e.to_string()))
}

async fn put(state: &AppState, author: Author, collection: &'static str, m: String, key: String, page: Option<String>, body: Value) -> ApiResult<View> {
    let store = state.store.clone();
    let (rec, ev) = blocking(move || {
        store.put_record(&RecordWrite { collection, manuscript: &m, key: &key, page: page.as_deref(), body }, &author)
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(view(rec))
}

async fn list(state: &AppState, collection: &'static str, m: String, page: Option<String>) -> ApiResult<Vec<Record>> {
    let store = state.store.clone();
    blocking(move || store.list_records(collection, &m, page.as_deref())).await
}

// ---------------------------------------------------------------- findings

#[derive(Debug, Deserialize)]
pub(crate) struct FindingQuery {
    page: Option<String>,
    /// `book` lists only whole-manuscript findings.
    scope: Option<String>,
    q: Option<String>,
    tag: Option<String>,
}

pub(crate) async fn list_findings(
    State(state): State<AppState>,
    Path(m): Path<String>,
    Query(q): Query<FindingQuery>,
) -> ApiResult<Json<Vec<View>>> {
    require_manuscript(&state.store, &m).await?;
    let mut items = list(&state, COLLECTION_FINDING, m, q.page.clone()).await?;
    if q.scope.as_deref() == Some("book") {
        items.retain(|r| r.page.is_none());
    }
    if let Some(tag) = q.tag.as_deref().filter(|t| !t.is_empty()) {
        items.retain(|r| r.body["tags"].as_array().is_some_and(|ts| ts.iter().any(|t| t == tag)));
    }
    if let Some(needle) = q.q.as_deref().map(str::to_lowercase).filter(|s| !s.is_empty()) {
        items.retain(|r| {
            let hay = format!("{} {} {}", r.key, r.page.as_deref().unwrap_or(""), r.body).to_lowercase();
            needle.split_whitespace().all(|w| hay.contains(w))
        });
    }
    Ok(Json(items.into_iter().map(view).collect()))
}

#[derive(Debug, Deserialize)]
pub(crate) struct FindingBody {
    #[serde(default)]
    page: Option<String>,
    #[serde(flatten)]
    rest: serde_json::Map<String, Value>,
}

pub(crate) async fn put_finding(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<FindingBody>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let Json(body) = body?;
    check_key(&key)?;
    require_manuscript(&state.store, &m).await?;
    let data = Value::Object(body.rest);
    let finding: Finding = parse(data.clone())?;
    finding.validate().map_err(ApiError::BadRequest)?;
    match (&body.page, &finding.region) {
        (Some(p), region) => {
            let current = require_page(&state.store, &m, p).await?.image.sha256;
            if region.as_ref().is_some_and(|r| r.image != current) {
                return Err(ApiError::StaleImage { current });
            }
        }
        (None, Some(_)) => return Err(ApiError::BadRequest("a region needs a page".into())),
        (None, None) => {}
    }
    // Store the normalised form, so equal findings compare equal.
    let data = serde_json::to_value(&finding).map_err(|e| ApiError::internal("finding", e))?;
    Ok(Json(put(&state, author, COLLECTION_FINDING, m, key, body.page, data).await?))
}

async fn delete_in(state: &AppState, author: Author, collection: &'static str, m: String, key: String) -> ApiResult<StatusCode> {
    let store = state.store.clone();
    if let Some(ev) = blocking(move || store.delete_record(collection, &m, &key, &author)).await? {
        let _ = state.bus.send(ev);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_finding(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    check_key(&key)?;
    delete_in(&state, author, COLLECTION_FINDING, m, key).await
}

pub(crate) async fn finding_history(
    State(state): State<AppState>,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<Json<Vec<View>>> {
    check_key(&key)?;
    let store = state.store.clone();
    let hist = blocking(move || store.record_history(COLLECTION_FINDING, &m, &key)).await?;
    if hist.is_empty() {
        return Err(ApiError::not_found("no such finding"));
    }
    Ok(Json(hist.into_iter().map(view).collect()))
}

// ------------------------------------------------------------------- tests

pub(crate) async fn put_test(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let Json(body) = body?;
    check_key(&key)?;
    require_manuscript(&state.store, &m).await?;
    let def: TestDef = parse(body)?;
    def.validate().map_err(ApiError::BadRequest)?;
    let data = serde_json::to_value(&def).map_err(|e| ApiError::internal("test", e))?;
    Ok(Json(put(&state, author, COLLECTION_TEST, m, key, None, data).await?))
}

pub(crate) async fn delete_test(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    check_key(&key)?;
    delete_in(&state, author, COLLECTION_TEST, m, key).await
}

pub(crate) async fn put_test_result(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let Json(body) = body?;
    check_key(&key)?;
    let result: TestResult = parse(body)?;
    result.validate().map_err(ApiError::BadRequest)?;
    let (store, mm, kk) = (state.store.clone(), m.clone(), key.clone());
    if blocking(move || store.get_record(COLLECTION_TEST, &mm, &kk)).await?.is_none() {
        return Err(ApiError::not_found("no such test: define it first"));
    }
    if let Some(p) = &result.page {
        require_page(&state.store, &m, p).await?;
    }
    let rkey = TestResult::key(&key, result.page.as_deref());
    let page = result.page.clone();
    let mut data = serde_json::to_value(&result).map_err(|e| ApiError::internal("test result", e))?;
    data["test"] = json!(key);
    Ok(Json(put(&state, author, COLLECTION_TEST_RESULT, m, rkey, page, data).await?))
}

/// A test with its whole-manuscript result.
#[derive(Debug, Serialize)]
pub(crate) struct TestSummary {
    key: String,
    test: View,
    result: Option<View>,
    pages_with_results: usize,
}

pub(crate) async fn list_tests(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<TestSummary>>> {
    require_manuscript(&state.store, &m).await?;
    let tests = list(&state, COLLECTION_TEST, m.clone(), None).await?;
    let results = list(&state, COLLECTION_TEST_RESULT, m, None).await?;
    let mut out: Vec<TestSummary> = tests
        .into_iter()
        .map(|t| {
            let of_test = |r: &&Record| r.body["test"].as_str() == Some(t.key.as_str());
            let result = results.iter().filter(of_test).find(|r| r.page.is_none()).cloned().map(view);
            let pages_with_results = results.iter().filter(of_test).filter(|r| r.page.is_some()).count();
            TestSummary { key: t.key.clone(), test: view(t), result, pages_with_results }
        })
        .collect();
    out.sort_by(|a, b| {
        let order = |s: &TestSummary| s.test.data["order"].as_i64().unwrap_or(0);
        order(a).cmp(&order(b)).then_with(|| a.key.cmp(&b.key))
    });
    Ok(Json(out))
}

#[derive(Debug, Serialize)]
pub(crate) struct TestDetail {
    key: String,
    test: View,
    result: Option<View>,
    /// Every version of the whole-manuscript result, oldest first.
    history: Vec<View>,
    page_results: Vec<View>,
}

pub(crate) async fn get_test(State(state): State<AppState>, Path((m, key)): Path<(String, String)>) -> ApiResult<Json<TestDetail>> {
    check_key(&key)?;
    let store = state.store.clone();
    let k = key.clone();
    let (test, results, history) = blocking(move || {
        let test = store.get_record(COLLECTION_TEST, &m, &k)?;
        let results = store.list_records(COLLECTION_TEST_RESULT, &m, None)?;
        let history = store.record_history(COLLECTION_TEST_RESULT, &m, &TestResult::key(&k, None))?;
        Ok((test, results, history))
    })
    .await?;
    let test = test.ok_or_else(|| ApiError::not_found("no such test"))?;
    let mut result = None;
    let mut page_results = Vec::new();
    for r in results.into_iter().filter(|r| r.body["test"].as_str() == Some(key.as_str())) {
        if r.page.is_none() { result = Some(view(r)) } else { page_results.push(view(r)) }
    }
    let history = history.into_iter().filter(|r| !r.deleted).map(view).collect();
    Ok(Json(TestDetail { key, test: view(test), result, history, page_results }))
}

#[derive(Debug, Serialize)]
pub(crate) struct PageTest {
    key: String,
    name: String,
    round: Option<String>,
    result: View,
}

pub(crate) async fn page_tests(State(state): State<AppState>, Path((m, p)): Path<(String, String)>) -> ApiResult<Json<Vec<PageTest>>> {
    require_page(&state.store, &m, &p).await?;
    let tests = list(&state, COLLECTION_TEST, m.clone(), None).await?;
    let results = list(&state, COLLECTION_TEST_RESULT, m, Some(p)).await?;
    let mut out: Vec<(i64, PageTest)> = results
        .into_iter()
        .filter_map(|r| {
            let key = r.body["test"].as_str()?.to_string();
            let t = tests.iter().find(|t| t.key == key)?;
            let name = t.body["name"].as_str().unwrap_or(&key).to_string();
            let round = t.body["round"].as_str().map(String::from);
            Some((t.body["order"].as_i64().unwrap_or(0), PageTest { key, name, round, result: view(r) }))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.key.cmp(&b.1.key)));
    Ok(Json(out.into_iter().map(|(_, t)| t).collect()))
}

// -------------------------------------------------------------- text layers

pub(crate) async fn page_text(State(state): State<AppState>, Path((m, p)): Path<(String, String)>) -> ApiResult<Json<Vec<Value>>> {
    require_page(&state.store, &m, &p).await?;
    let layers = list(&state, COLLECTION_TEXT, m, Some(p)).await?;
    Ok(Json(
        layers
            .into_iter()
            .map(|r| {
                let layer = r.key.rsplit_once('@').map_or(r.key.as_str(), |(l, _)| l).to_string();
                let mut v = r.body;
                v["layer"] = json!(layer);
                v["version"] = json!(r.version);
                v["author"] = json!(r.author);
                v
            })
            .collect(),
    ))
}

/// `GET /api/manuscripts/{m}/text/summary`: per page and layer, how many lines there are and how
/// many have a position on the image, so the viewer can say where "Over image" works.
pub(crate) async fn text_summary(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state.store, &m).await?;
    let layers = list(&state, COLLECTION_TEXT, m, None).await?;
    Ok(Json(
        layers
            .into_iter()
            .map(|r| {
                let lines = r.body["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
                let boxed = lines.iter().filter(|l| !l["box"].is_null()).count();
                let layer = r.key.rsplit_once('@').map_or(r.key.as_str(), |(l, _)| l).to_string();
                json!({"page": r.page, "layer": layer, "label": r.body["label"], "lines": lines.len(), "boxed": boxed})
            })
            .collect(),
    ))
}

/// Largest text-layer body: a machine reading with a box per glyph is bigger than plain text.
pub const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;

pub(crate) async fn put_page_text(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, p, layer)): Path<(String, String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let Json(body) = body?;
    if !valid_key(&layer) || layer.contains('@') {
        return Err(ApiError::BadRequest("layer must be 1-128 of A-Z a-z 0-9 . _ : -".into()));
    }
    let text: TextLayer = parse(body)?;
    text.validate().map_err(ApiError::BadRequest)?;
    require_page(&state.store, &m, &p).await?;
    let data = serde_json::to_value(&text).map_err(|e| ApiError::internal("text layer", e))?;
    let key = TextLayer::key(&layer, &p);
    Ok(Json(put(&state, author, COLLECTION_TEXT, m, key, Some(p), data).await?))
}

// ------------------------------------------------------------ overlay layers

pub(crate) async fn put_page_overlay(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, p, layer)): Path<(String, String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    check_layer(&layer)?;
    let overlay: OverlayLayer = parse(body)?;
    overlay.validate().map_err(ApiError::BadRequest)?;
    require_page(&state.store, &m, &p).await?;
    let data = serde_json::to_value(&overlay).map_err(|e| ApiError::internal("overlay layer", e))?;
    let key = OverlayLayer::key(&layer, &p);
    let v = put(&state, author, COLLECTION_OVERLAY, m, key, Some(p), data).await?;
    // The echo omits the items: they can be megabytes.
    Ok(Json(json!({"layer": layer, "version": v.version, "author": v.author, "ts_ms": v.ts_ms, "items": overlay.items.len()})))
}

pub(crate) async fn delete_page_overlay(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, p, layer)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    check_layer(&layer)?;
    require_page(&state.store, &m, &p).await?;
    delete_in(&state, author, COLLECTION_OVERLAY, m, OverlayLayer::key(&layer, &p)).await
}

// --------------------------------------------------------------------- font

/// Font format from its first bytes, as (extension, media type).
pub(crate) fn sniff_font(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes.get(..4)? {
        [0, 1, 0, 0] | b"true" => Some(("ttf", "font/ttf")),
        b"OTTO" => Some(("otf", "font/otf")),
        b"wOFF" => Some(("woff", "font/woff")),
        b"wOF2" => Some(("woff2", "font/woff2")),
        _ => None,
    }
}

fn font_dir(state: &AppState, m: &str) -> std::path::PathBuf {
    state.cfg.library_dir.join("manuscripts").join(m).join("font")
}

/// Which font of a manuscript: the default (record key `font`) or a named variant (`font.<variant>`),
/// for example a per-scribe font or an older release kept for comparison.
#[derive(Debug, Deserialize)]
pub(crate) struct FontQuery {
    variant: Option<String>,
    /// Shown to people: "Sample font (rc1)".
    label: Option<String>,
    family: Option<String>,
    hand: Option<String>,
    /// Characters this font only has as borrowed shapes (the scribe never wrote them); shown tinted.
    borrowed: Option<String>,
}

fn font_key(variant: &Option<String>) -> ApiResult<String> {
    match variant.as_deref() {
        None | Some("") | Some("default") => Ok("font".into()),
        Some(v) if (1..=40).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) => Ok(format!("font.{v}")),
        Some(_) => Err(ApiError::BadRequest("variant is 1-40 of A-Z a-z 0-9 _ -".into())),
    }
}

fn meta_text(field: &str, v: &Option<String>, max: usize) -> ApiResult<Option<String>> {
    match v.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) if t.len() > max || t.contains('\0') => Err(ApiError::BadRequest(format!("{field} is at most {max} bytes"))),
        Some(t) => Ok(Some(t.to_string())),
        None => Ok(None),
    }
}

pub(crate) async fn put_font(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    query: Result<Query<FontQuery>, axum::extract::rejection::QueryRejection>,
    bytes: Bytes,
) -> ApiResult<Json<View>> {
    let Query(q) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    require_manuscript(&state.store, &m).await?;
    if bytes.len() > MAX_FONT_BYTES {
        return Err(ApiError::PayloadTooLarge);
    }
    let key = font_key(&q.variant)?;
    let (label, family, hand) = (meta_text("label", &q.label, 120)?, meta_text("family", &q.family, 80)?, meta_text("hand", &q.hand, 20)?);
    let borrowed = meta_text("borrowed", &q.borrowed, 2000)?;
    let (ext, media) = sniff_font(&bytes).ok_or_else(|| ApiError::BadRequest("not a TTF, OTF, WOFF or WOFF2 font".into()))?;
    let sha = {
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(&bytes);
        d.iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    let file = format!("{sha}.{ext}");
    let dir = font_dir(&state, &m);
    let path = dir.join(&file);
    let data = bytes.to_vec();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        if !path.exists() {
            let tmp = dir.join(format!(".{file}.tmp"));
            std::fs::write(&tmp, &data)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| ApiError::internal("font task", e))?
    .map_err(|e| ApiError::internal("write font", e))?;
    let variant = key.strip_prefix("font.").unwrap_or("default").to_string();
    let body = json!({"file": format!("{sha}.{ext}"), "media_type": media, "sha256": sha, "bytes": bytes.len(),
                      "variant": variant, "label": label, "family": family, "hand": hand, "borrowed": borrowed});
    Ok(Json(put(&state, author, COLLECTION_FONT, m, key, None, body).await?))
}

pub(crate) async fn get_font(
    State(state): State<AppState>,
    Path(m): Path<String>,
    query: Result<Query<FontQuery>, axum::extract::rejection::QueryRejection>,
    raw: axum::extract::RawQuery,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let Query(q) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let key = font_key(&q.variant)?;
    let store = state.store.clone();
    let mm = m.clone();
    let rec = blocking(move || store.get_record(COLLECTION_FONT, &mm, &key)).await?.ok_or_else(|| ApiError::not_found("no font for this manuscript"))?;
    let file = rec.body["file"].as_str().unwrap_or_default().to_string();
    let media = rec.body["media_type"].as_str().unwrap_or("application/octet-stream").to_string();
    let sha = rec.body["sha256"].as_str().unwrap_or_default().to_string();
    // The file name is <sha>.<ext> written by put_font; anything else is a corrupt record.
    if file.is_empty() || !file.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') || file.starts_with('.') {
        return Err(ApiError::internal("font record", "bad file name"));
    }
    let etag = format!("\"{sha}\"");
    // A request that names the font's hash (`?v=<sha>`) can be kept for good: that URL never changes meaning.
    let pinned = raw.0.as_deref().is_some_and(|r| r.split('&').any(|p| p.strip_prefix("v=").is_some_and(|v| !v.is_empty() && sha.starts_with(v))));
    let cache = if pinned { "private, max-age=31536000, immutable" } else { "private, no-cache" };
    if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        return Ok(([(header::ETAG, etag), (header::CACHE_CONTROL, cache.to_string())], StatusCode::NOT_MODIFIED).into_response());
    }
    let path = font_dir(&state, &m).join(file);
    let bytes = tokio::fs::read(&path).await.map_err(|e| ApiError::internal("read font", e))?;
    Ok(([(header::CONTENT_TYPE, media), (header::ETAG, etag), (header::CACHE_CONTROL, cache.to_string())], bytes).into_response())
}

/// Font metadata, or 404: lets the web app know whether to load one.
pub(crate) async fn font_info(
    State(state): State<AppState>,
    Path(m): Path<String>,
    query: Result<Query<FontQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<View>> {
    let Query(q) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let key = font_key(&q.variant)?;
    let store = state.store.clone();
    let rec = blocking(move || store.get_record(COLLECTION_FONT, &m, &key)).await?.ok_or_else(|| ApiError::not_found("no font for this manuscript"))?;
    Ok(Json(view(rec)))
}

/// `GET /api/manuscripts/{m}/font/variants`: every font of the manuscript (the default and the named variants),
/// without the files: `[{variant, label, family, hand, sha256, bytes, media_type}]`, default first.
pub(crate) async fn font_variants(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    let store = state.store.clone();
    let recs = blocking(move || store.list_records(COLLECTION_FONT, &m, None)).await?;
    let mut out: Vec<Value> = recs
        .into_iter()
        .filter(|r| r.key == "font" || r.key.starts_with("font."))
        .map(|r| {
            let b = &r.body;
            json!({"variant": r.key.strip_prefix("font.").unwrap_or("default"), "label": b["label"], "family": b["family"], "hand": b["hand"], "borrowed": b["borrowed"],
                   "sha256": b["sha256"], "bytes": b["bytes"], "media_type": b["media_type"]})
        })
        .collect();
    out.sort_by(|a, b| (a["variant"] != "default", a["variant"].as_str()).cmp(&(b["variant"] != "default", b["variant"].as_str())));
    Ok(Json(out))
}

// ------------------------------------------------------------------ presets

/// Collection of the per-manuscript tag palette (key `palette`).
const COLLECTION_PRESET: &str = "preset";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PresetGroup {
    name: String,
    tags: Vec<String>,
}

/// One blank of a tag template.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateField {
    /// Key in the note's `fields` object.
    key: String,
    label: String,
    /// `choice` (one of `options`), `multi` (several), `text` or `number`.
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    options: Vec<String>,
}

/// A tag that asks for details when it is placed ("pre-ask").
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Template {
    name: String,
    /// The note text placed with it.
    tag: String,
    fields: Vec<TemplateField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Palette {
    groups: Vec<PresetGroup>,
    #[serde(default)]
    templates: Vec<Template>,
}

impl Palette {
    fn validate(&self) -> Result<(), String> {
        if self.groups.len() > 30 {
            return Err("at most 30 groups".into());
        }
        for g in &self.groups {
            if g.name.trim().is_empty() || g.name.len() > 40 || g.name.contains('\0') {
                return Err("group names are 1-40 bytes".into());
            }
            if g.tags.len() > 80 {
                return Err(format!("{}: at most 80 tags", g.name));
            }
            if g.tags.iter().any(|t| t.trim().is_empty() || t.len() > 120 || t.contains('\0')) {
                return Err(format!("{}: tags are 1-120 bytes", g.name));
            }
        }
        if self.templates.len() > 40 {
            return Err("at most 40 templates".into());
        }
        for t in &self.templates {
            let short = |s: &str, n: usize| !s.trim().is_empty() && s.len() <= n && !s.contains('\0');
            if !short(&t.name, 40) || !short(&t.tag, 120) {
                return Err("template name 1-40 bytes, tag 1-120 bytes".into());
            }
            if t.fields.is_empty() || t.fields.len() > 30 {
                return Err(format!("{}: 1-30 fields", t.name));
            }
            let mut keys = std::collections::BTreeSet::new();
            for f in &t.fields {
                if !valid_key(&f.key) || f.key.len() > 40 || !keys.insert(f.key.clone()) {
                    return Err(format!("{}: field keys are unique, 1-40 of A-Z a-z 0-9 . _ : -", t.name));
                }
                if !short(&f.label, 60) {
                    return Err(format!("{}: field labels are 1-60 bytes", t.name));
                }
                match f.kind.as_str() {
                    "choice" | "multi" if f.options.is_empty() => return Err(format!("{}.{}: options needed", t.name, f.key)),
                    "choice" | "multi" | "text" | "number" => {}
                    _ => return Err(format!("{}.{}: type is choice, multi, text or number", t.name, f.key)),
                }
                if f.options.len() > 30 || f.options.iter().any(|o| !short(o, 60)) {
                    return Err(format!("{}.{}: at most 30 options of 1-60 bytes", t.name, f.key));
                }
            }
        }
        Ok(())
    }
}

/// `GET /api/manuscripts/{m}/presets`: the tag palette (empty groups when none is saved).
pub(crate) async fn get_presets(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Value>> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let rec = blocking(move || store.get_record(COLLECTION_PRESET, &m, "palette")).await?;
    Ok(Json(match rec {
        Some(r) => json!({"groups": r.body["groups"], "templates": r.body.get("templates").cloned().unwrap_or(json!([])), "version": r.version, "author": r.author}),
        None => json!({"groups": [], "templates": [], "version": 0}),
    }))
}

/// `PUT /api/manuscripts/{m}/presets` with `{groups: [{name, tags}]}`: replace the palette (versioned).
pub(crate) async fn put_presets(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    require_manuscript(&state.store, &m).await?;
    let palette: Palette = parse(body)?;
    palette.validate().map_err(ApiError::BadRequest)?;
    let data = serde_json::to_value(&palette).map_err(|e| ApiError::internal("palette", e))?;
    let v = put(&state, author, COLLECTION_PRESET, m, "palette".into(), None, data).await?;
    Ok(Json(json!({"groups": v.data["groups"], "templates": v.data["templates"], "version": v.version, "author": v.author})))
}

/// `GET /api/manuscripts/{m}/notes/export[?format=csv]`: every note of the manuscript with its
/// position (point or box centre, 0..1), tags and template fields.
pub(crate) async fn export_notes(
    State(state): State<AppState>,
    Path(m): Path<String>,
    Query(q): Query<std::collections::BTreeMap<String, String>>,
) -> ApiResult<Response> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let mm = m.clone();
    let notes = blocking(move || {
        let mut out = Vec::new();
        for p in store.list_pages(&mm)? {
            out.extend(store.list_annotations(&mm, &p.page)?.into_iter().filter(|a| a.status.as_deref() != Some("deleted")));
        }
        Ok(out)
    })
    .await?;
    let pos = |a: &ws_core::Annotation| -> (Option<f64>, Option<f64>) {
        match a.region.as_ref().map(|r| &r.shape) {
            Some(ws_core::Shape::Point { x, y }) => (Some(*x), Some(*y)),
            Some(ws_core::Shape::Rect { x, y, w, h }) => (Some(x + w / 2.0), Some(y + h / 2.0)),
            Some(ws_core::Shape::Polygon { pts }) if !pts.is_empty() => {
                let n = pts.len() as f64;
                (Some(pts.iter().map(|p| p[0]).sum::<f64>() / n), Some(pts.iter().map(|p| p[1]).sum::<f64>() / n))
            }
            _ => (None, None),
        }
    };
    if q.get("format").map(String::as_str) == Some("csv") {
        let keys: std::collections::BTreeSet<String> =
            notes.iter().filter_map(|a| a.fields.as_ref()?.as_object()).flat_map(|o| o.keys().cloned()).collect();
        let mut head: Vec<String> = ["id", "page", "author", "kind", "body", "x", "y", "tags", "parent", "created_ms"].map(String::from).to_vec();
        head.extend(keys.iter().map(|k| format!("field:{k}")));
        let mut out = crate::csv::row(&head);
        for a in &notes {
            let (x, y) = pos(a);
            let f = |v: Option<f64>| v.map_or(String::new(), |v| format!("{v:.4}"));
            let mut cells = vec![a.id.to_string(), a.page.clone(), a.author.to_string(), format!("{:?}", a.kind).to_lowercase(), a.body.clone(),
                                 f(x), f(y), a.tags.join(" "), a.parent.map_or(String::new(), |p| p.to_string()), a.created_ms.to_string()];
            for k in &keys {
                let v = a.fields.as_ref().and_then(|o| o.get(k));
                cells.push(match v {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(xs)) => xs.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join("; "),
                    Some(other) => other.to_string(),
                });
            }
            out.push_str(&crate::csv::row(&cells));
        }
        return Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], out).into_response());
    }
    let rows: Vec<Value> = notes
        .iter()
        .map(|a| {
            let (x, y) = pos(a);
            json!({"id": a.id, "page": a.page, "author": a.author, "kind": a.kind, "body": a.body, "x": x, "y": y,
                   "tags": a.tags, "parent": a.parent, "fields": a.fields, "created_ms": a.created_ms})
        })
        .collect();
    Ok(Json(json!({"manuscript": m, "notes": rows})).into_response())
}
