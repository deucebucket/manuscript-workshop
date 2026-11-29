//! `GET /tiles/{m}/{p}/{version}/{*path}`: page tiles at a content-addressed URL.
//!
//! The version is the start of the page image's sha256, so a URL never changes meaning and the
//! response may be cached for good (`immutable`). `info.json` is rewritten so its `@id` is the
//! versioned base; tiles come from the shared tile cache (memory first, then disk). A request for
//! an old version is a 404, which makes the client fetch the page detail again.
use crate::error::{ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::static_files::is_plain_segment;
use crate::AppState;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue};
use axum::response::Response;

pub(crate) const PREFIX: &str = "/tiles";
const IMMUTABLE: &str = "private, max-age=31536000, immutable";

/// The versioned tile base of a page, when its pyramid is current.
pub(crate) fn versioned_base(state: &AppState, page: &ws_core::Page) -> Option<String> {
    state.tiles.original(page).ok().map(|i| format!("{PREFIX}/{}/{}/{}", page.manuscript, page.page, i.key.version))
}

pub(crate) async fn tile(State(state): State<AppState>, params: Result<Path<(String, String, String, String)>, PathRejection>) -> ApiResult<Response> {
    let not_found = || ApiError::not_found("no such tile");
    let Path((m, p, version, rest)) = params.map_err(|_| not_found())?;
    if !is_plain_segment(&m) || !is_plain_segment(&p) || !is_plain_segment(&version) {
        return Err(not_found());
    }
    // Recently seen pyramids are found in memory; otherwise the store says what the page's image is.
    let page = match state.tiles.original_cached(&m, &p, &version) {
        Some(_) => None,
        None => Some(require_page(&state.store, &m, &p).await.map_err(|_| not_found())?),
    };
    let tiles = state.tiles.clone();
    let res = tokio::task::spawn_blocking(move || -> Option<(axum::body::Bytes, &'static str)> {
        let info = match page {
            None => tiles.original_cached(&m, &p, &version)?,
            Some(page) => tiles.original(&page).ok()?,
        };
        if info.key.version != version {
            return None;
        }
        if rest == "info.json" {
            let id = format!("{PREFIX}/{m}/{p}/{version}");
            return Some((info.info_json_with_id(&id).into(), "application/json"));
        }
        tiles.tile_by_rel(&info, &rest).ok().map(|b| (axum::body::Bytes::from_owner(b), "image/jpeg"))
    })
    .await
    .map_err(|e| ApiError::internal("tile task", e))?;
    let (bytes, ctype) = res.ok_or_else(not_found)?;
    let mut r = Response::new(Body::from(bytes));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(IMMUTABLE));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(r)
}

/// Warm the neighbours of `page` (next and previous two) in the background.
pub(crate) fn prefetch_neighbours(state: &AppState, page: &ws_core::Page) {
    let (store, tiles, page) = (state.store.clone(), state.tiles.clone(), page.clone());
    tokio::task::spawn_blocking(move || {
        let Ok(pages) = store.list_pages(&page.manuscript) else { return };
        let Some(i) = pages.iter().position(|x| x.page == page.page) else { return };
        let infos: Vec<_> = ws_tiles::neighbours(&pages, i, 2).into_iter().filter_map(|p| tiles.original(p).ok()).collect();
        tiles.prefetch(infos);
    });
}
