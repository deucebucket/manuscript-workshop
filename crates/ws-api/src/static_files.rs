//! Files served from disk: IIIF tiles and the built web app.
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use std::path::Path as FsPath;
use tower::ServiceExt;
use tower_http::services::ServeFile;

/// One path segment that names a directory entry and nothing else.
pub(crate) fn is_plain_segment(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

/// Serve `root/rel` if it is a regular file that really is under `root`.
///
/// `rel` is used as it arrives, after the router's single
/// percent-decoding, and both checks run on that result:
///
/// 1. every segment must be a plain name, so `..` is refused however it
///    was spelled (`../`, `%2e%2e`, `..%2F`);
/// 2. the canonical file must lie under the canonical root, so a symlink
///    cannot lead out either.
///
/// `None` for anything else, with no hint of what exists outside.
pub(crate) async fn serve_under(root: &FsPath, rel: &str, req: Request) -> Option<Response> {
    if !rel.split('/').all(is_plain_segment) {
        return None;
    }
    let root = tokio::fs::canonicalize(root).await.ok()?;
    let file = tokio::fs::canonicalize(root.join(rel)).await.ok()?;
    if !file.starts_with(&root) || !tokio::fs::metadata(&file).await.ok()?.is_file() {
        return None;
    }
    match ServeFile::new(file).oneshot(req).await {
        Ok(res) => Some(res.map(Body::new)),
        Err(never) => match never {},
    }
}

/// `GET /iiif/{m}/{p}/{*path}`: a file under
/// `library_dir/manuscripts/<m>/tiles/<p>/`, held to [`serve_under`].
///
/// Tile paths are used as they arrive (`0,0,512,512/512,/0/default.jpg`):
/// commas and trailing-comma directory names are ordinary file-name bytes.
/// `m` and `p` must be plain names too.
pub(crate) async fn tile(
    State(state): State<AppState>,
    params: Result<Path<(String, String, String)>, PathRejection>,
    req: Request,
) -> ApiResult<Response> {
    let not_found = || ApiError::not_found("no such tile");
    let Path((m, p, rest)) = params.map_err(|_| not_found())?;
    if !is_plain_segment(&m) || !is_plain_segment(&p) {
        return Err(not_found());
    }
    let root = state.cfg.library_dir.join("manuscripts").join(&m).join("tiles").join(&p);
    serve_under(&root, &rest, req).await.ok_or_else(not_found)
}

/// `GET /`: the web app's entry page.
/// The entry page is revalidated on every load (`no-cache`), so a new deploy is picked up at once;
/// the hashed files under `assets/` never change and may be kept.
pub(crate) async fn web_index(State(state): State<AppState>, req: Request) -> ApiResult<Response> {
    let Some(mut res) = serve_under(&state.cfg.web_dist, "index.html", req).await else {
        return Ok(crate::auth_page::web_app_missing(&state.cfg));
    };
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(res)
}

/// `GET /{*path}`: a file of the built web app, held to [`serve_under`]
/// like a tile, so nothing linked into `web_dist` from outside is served.
pub(crate) async fn web_file(
    State(state): State<AppState>,
    path: Result<Path<String>, PathRejection>,
    req: Request,
) -> ApiResult<Response> {
    let not_found = || ApiError::not_found("not found");
    let Path(rel) = path.map_err(|_| not_found())?;
    let mut res = serve_under(&state.cfg.web_dist, &rel, req).await.ok_or_else(not_found)?;
    let policy = if rel.starts_with("assets/") { "private, max-age=31536000, immutable" } else { "no-cache" };
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
    Ok(res)
}
