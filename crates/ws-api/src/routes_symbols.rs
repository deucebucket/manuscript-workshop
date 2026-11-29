//! Symbol Lab data: symbol sets with SVG items, and saved compositions.
//!
//! SVG is stored as text and only ever drawn by the web app as an image
//! (`<img>` / SVG `<image>` with a data URL), where scripts do not run; the
//! checks here are a second line of defence.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ws_core::{valid_key, Author};
use ws_store::{RecordWrite, Store};

const COLLECTION_SET: &str = "symbol_set";
const COLLECTION_SYMBOL: &str = "symbol";
const COLLECTION_COMPOSITION: &str = "composition";
/// Largest SVG accepted for one symbol.
pub const MAX_SVG: usize = 64 * 1024;

pub(crate) async fn require_manuscript(store: &Store, m: &str) -> ApiResult<()> {
    let (store, m) = (store.clone(), m.to_string());
    let found = blocking(move || Ok(store.list_manuscripts()?.iter().any(|ms| ms.slug == m))).await?;
    if found { Ok(()) } else { Err(ApiError::not_found("no such manuscript")) }
}

pub(crate) fn key_ok(k: &str, what: &str) -> ApiResult<()> {
    if valid_key(k) && !k.contains('@') { Ok(()) } else { Err(ApiError::BadRequest(format!("{what} must be 1-128 of A-Z a-z 0-9 . _ : -"))) }
}

