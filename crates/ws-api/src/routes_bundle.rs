//! `GET /api/manuscripts/{m}/pages/{p}/bundle`: everything a page turn needs in one response.
//!
//! ```json
//! {"page": <page detail>, "annotations": [...], "overlays": [...], "texts": [...],
//!  "counts": <page counts> | null, "tests": [...] | null}
//! ```
//!
//! Each part is the body of the route it stands for (`/pages/{p}`, `/annotations`, `/overlays`,
//! `/text`, `/counts`, `/tests`). `counts` and `tests` are `null` when `GET /api/features` turns
//! those views off; `?parts=annotations,overlays` asks for only the listed parts (the page detail
//! always comes) and the others are `null`. The response carries an `ETag` of its body and
//! `Cache-Control: private, no-cache`, so a revisit with `If-None-Match` costs a 304.
use crate::error::{ApiError, ApiResult};
use crate::routes_overlays::{not_modified, unchanged, with_etag};
use crate::{routes_annotations, routes_counts, routes_library, routes_overlays, routes_research, AppState};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The optional parts, in response order.
pub(crate) const PARTS: [&str; 5] = ["annotations", "overlays", "texts", "counts", "tests"];

#[derive(Debug, Deserialize)]
pub(crate) struct BundleQuery {
    parts: Option<String>,
}

fn to_value<T: serde::Serialize>(r: ApiResult<axum::Json<T>>) -> ApiResult<Value> {
    let axum::Json(v) = r?;
    serde_json::to_value(v).map_err(|e| ApiError::internal("bundle part", e))
}

pub(crate) async fn bundle(
    State(state): State<AppState>,
    Path((m, p)): Path<(String, String)>,
    Query(q): Query<BundleQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let wanted: Vec<&str> = match q.parts.as_deref() {
        None => PARTS.to_vec(),
        Some(list) => {
            let asked: Vec<&str> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if let Some(bad) = asked.iter().find(|a| !PARTS.contains(a)) {
                return Err(ApiError::BadRequest(format!("unknown part {bad:?}; parts are {}", PARTS.join(", "))));
            }
            asked
        }
    };
    // The page first: an unknown page is the same 404 as on every page route.
    let page = to_value(routes_library::get_page(State(state.clone()), Path((m.clone(), p.clone()))).await)?;
    let views = crate::routes_features::views(&state).await?;
    let on = |part: &str| wanted.contains(&part) && views.get(part).copied().unwrap_or(true);
    let at = || (State(state.clone()), Path((m.clone(), p.clone())));
    let (annotations, overlays, texts, counts, tests) = tokio::join!(
        async { if on("annotations") { let (s, pp) = at(); to_value(routes_annotations::list(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("overlays") { let (s, pp) = at(); to_value(routes_overlays::page_overlays(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("texts") { let (s, pp) = at(); to_value(routes_research::page_text(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("counts") { let (s, pp) = at(); to_value(routes_counts::get_page(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("tests") { let (s, pp) = at(); to_value(routes_research::page_tests(s, pp).await).map(Some) } else { Ok(None) } },
    );
    let body = json!({
        "page": page,
        "annotations": annotations?,
        "overlays": overlays?,
        "texts": texts?,
        "counts": counts?,
        "tests": tests?,
    });
    let bytes = serde_json::to_vec(&body).map_err(|e| ApiError::internal("bundle", e))?;
    let digest = Sha256::digest(&bytes);
    let etag = format!("\"b-{}\"", digest[..12].iter().map(|b| format!("{b:02x}")).collect::<String>());
    if not_modified(&headers, &etag) {
        return Ok(unchanged(&etag));
    }
    let mut res = bytes.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Ok(with_etag(res, &etag))
}
