//! Reading connections layer: persistent cropped items, tags, per-item transforms,
//! and bidirectional item-to-item / item-to-page links.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::routes_symbols::{key_ok, parse, require_manuscript};
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ws_core::valid_key;
use ws_store::{Record, RecordWrite};

pub const COLLECTION_ITEM: &str = "item";
pub const COLLECTION_LINK: &str = "item_link";
/// Items may carry a compact PNG/JPEG/WebP data URL thumbnail.
pub const MAX_ITEM_BODY_BYTES: usize = 512 * 1024;
const MAX_THUMBNAIL_BYTES: usize = 360 * 1024;

pub(crate) fn item_body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(MAX_ITEM_BODY_BYTES)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CropBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl CropBox {
    fn validate(&self) -> Result<(), String> {
        let vals = [self.x, self.y, self.w, self.h];
        if !vals.iter().all(|v| v.is_finite()) {
            return Err("crop box coordinates must be finite".into());
        }
        if self.x < 0.0 || self.y < 0.0 || self.w <= 0.0 || self.h <= 0.0 || self.x + self.w > 1.0001 || self.y + self.h > 1.0001 {
            return Err("crop box must be normalized within 0..1 with positive width and height".into());
        }
        Ok(())
    }
}

fn default_contrast() -> f64 {
    1.0
}

fn default_filter() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemTransform {
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub invert: bool,
    #[serde(default)]
    pub mirror: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default = "default_contrast")]
    pub contrast: f64,
    #[serde(default = "default_filter")]
    pub filter: String,
}

impl Default for ItemTransform {
    fn default() -> Self {
        Self {
            rotation: 0.0,
            invert: false,
            mirror: false,
            flip_v: false,
            contrast: 1.0,
            filter: "normal".to_string(),
        }
    }
}