/// An SVG document that is safe to keep: an `<svg>` root, bounded size, and nothing that could run
/// code or load other documents if it were ever inlined.
pub(crate) fn check_svg(svg: &str) -> Result<(), String> {
    if svg.len() > MAX_SVG {
        return Err(format!("svg is larger than {MAX_SVG} bytes"));
    }
    let t = svg.trim_start();
    let t = t.strip_prefix("<?xml").map_or(t, |rest| rest.split_once("?>").map_or("", |(_, r)| r).trim_start());
    if !t.starts_with("<svg") {
        return Err("svg must be an <svg> document".into());
    }
    let low = svg.to_ascii_lowercase();
    for bad in ["<script", "javascript:", "<foreignobject", "<iframe", "<embed", "<object", "<!entity", "<!doctype"] {
        if low.contains(bad) {
            return Err(format!("svg must not contain {bad}"));
        }
    }
    // event handler attributes: on...= 
    let bytes = low.as_bytes();
    for i in 0..bytes.len().saturating_sub(3) {
        if bytes[i].is_ascii_whitespace() && bytes[i + 1] == b'o' && bytes[i + 2] == b'n' {
            let rest = &low[i + 3..];
            let name_len = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
            if name_len > 0 && rest[name_len..].trim_start().starts_with('=') {
                return Err("svg must not contain event handler attributes".into());
            }
        }
    }
    // external references: only fragment links (#id) and data: images are allowed
    for attr in ["href=\"", "href='"] {
        for (pos, _) in low.match_indices(attr) {
            let v = &low[pos + attr.len()..];
            if !(v.starts_with('#') || v.starts_with("data:image/")) {
                return Err("svg links may only point inside the document".into());
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Anchor {
    #[serde(default)]
    name: String,
    /// In the symbol's own viewBox units, as fractions 0..1 of its width and height.
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Symbol {
    name: String,
    svg: String,
    #[serde(default)]
    anchors: Vec<Anchor>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    source: Option<String>,
    /// Where the ink is, in the SVG's viewBox units: [x0, y0, x1, y1]. Used to zoom palette
    /// thumbnails of symbols drawn in a shared frame; the canvas keeps the full frame.
    #[serde(default)]
    bbox: Option<[f64; 4]>,
    /// Where the image comes from and what is known about its date and meaning: a free-form
    /// JSON object (citation, url, date_start, date_end, date_basis, verified, flags, ...).
    /// Stored and returned unchanged; limits in [`check_provenance`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provenance: Option<Value>,
}

/// Largest serialized `provenance` object.
pub const MAX_PROVENANCE: usize = 16 * 1024;
/// Longest string anywhere in `provenance`.
pub const MAX_PROVENANCE_STR: usize = 2000;
/// Most entries in `provenance.flags`.
pub const MAX_PROVENANCE_FLAGS: usize = 20;

fn longest_str(v: &Value) -> usize {
    match v {
        Value::String(s) => s.len(),
        Value::Array(a) => a.iter().map(longest_str).max().unwrap_or(0),
        Value::Object(o) => o.values().map(longest_str).max().unwrap_or(0),
        _ => 0,
    }
}

pub(crate) fn check_provenance(p: &Value) -> Result<(), String> {
    let Value::Object(o) = p else { return Err("provenance must be an object".into()) };
    if serde_json::to_vec(p).map_or(true, |b| b.len() > MAX_PROVENANCE) {
        return Err(format!("provenance is larger than {MAX_PROVENANCE} bytes"));
    }
    if longest_str(p) > MAX_PROVENANCE_STR {
        return Err(format!("provenance strings are at most {MAX_PROVENANCE_STR} bytes"));
    }
    if let Some(f) = o.get("flags") {
        match f.as_array() {
            Some(a) if a.len() <= MAX_PROVENANCE_FLAGS => {}
            _ => return Err(format!("provenance.flags is a list of at most {MAX_PROVENANCE_FLAGS}")),
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SymbolSet {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    order: i64,
    #[serde(default)]
    source: Option<String>,
    /// Kept but hidden by default (an older release of a set): the Lab shows it behind "Show archived".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(v: Value) -> ApiResult<T> {
    serde_json::from_value(v).map_err(|e| ApiError::BadRequest(e.to_string()))
}

pub(crate) async fn put(state: &AppState, author: Author, collection: &'static str, m: String, key: String, body: Value) -> ApiResult<Value> {
    let store = state.store.clone();
    let (rec, ev) = blocking(move || {
        store.put_record(&RecordWrite { collection, manuscript: &m, key: &key, page: None, body }, &author)
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(json!({"key": rec.key, "version": rec.version, "author": rec.author, "ts_ms": rec.ts_ms, "data": rec.body}))
}

/// The built symbol list of one manuscript, kept until the symbol or set collections change.
/// About 30 MB of JSON for 6,000 traced symbols, so it is built once, gzipped once (about a tenth),
/// and browsers revalidate with an ETag instead of downloading it again.
pub(crate) struct BuiltList {
    stamp: i64,
    etag: String,
    plain: axum::body::Bytes,
    gzip: axum::body::Bytes,
}
/// Per-store cache (lives in `AppState`): manuscript slug -> built list.
pub(crate) type ListCache = std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<BuiltList>>>;
/// Bump when the list's shape changes, so old browser copies are not reused.
const LIST_FORMAT: u32 = 1;

fn build_list(store: &Store, m: &str) -> Result<Vec<Value>, ws_store::StoreError> {
    let (sets, symbols) = (store.list_records(COLLECTION_SET, m, None)?, store.list_records(COLLECTION_SYMBOL, m, None)?);
    let mut out: Vec<(i64, Value)> = sets
        .into_iter()
        .map(|s| {
            let prefix = format!("{}:", s.key);
            let items: Vec<Value> = symbols
                .iter()
                .filter(|y| y.key.starts_with(&prefix))
                .map(|y| {
                    let mut v = y.body.clone();
                    v["id"] = json!(y.key[prefix.len()..]);
                    v["key"] = json!(y.key);
                    v
                })
                .collect();
            let order = s.body["order"].as_i64().unwrap_or(0);
            let mut v = s.body;
            v["id"] = json!(s.key);
            v["items"] = json!(items);
            (order, v)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1["id"].as_str().cmp(&b.1["id"].as_str())));
    Ok(out.into_iter().map(|(_, v)| v).collect())
}

/// `GET /api/manuscripts/{m}/symbols`: every set with its symbols (cached, gzip, ETag / 304).
pub(crate) async fn list(State(state): State<AppState>, Path(m): Path<String>, headers: axum::http::HeaderMap) -> ApiResult<axum::response::Response> {
    use axum::http::header;
    use axum::response::IntoResponse;
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let mm = m.clone();
    let stamp = blocking(move || store.collections_stamp(&[COLLECTION_SET, COLLECTION_SYMBOL], &mm)).await?;
    let cache = state.symbols_cache.clone();
    let hit = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&m).filter(|b| b.stamp == stamp).cloned();
    let built = match hit {
        Some(b) => b,
        None => {
            let store = state.store.clone();
            let mm = m.clone();
            let b = blocking(move || {
                let list = build_list(&store, &mm)?;
                let plain = serde_json::to_vec(&list).map_err(|e| ws_store::StoreError::Corrupt(format!("symbols json: {e}")))?;
                let mut enc = flate2::write::GzEncoder::new(Vec::with_capacity(plain.len() / 8), flate2::Compression::default());
                std::io::Write::write_all(&mut enc, &plain).map_err(|e| ws_store::StoreError::Corrupt(format!("symbols gzip: {e}")))?;
                let gzip = enc.finish().map_err(|e| ws_store::StoreError::Corrupt(format!("symbols gzip: {e}")))?;
                Ok(BuiltList { stamp, etag: format!("\"sym{LIST_FORMAT}-{stamp}\""), plain: plain.into(), gzip: gzip.into() })
            })
            .await?;
            let b = std::sync::Arc::new(b);
            cache.lock().unwrap_or_else(|e| e.into_inner()).insert(m.clone(), b.clone());
            b
        }
    };
    let common = [
        (header::ETAG, built.etag.clone()),
        (header::CACHE_CONTROL, "private, no-cache".to_string()),
        (header::VARY, "Accept-Encoding".to_string()),
    ];
    let inm = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).unwrap_or("");
    if inm.split(',').any(|t| t.trim().trim_start_matches("W/") == built.etag) {
        return Ok((StatusCode::NOT_MODIFIED, common).into_response());
    }
    let gz_ok = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|e| e.trim().split(';').next() == Some("gzip")));
    let ct = (header::CONTENT_TYPE, "application/json".to_string());
    Ok(if gz_ok {
        (common, [ct, (header::CONTENT_ENCODING, "gzip".to_string())], built.gzip.clone()).into_response()
    } else {
        (common, [ct], built.plain.clone()).into_response()
    })
}

/// `PUT /api/manuscripts/{m}/symbols/{set}` with `{name, description, order, source}`.
pub(crate) async fn put_set(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, set)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&set, "set id")?;
    if set.contains(':') {
        return Err(ApiError::BadRequest("set id must not contain ':'".into()));
    }
    require_manuscript(&state.store, &m).await?;
    let s: SymbolSet = parse(body)?;
    if s.name.trim().is_empty() || s.name.len() > 80 || s.description.len() > 4000 {
        return Err(ApiError::BadRequest("name 1-80 bytes, description up to 4000".into()));
    }
    let data = serde_json::to_value(&s).map_err(|e| ApiError::internal("set", e))?;
    Ok(Json(put(&state, author, COLLECTION_SET, m, set, data).await?))
}

/// `PUT /api/manuscripts/{m}/symbols/{set}/{id}` with `{name, svg, anchors, tags, source}`.
pub(crate) async fn put_symbol(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, set, id)): Path<(String, String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&set, "set id")?;
    key_ok(&id, "symbol id")?;
    let key = format!("{set}:{id}");
    key_ok(&key, "set:symbol")?;
    let y: Symbol = parse(body)?;
    if y.name.trim().is_empty() || y.name.len() > 120 || y.tags.len() > 30 || y.anchors.len() > 20 {
        return Err(ApiError::BadRequest("name 1-120 bytes, at most 30 tags and 20 anchors".into()));
    }
    if y.anchors.iter().any(|a| !(0.0..=1.0).contains(&a.x) || !(0.0..=1.0).contains(&a.y) || a.name.len() > 40) {
        return Err(ApiError::BadRequest("anchors are fractions 0..1 of the symbol's size".into()));
    }
    check_svg(&y.svg).map_err(ApiError::BadRequest)?;
    if let Some(p) = &y.provenance {
        check_provenance(p).map_err(ApiError::BadRequest)?;
    }
    if y.bbox.is_some_and(|b| !b.iter().all(|v| v.is_finite()) || b[2] <= b[0] || b[3] <= b[1]) {
        return Err(ApiError::BadRequest("bbox is [x0, y0, x1, y1] with x1 > x0 and y1 > y0".into()));
    }
    let (store, mm, ss) = (state.store.clone(), m.clone(), set.clone());
    if blocking(move || store.get_record(COLLECTION_SET, &mm, &ss)).await?.is_none() {
        return Err(ApiError::not_found("no such symbol set: create it first"));
    }
    let data = serde_json::to_value(&y).map_err(|e| ApiError::internal("symbol", e))?;
    Ok(Json(put(&state, author, COLLECTION_SYMBOL, m, key, data).await?))
}

/// `DELETE /api/manuscripts/{m}/symbols/{set}/{id}`.
pub(crate) async fn delete_symbol(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, set, id)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let key = format!("{set}:{id}");
    key_ok(&key, "set:symbol")?;
    let store = state.store.clone();
    if let Some(ev) = blocking(move || store.delete_record(COLLECTION_SYMBOL, &m, &key, &author)).await? {
        let _ = state.bus.send(ev);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------ compositions

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    /// `set:id` of the symbol drawn.
    symbol: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default)]
    rotation: f64,
    #[serde(default)]
    flip_x: bool,
    #[serde(default)]
    flip_y: bool,
    #[serde(default = "one")]
    opacity: f64,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    hidden: bool,
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Crop {
    page: String,
    /// Fractions 0..1 of the page image.
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(default)]
    opacity: Option<f64>,
    /// `under` or `beside`.
    #[serde(default)]
    mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Composition {
    name: String,
    #[serde(default)]
    notes: String,
    layers: Vec<Layer>,
    #[serde(default)]
    crop: Option<Crop>,
}

impl Composition {
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 120 || self.notes.len() > 20_000 {
            return Err("name 1-120 bytes, notes up to 20000".into());
        }
        if self.layers.len() > 300 {
            return Err("at most 300 layers".into());
        }
        for l in &self.layers {
            let finite = [l.x, l.y, l.scale, l.rotation, l.opacity].iter().all(|v| v.is_finite());
            if !finite || !(0.01..=100.0).contains(&l.scale) || !(0.0..=1.0).contains(&l.opacity) || !valid_key(&l.symbol) {
                return Err(format!("bad layer {}", l.symbol));
            }
            if l.color.as_ref().is_some_and(|c| !(c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()))) {
                return Err("colours are #rrggbb".into());
            }
        }
        if let Some(c) = &self.crop {
            let unit = |v: f64| (0.0..=1.0).contains(&v);
            if !(unit(c.x) && unit(c.y) && unit(c.w) && unit(c.h)) || c.w <= 0.0 || c.h <= 0.0 {
                return Err("crop is fractions 0..1 of the page".into());
            }
        }
        Ok(())
    }
}

