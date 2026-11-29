//! Read-only routes: manuscripts, pages and page detail.
use crate::error::{blocking, ApiError, ApiResult};
use crate::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;
use std::path::{Component, Path as FsPath, PathBuf};
use ws_core::{Manuscript, Page};
use ws_store::Store;

/// A page plus where its tiles and its original image are.
#[derive(Debug, Serialize)]
pub struct PageDetail {
    #[serde(flatten)]
    pub page: Page,
    /// IIIF image base, path-absolute; equal to the `@id` in its `info.json`.
    pub tiles_url: String,
    /// Absolute filesystem path of the original image, inside the library.
    pub original_path: PathBuf,
    /// The same tiles at a content-addressed URL that may be cached for good (`/tiles/<m>/<p>/<version>`);
    /// absent while the page's pyramid is missing or stale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiles_versioned: Option<String>,
}

/// The page, or the 404 every page-scoped route gives for an unknown
/// manuscript or page.
pub(crate) async fn require_page(store: &Store, m: &str, p: &str) -> ApiResult<Page> {
    let (store, m, p) = (store.clone(), m.to_string(), p.to_string());
    blocking(move || {
        let page = store.get_page(&m, &p)?;
        Ok(page.ok_or_else(|| ApiError::not_found(format!("no page {p:?} in manuscript {m:?}"))))
    })
    .await?
}

pub(crate) async fn list_manuscripts(State(state): State<AppState>) -> ApiResult<Json<Vec<Manuscript>>> {
    let store = state.store;
    Ok(Json(blocking(move || store.list_manuscripts()).await?))
}

/// A page in the page list, with its thumbnail.
#[derive(Debug, Serialize)]
pub struct PageEntry {
    #[serde(flatten)]
    pub page: Page,
    /// The smallest whole-page rendition at its versioned, cache-forever URL
    /// (`/tiles/<m>/<p>/<version>/full/<w>,/0/default.jpg`); absent while the pyramid is missing or stale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
}

/// The versioned thumbnail URL of a page whose pyramid is current: the smallest size its
/// `info.json` lists (the builder writes exactly those as files).
pub(crate) fn thumb_url(tiles: &ws_tiles::TileCache, page: &Page) -> Option<String> {
    let info = tiles.original(page).ok()?;
    let w = info.info_json["sizes"].as_array()?.iter().filter_map(|s| s["width"].as_u64()).min()?;
    let size = if w == u64::from(info.width) { "full".to_string() } else { format!("{w},") };
    let base = format!("{}/{}/{}/{}", crate::routes_tiles::PREFIX, page.manuscript, page.page, info.key.version);
    Some(format!("{base}/full/{size}/0/default.jpg"))
}

pub(crate) async fn list_pages(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<PageEntry>>> {
    let (store, tiles) = (state.store, state.tiles);
    let pages = blocking(move || {
        if !store.list_manuscripts()?.iter().any(|ms| ms.slug == m) {
            return Ok(Err(ApiError::not_found(format!("no manuscript {m:?}"))));
        }
        let pages = store.list_pages(&m)?;
        Ok(Ok(pages.into_iter().map(|page| PageEntry { thumb: thumb_url(&tiles, &page), page }).collect()))
    })
    .await??;
    Ok(Json(pages))
}

pub(crate) async fn get_page(
    State(state): State<AppState>,
    Path((m, p)): Path<(String, String)>,
) -> ApiResult<Json<PageDetail>> {
    let page = require_page(&state.store, &m, &p).await?;
    let original_path = original_path(&state.cfg.library_dir, &page.image.rel_path)?;
    let tiles_url = format!("/iiif/{}/{}", page.manuscript, page.page);
    let tiles_versioned = crate::routes_tiles::versioned_base(&state, &page);
    crate::routes_tiles::prefetch_neighbours(&state, &page);
    Ok(Json(PageDetail { page, tiles_url, original_path, tiles_versioned }))
}

/// `library_dir/rel_path`, absolute. A stored path that would leave the
/// library is a corrupt row, not something to hand out.
pub(crate) fn original_path(library_dir: &FsPath, rel_path: &str) -> ApiResult<PathBuf> {
    let rel = FsPath::new(rel_path);
    if rel_path.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(ApiError::internal("page image path leaves the library", rel_path));
    }
    std::path::absolute(library_dir.join(rel)).map_err(|e| ApiError::internal("library_dir", e))
}