impl ItemTransform {
    fn validate(&self) -> Result<(), String> {
        if !self.rotation.is_finite() || !(-360.0..=360.0).contains(&self.rotation) {
            return Err("rotation must be between -360 and 360 degrees".into());
        }
        if !self.contrast.is_finite() || !(0.25..=5.0).contains(&self.contrast) {
            return Err("contrast must be between 0.25 and 5.0".into());
        }
        if self.filter.len() > 40 {
            return Err("filter name is at most 40 bytes".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedItem {
    pub title: String,
    pub page: String,
    #[serde(rename = "box")]
    pub crop_box: CropBox,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub transform: ItemTransform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

impl SavedItem {
    fn normalize_and_validate(&mut self) -> Result<(), String> {
        self.title = self.title.trim().to_string();
        if self.title.is_empty() || self.title.len() > 160 {
            return Err("title must be 1-160 bytes".into());
        }
        if self.notes.len() > 20_000 {
            return Err("notes are at most 20000 bytes".into());
        }
        self.crop_box.validate()?;
        self.transform.validate()?;
        // Trim & deduplicate tags while preserving order.
        let mut clean_tags = Vec::new();
        for t in &self.tags {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.len() > 64 {
                return Err("each tag is at most 64 bytes".into());
            }
            if !clean_tags.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
                clean_tags.push(trimmed.to_string());
            }
        }
        if clean_tags.len() > 40 {
            return Err("at most 40 tags per item".into());
        }
        self.tags = clean_tags;
        if let Some(thumb) = &self.thumbnail {
            if thumb.len() > MAX_THUMBNAIL_BYTES {
                return Err(format!("thumbnail exceeds {MAX_THUMBNAIL_BYTES} bytes"));
            }
            let ok_prefix = thumb.starts_with("data:image/png;base64,")
                || thumb.starts_with("data:image/jpeg;base64,")
                || thumb.starts_with("data:image/webp;base64,");
            if !ok_prefix {
                return Err("thumbnail must be a PNG, JPEG, or WebP data URL".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemLink {
    pub from_kind: String,
    pub from_key: String,
    pub to_kind: String,
    pub to_key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub notes: String,
}

impl ItemLink {
    fn normalize_and_validate(&mut self) -> Result<(), String> {
        for (which, kind, key) in [
            ("from", &self.from_kind, &self.from_key),
            ("to", &self.to_kind, &self.to_key),
        ] {
            if kind != "item" && kind != "page" {
                return Err(format!("{which}_kind must be 'item' or 'page'"));
            }
            if key.trim().is_empty() || key.len() > 160 {
                return Err(format!("{which}_key must be 1-160 bytes"));
            }
            if kind == "item" && !valid_key(key) {
                return Err(format!("{which}_key is not a valid item key"));
            }
        }
        if self.from_kind == self.to_kind && self.from_key == self.to_key {
            return Err("cannot link an item or page to itself".into());
        }
        self.label = self.label.trim().to_string();
        if self.label.len() > 240 {
            return Err("label is at most 240 bytes".into());
        }
        if self.notes.len() > 4_000 {
            return Err("notes are at most 4000 bytes".into());
        }
        Ok(())
    }
}

fn record_view(r: Record) -> Value {
    json!({
        "key": r.key,
        "page": r.page,
        "version": r.version,
        "author": r.author,
        "ts_ms": r.ts_ms,
        "data": r.body,
    })
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListItemsQuery {
    page: Option<String>,
    tag: Option<String>,
}

/// `GET /api/manuscripts/{m}/items[?page=...&tag=...]`
pub(crate) async fn list_items(
    State(state): State<AppState>,
    Path(m): Path<String>,
    Query(q): Query<ListItemsQuery>,
) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let page_filter = q.page.filter(|s| !s.is_empty());
    let mut recs = blocking(move || store.list_records(COLLECTION_ITEM, &m, page_filter.as_deref())).await?;
    if let Some(tag) = q.tag.map(|t| t.trim().to_ascii_lowercase()).filter(|t| !t.is_empty()) {
        recs.retain(|r| {
            r.body["tags"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&tag))))
        });
    }
    recs.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms).then_with(|| a.key.cmp(&b.key)));
    Ok(Json(recs.into_iter().map(record_view).collect()))
}

/// `GET /api/manuscripts/{m}/items/{key}`
pub(crate) async fn get_item(
    State(state): State<AppState>,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    key_ok(&key, "item id")?;
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let rec = blocking(move || store.get_record(COLLECTION_ITEM, &m, &key))
        .await?
        .ok_or_else(|| ApiError::not_found("no such item"))?;
    Ok(Json(record_view(rec)))
}

/// `PUT /api/manuscripts/{m}/items/{key}`
pub(crate) async fn put_item(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&key, "item id")?;
    require_manuscript(&state.store, &m).await?;
    let mut item: SavedItem = parse(body)?;
    item.normalize_and_validate().map_err(ApiError::BadRequest)?;
    require_page(&state.store, &m, &item.page).await?;
    let page = item.page.clone();
    let data = serde_json::to_value(&item).map_err(|e| ApiError::internal("item", e))?;
    let store = state.store.clone();
    let (rec, ev) = blocking(move || {
        store.put_record(
            &RecordWrite {
                collection: COLLECTION_ITEM,
                manuscript: &m,
                key: &key,
                page: Some(&page),
                body: data,
            },
            &author,
        )
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(Json(record_view(rec)))
}

/// `DELETE /api/manuscripts/{m}/items/{key}` (also cleans up links referencing this item).
pub(crate) async fn delete_item(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    key_ok(&key, "item id")?;
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let (m_del, k_del, a_del) = (m.clone(), key.clone(), author.clone());
    let evs = blocking(move || {
        let mut out = Vec::new();
        if let Some(ev) = store.delete_record(COLLECTION_ITEM, &m_del, &k_del, &a_del)? {
            out.push(ev);
        }
        let links = store.list_records(COLLECTION_LINK, &m_del, None)?;
        for lk in links {
            let from_hit = lk.body["from_kind"] == "item" && lk.body["from_key"] == k_del;
            let to_hit = lk.body["to_kind"] == "item" && lk.body["to_key"] == k_del;
            if from_hit || to_hit {
                if let Some(ev) = store.delete_record(COLLECTION_LINK, &m_del, &lk.key, &a_del)? {
                    out.push(ev);
                }
            }
        }
        Ok(out)
    })
    .await?;
    for ev in evs {
        let _ = state.bus.send(ev);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListLinksQuery {
    item: Option<String>,
    page: Option<String>,
}

/// `GET /api/manuscripts/{m}/links[?item=...&page=...]`
/// Bidirectional: matches links where the queried item or page is either `from` or `to`.
pub(crate) async fn list_links(
    State(state): State<AppState>,
    Path(m): Path<String>,
    Query(q): Query<ListLinksQuery>,
) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    let mut recs = blocking(move || store.list_records(COLLECTION_LINK, &m, None)).await?;
    if let Some(item_key) = q.item.filter(|s| !s.is_empty()) {
        recs.retain(|r| {
            (r.body["from_kind"] == "item" && r.body["from_key"] == item_key)
                || (r.body["to_kind"] == "item" && r.body["to_key"] == item_key)
        });
    }
    if let Some(page_id) = q.page.filter(|s| !s.is_empty()) {
        recs.retain(|r| {
            (r.body["from_kind"] == "page" && r.body["from_key"] == page_id)
                || (r.body["to_kind"] == "page" && r.body["to_key"] == page_id)
        });
    }
    recs.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms).then_with(|| a.key.cmp(&b.key)));
    Ok(Json(recs.into_iter().map(record_view).collect()))
}

async fn require_endpoint(state: &AppState, m: &str, kind: &str, key: &str) -> ApiResult<()> {
    if kind == "page" {
        require_page(&state.store, m, key).await?;
        Ok(())
    } else {
        let (store, mm, kk) = (state.store.clone(), m.to_string(), key.to_string());
        let exists = blocking(move || store.get_record(COLLECTION_ITEM, &mm, &kk)).await?.is_some();
        if exists {
            Ok(())
        } else {
            Err(ApiError::not_found(format!("no such item {key:?}")))
        }
    }
}

/// `PUT /api/manuscripts/{m}/links/{key}`
pub(crate) async fn put_link(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    key_ok(&key, "link id")?;
    require_manuscript(&state.store, &m).await?;
    let mut link: ItemLink = parse(body)?;
    link.normalize_and_validate().map_err(ApiError::BadRequest)?;
    require_endpoint(&state, &m, &link.from_kind, &link.from_key).await?;
    require_endpoint(&state, &m, &link.to_kind, &link.to_key).await?;
    let data = serde_json::to_value(&link).map_err(|e| ApiError::internal("item_link", e))?;
    let store = state.store.clone();
    let (rec, ev) = blocking(move || {
        store.put_record(
            &RecordWrite {
                collection: COLLECTION_LINK,
                manuscript: &m,
                key: &key,
                page: None,
                body: data,
            },
            &author,
        )
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(Json(record_view(rec)))
}

/// `DELETE /api/manuscripts/{m}/links/{key}`
pub(crate) async fn delete_link(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, key)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    key_ok(&key, "link id")?;
    require_manuscript(&state.store, &m).await?;
    let store = state.store.clone();
    if let Some(ev) = blocking(move || store.delete_record(COLLECTION_LINK, &m, &key, &author)).await? {
        let _ = state.bus.send(ev);
    }
    Ok(StatusCode::NO_CONTENT)
}