/// `GET /api/manuscripts/{m}/compositions`
pub(crate) async fn list_compositions(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let recs = blocking(move || store.list_records(COLLECTION_COMPOSITION, &m, None)).await?;
    Ok(Json(recs.into_iter().map(|r| json!({"key": r.key, "version": r.version, "author": r.author, "ts_ms": r.ts_ms, "data": r.body})).collect()))
}

/// `PUT /api/manuscripts/{m}/compositions/{key}`
pub(crate) async fn put_composition(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&key, "composition id")?;
    require_manuscript(&state.store, &m).await?;
    let c: Composition = parse(body)?;
    c.validate().map_err(ApiError::BadRequest)?;
    if let Some(crop) = &c.crop {
        crate::routes_library::require_page(&state.store, &m, &crop.page).await?;
    }
    let data = serde_json::to_value(&c).map_err(|e| ApiError::internal("composition", e))?;
    Ok(Json(put(&state, author, COLLECTION_COMPOSITION, m, key, data).await?))
}

/// A composition in words, for the assistant.
pub(crate) async fn composition_text(state: &AppState, m: &str, key: &str) -> ApiResult<String> {
    let (store, mm, kk) = (state.store.clone(), m.to_string(), key.to_string());
    let (comp, symbols) = blocking(move || Ok((store.get_record(COLLECTION_COMPOSITION, &mm, &kk)?, store.list_records(COLLECTION_SYMBOL, &mm, None)?))).await?;
    let comp = comp.ok_or_else(|| ApiError::not_found("no such composition"))?;
    let b = &comp.body;
    let mut out = format!("Symbol Lab composition \"{}\"", b["name"].as_str().unwrap_or(key));
    if let Some(n) = b["notes"].as_str().filter(|n| !n.is_empty()) {
        out.push_str(&format!("\nNotes: {n}"));
    }
    if let Some(c) = b["crop"].as_object() {
        out.push_str(&format!("\nCompared with a crop of page {} at {:.0}% across, {:.0}% down ({:.0}% x {:.0}% of the page).",
            c["page"].as_str().unwrap_or("?"), c["x"].as_f64().unwrap_or(0.0) * 100.0, c["y"].as_f64().unwrap_or(0.0) * 100.0,
            c["w"].as_f64().unwrap_or(0.0) * 100.0, c["h"].as_f64().unwrap_or(0.0) * 100.0));
    }
    out.push_str("\nLayers, bottom to top:");
    for l in b["layers"].as_array().into_iter().flatten() {
        let key = l["symbol"].as_str().unwrap_or("");
        let name = symbols.iter().find(|s| s.key == key).and_then(|s| s.body["name"].as_str()).unwrap_or(key);
        out.push_str(&format!(
            "\n- {name} ({key}) at ({:.0}, {:.0}), scale {:.2}, rotated {:.0} deg{}{}",
            l["x"].as_f64().unwrap_or(0.0), l["y"].as_f64().unwrap_or(0.0), l["scale"].as_f64().unwrap_or(1.0), l["rotation"].as_f64().unwrap_or(0.0),
            if l["flip_x"] == json!(true) { ", mirrored" } else { "" },
            if l["flip_y"] == json!(true) { ", flipped" } else { "" },
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_checks() {
        assert!(check_svg("<svg viewBox=\"0 0 10 10\"><path d=\"M0 0L10 10\"/></svg>").is_ok());
        assert!(check_svg("<?xml version=\"1.0\"?>\n<svg><use href=\"#a\"/></svg>").is_ok());
        for bad in [
            "<html/>",
            "<svg><script>alert(1)</script></svg>",
            "<svg onload=\"x()\"/>",
            "<svg><a href=\"https://evil\">x</a></svg>",
            "<svg><image href='javascript:x'/></svg>",
            "<svg><foreignObject/></svg>",
        ] {
            assert!(check_svg(bad).is_err(), "{bad}");
        }
        assert!(check_svg(&format!("<svg>{}</svg>", "x".repeat(MAX_SVG))).is_err());
        // words that merely contain "on" are fine
        assert!(check_svg("<svg><g class=\"onion\" data-x=\"1\"/></svg>").is_ok());
    }

    #[test]
    fn provenance_checks() {
        assert!(check_provenance(&json!({"citation": "x", "date_start": 1375, "flags": ["a"]})).is_ok());
        assert!(check_provenance(&json!("text")).is_err());
        assert!(check_provenance(&json!([1])).is_err());
        assert!(check_provenance(&json!({"citation": "x".repeat(MAX_PROVENANCE_STR + 1)})).is_err());
        assert!(check_provenance(&json!({"flags": vec!["f"; MAX_PROVENANCE_FLAGS + 1]})).is_err());
        assert!(check_provenance(&json!({"flags": "nope"})).is_err());
        let many: serde_json::Map<String, Value> = (0..40).map(|i| (format!("k{i}"), json!("y".repeat(900)))).collect();
        assert!(check_provenance(&Value::Object(many)).is_err());
    }
}

// --------------------------------------------------------------- equations

const COLLECTION_EQUATION: &str = "equation";

/// One term of an equation: a symbol, a page crop, a saved composition, or an empty slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Term {
    /// `symbol` (ref = set:id), `composition` (ref = key), `crop` (crop set), or `empty`.
    kind: String,
    #[serde(default)]
    r#ref: Option<String>,
    #[serde(default)]
    crop: Option<Crop>,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default)]
    rotation: f64,
    #[serde(default)]
    flip_x: bool,
    #[serde(default)]
    flip_y: bool,
    #[serde(default = "one")]
    opacity: f64,
    /// Offset in the shared frame, in canvas units.
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
    /// Drawing order in the preview: higher is drawn later (on top).
    #[serde(default)]
    z: i64,
    /// Human-readable copies written at save time, so a saved equation says what was used.
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    date: Option<String>,
}

