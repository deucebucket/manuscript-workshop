//! Overlay layers for reading: the page's layer list (no bodies decoded), one record with an
//! ETag, and the merged binary form (WSOV) shared with the native app. Writes stay in
//! `routes_research`.
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::AppState;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use ws_core::{valid_key, OverlayLayer, COLLECTION_OVERLAY};

fn layer_of(key: &str) -> String {
    key.rsplit_once('@').map_or(key, |(l, _)| l).to_string()
}

pub(crate) fn check_layer(layer: &str) -> ApiResult<()> {
    if valid_key(layer) && !layer.contains('@') {
        Ok(())
    } else {
        Err(ApiError::BadRequest("layer must be 1-128 of A-Z a-z 0-9 . _ : -".into()))
    }
}

/// True when `If-None-Match` names `etag` (or `*`).
pub(crate) fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| { let t = t.trim(); t == "*" || t == etag || t.trim_start_matches("W/") == etag.trim_start_matches("W/") }))
}

pub(crate) fn with_etag(mut res: Response, etag: &str) -> Response {
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(etag) {
        h.insert(header::ETAG, v);
    }
    // Always revalidate: the tag changes with every write.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    res
}

pub(crate) fn unchanged(etag: &str) -> Response {
    with_etag(StatusCode::NOT_MODIFIED.into_response(), etag)
}

/// `GET .../pages/{p}/overlays`: what layers the page has, without their items. Read from
/// SQLite without decoding the (megabyte) bodies.
pub(crate) async fn page_overlays(State(state): State<AppState>, Path((m, p)): Path<(String, String)>) -> ApiResult<Json<Vec<Value>>> {
    require_page(&state.store, &m, &p).await?;
    let store = state.store.clone();
    let metas = blocking(move || store.list_page_record_meta(COLLECTION_OVERLAY, &m, &p, &["label", "width", "height", "source_version"], &["items"])).await?;
    Ok(Json(
        metas
            .into_iter()
            .map(|r| {
                json!({
                    "layer": layer_of(&r.key), "label": r.fields["label"], "items": r.fields["items_len"].as_i64().unwrap_or(0),
                    "width": r.fields["width"], "height": r.fields["height"], "version": r.version, "author": r.author,
                    "source_version": r.fields["source_version"],
                })
            })
            .collect(),
    ))
}

/// `GET .../pages/{p}/overlays/{layer}`: the whole record, with an ETag of its version, so a
/// revisit costs a 304 instead of megabytes.
pub(crate) async fn get_page_overlay(
    State(state): State<AppState>,
    Path((m, p, layer)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    check_layer(&layer)?;
    require_page(&state.store, &m, &p).await?;
    let store = state.store.clone();
    let key = OverlayLayer::key(&layer, &p);
    let rec = blocking(move || store.get_record(COLLECTION_OVERLAY, &m, &key)).await?;
    let rec = rec.filter(|r| !r.deleted).ok_or_else(|| ApiError::not_found("no such overlay layer"))?;
    let etag = format!("W/\"ov-{}\"", rec.version);
    if not_modified(&headers, &etag) {
        return Ok(unchanged(&etag));
    }
    let mut v = rec.body;
    v["layer"] = json!(layer);
    v["version"] = json!(rec.version);
    v["author"] = json!(rec.author);
    Ok(with_etag(Json(v).into_response(), &etag))
}

/// `GET .../pages/{p}/overlays/{layer}/bin`: the layer with all its parts merged, in WSOV
/// (see `ws-overlay`), built once and cached on disk by record versions.
#[derive(serde::Deserialize)]
pub(crate) struct BinQuery {
    /// `0`: geometry only (item ids and info come from `/extra` when a tap needs them).
    extra: Option<String>,
}

pub(crate) async fn get_page_overlay_bin(
    State(state): State<AppState>,
    Path((m, p, layer)): Path<(String, String, String)>,
    axum::extract::Query(q): axum::extract::Query<BinQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    check_layer(&layer)?;
    require_page(&state.store, &m, &p).await?;
    let (store, cache) = (state.store.clone(), state.overlays.clone());
    let loaded = tokio::task::spawn_blocking(move || cache.load(&store, &m, &p, &layer))
        .await
        .map_err(|e| ApiError::internal("overlay task", e))?
        .map_err(|e| ApiError::internal("overlay cache", e))?
        .ok_or_else(|| ApiError::not_found("no such overlay layer"))?;
    let lean = q.extra.as_deref() == Some("0");
    let etag = format!("\"wsov-{}{}\"", loaded.tag, if lean { "-g" } else { "" });
    if not_modified(&headers, &etag) {
        return Ok(unchanged(&etag));
    }
    let bytes = if lean { ws_overlay::without_extra(&loaded.bytes).map_err(|e| ApiError::internal("overlay", e))? } else { loaded.bytes.as_ref().clone() };
    let body = axum::body::Body::from(bytes);
    let mut res = Response::new(body);
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(ws_overlay::MEDIA_TYPE));
    Ok(with_etag(res, &etag))
}

/// `GET .../pages/{p}/overlays/{layer}/extra`: item ids and info maps of the merged layer
/// (`{"ids": [...], "info": [...]}`), for a client that fetched the geometry alone.
pub(crate) async fn get_page_overlay_extra(
    State(state): State<AppState>,
    Path((m, p, layer)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    check_layer(&layer)?;
    require_page(&state.store, &m, &p).await?;
    let (store, cache) = (state.store.clone(), state.overlays.clone());
    let loaded = tokio::task::spawn_blocking(move || cache.load(&store, &m, &p, &layer))
        .await
        .map_err(|e| ApiError::internal("overlay task", e))?
        .map_err(|e| ApiError::internal("overlay cache", e))?
        .ok_or_else(|| ApiError::not_found("no such overlay layer"))?;
    let etag = format!("\"wsov-{}-x\"", loaded.tag);
    if not_modified(&headers, &etag) {
        return Ok(unchanged(&etag));
    }
    let extra = ws_overlay::extra_bytes(&loaded.bytes).map_err(|e| ApiError::internal("overlay", e))?.to_vec();
    let mut res = Response::new(axum::body::Body::from(extra));
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Ok(with_etag(res, &etag))
}