impl Term {
    fn validate(&self) -> Result<(), String> {
        let ok_ref = |r: &Option<String>| r.as_deref().is_some_and(valid_key);
        match self.kind.as_str() {
            "symbol" | "composition" if !ok_ref(&self.r#ref) => return Err(format!("{} term needs a ref", self.kind)),
            "crop" if self.crop.is_none() => return Err("crop term needs a crop".into()),
            "symbol" | "composition" | "crop" | "empty" => {}
            other => return Err(format!("unknown term kind {other:?}")),
        }
        if [&self.label, &self.set_name, &self.date].iter().any(|v| v.as_ref().is_some_and(|v| v.len() > 400)) {
            return Err("label, set_name and date are at most 400 bytes".into());
        }
        let finite = [self.scale, self.rotation, self.opacity, self.dx, self.dy].iter().all(|v| v.is_finite());
        if !finite || !(0.01..=100.0).contains(&self.scale) || !(0.0..=1.0).contains(&self.opacity) {
            return Err("bad term transform".into());
        }
        if let Some(c) = &self.crop {
            let unit = |v: f64| (0.0..=1.0).contains(&v);
            if !(unit(c.x) && unit(c.y) && unit(c.w) && unit(c.h)) || c.w <= 0.0 || c.h <= 0.0 {
                return Err("crop is fractions 0..1 of the page".into());
            }
        }
        Ok(())
    }
}

/// `left[0] op[0] left[1] op[1] … = result`; `op` is "+" or "→".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Equation {
    name: String,
    #[serde(default)]
    notes: String,
    left: Vec<Term>,
    #[serde(default)]
    ops: Vec<String>,
    #[serde(default)]
    result: Option<Term>,
    #[serde(default)]
    overlay_opacity: Option<f64>,
}

impl Equation {
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 120 || self.notes.len() > 20_000 {
            return Err("name 1-120 bytes, notes up to 20000".into());
        }
        if self.left.is_empty() || self.left.len() > 30 {
            return Err("1-30 terms on the left".into());
        }
        if self.ops.len() != self.left.len() - 1 || self.ops.iter().any(|o| o != "+" && o != "→") {
            return Err("ops: one '+' or '→' between each pair of terms".into());
        }
        if self.overlay_opacity.is_some_and(|o| !(0.0..=1.0).contains(&o)) {
            return Err("overlay_opacity is 0..1".into());
        }
        self.left.iter().chain(self.result.iter()).try_for_each(Term::validate)
    }
}

/// `GET /api/manuscripts/{m}/equations`
pub(crate) async fn list_equations(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let recs = blocking(move || store.list_records(COLLECTION_EQUATION, &m, None)).await?;
    Ok(Json(recs.into_iter().map(|r| json!({"key": r.key, "version": r.version, "author": r.author, "ts_ms": r.ts_ms, "data": r.body})).collect()))
}

/// `PUT /api/manuscripts/{m}/equations/{key}`
pub(crate) async fn put_equation(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&key, "equation id")?;
    require_manuscript(&state.store, &m).await?;
    let e: Equation = parse(body)?;
    e.validate().map_err(ApiError::BadRequest)?;
    for c in e.left.iter().chain(e.result.iter()).filter_map(|t| t.crop.as_ref()) {
        crate::routes_library::require_page(&state.store, &m, &c.page).await?;
    }
    let data = serde_json::to_value(&e).map_err(|e| ApiError::internal("equation", e))?;
    Ok(Json(put(&state, author, COLLECTION_EQUATION, m, key, data).await?))
}

/// An equation in words, for the assistant.
pub(crate) async fn equation_text(state: &AppState, m: &str, key: &str) -> ApiResult<String> {
    let (store, mm, kk) = (state.store.clone(), m.to_string(), key.to_string());
    let (eq, symbols, sets) = blocking(move || {
        Ok((store.get_record(COLLECTION_EQUATION, &mm, &kk)?, store.list_records(COLLECTION_SYMBOL, &mm, None)?, store.list_records(COLLECTION_SET, &mm, None)?))
    })
    .await?;
    let eq = eq.ok_or_else(|| ApiError::not_found("no such equation"))?;
    let describe = |t: &Value| -> String {
        let r = t["ref"].as_str().unwrap_or("");
        let base = match t["kind"].as_str() {
            Some("symbol") => {
                let s = symbols.iter().find(|s| s.key == r);
                let set = r.split(':').next().and_then(|id| sets.iter().find(|x| x.key == id)).and_then(|x| x.body["name"].as_str()).unwrap_or("");
                let name = s.and_then(|s| s.body["name"].as_str()).unwrap_or(r);
                let date = s.and_then(|s| s.body["tags"].as_array()).and_then(|t| t.iter().filter_map(|x| x.as_str()).find(|x| x.starts_with("date:"))).unwrap_or("");
                format!("{name} [{set}{}{}]", if date.is_empty() { "" } else { "; " }, date)
            }
            Some("composition") => format!("composition {r}"),
            Some("crop") => format!("crop of page {}", t["crop"]["page"].as_str().unwrap_or("?")),
            _ => "(empty)".to_string(),
        };
        let mut tf = Vec::new();
        if t["rotation"].as_f64().is_some_and(|v| v != 0.0) { tf.push(format!("rotated {:.0} deg", t["rotation"].as_f64().unwrap())); }
        if t["flip_x"] == json!(true) { tf.push("mirrored".into()); }
        if t["flip_y"] == json!(true) { tf.push("flipped".into()); }
        if t["scale"].as_f64().is_some_and(|v| (v - 1.0).abs() > 1e-6) { tf.push(format!("scale {:.2}", t["scale"].as_f64().unwrap())); }
        if tf.is_empty() { base } else { format!("{base} ({})", tf.join(", ")) }
    };
    let b = &eq.body;
    let mut out = format!("Symbol Lab equation \"{}\": ", b["name"].as_str().unwrap_or(key));
    for (i, t) in b["left"].as_array().into_iter().flatten().enumerate() {
        if i > 0 {
            out.push_str(&format!(" {} ", b["ops"][i - 1].as_str().unwrap_or("+")));
        }
        out.push_str(&describe(t));
    }
    out.push_str(" = ");
    out.push_str(&if b["result"].is_null() { "(no result yet)".to_string() } else { describe(&b["result"]) });
    if let Some(n) = b["notes"].as_str().filter(|n| !n.is_empty()) {
        out.push_str(&format!("\nNotes: {n}"));
    }
    Ok(out)
}
