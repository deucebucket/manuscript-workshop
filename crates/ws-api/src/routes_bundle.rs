//! `GET /api/manuscripts/{m}/pages/{p}/bundle`: everything a page turn needs in one response.
//!
//! ```json
//! {"page": <page detail>, "annotations": [...], "overlays": [...], "texts": [...],
//!  "counts": <page counts> | null}
//! ```
//!
//! Each part is the body of the route it stands for (`/pages/{p}`, `/annotations`, `/overlays`,
//! `/text`, `/counts`); a build with extras adds theirs (see `extras`). A part is `null` when
//! `GET /api/features` turns its view off; `?parts=annotations,overlays` asks for only the listed parts (the page detail
//! always comes) and the others are `null`. The response carries an `ETag` of its body and
//! `Cache-Control: private, no-cache`, so a revisit with `If-None-Match` costs a 304.
use crate::error::{ApiError, ApiResult};
use crate::routes_overlays::{not_modified, unchanged, with_etag};
use crate::{routes_annotations, routes_counts, routes_library, routes_overlays, routes_records, AppState};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The optional parts every build has, in response order.
const CORE_PARTS: [&str; 4] = ["annotations", "overlays", "texts", "counts"];

/// Every optional part of this build.
pub(crate) fn parts() -> Vec<&'static str> {
    #[allow(unused_mut)]
    let mut out = CORE_PARTS.to_vec();
    #[cfg(feature = "extras")]
    out.extend_from_slice(crate::extras::BUNDLE_PARTS);
    out
}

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
    let all = parts();
    let wanted: Vec<&str> = match q.parts.as_deref() {
        None => all.clone(),
        Some(list) => {
            let asked: Vec<&str> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if let Some(bad) = asked.iter().find(|a| !all.contains(a)) {
                return Err(ApiError::BadRequest(format!("unknown part {bad:?}; parts are {}", all.join(", "))));
            }
            asked
        }
    };
    // The page first: an unknown page is the same 404 as on every page route.
    let page = to_value(routes_library::get_page(State(state.clone()), Path((m.clone(), p.clone()))).await)?;
    let views = crate::routes_features::views(&state).await?;
    let on = |part: &str| wanted.contains(&part) && views.get(part).copied().unwrap_or(true);
    let at = || (State(state.clone()), Path((m.clone(), p.clone())));
    let (annotations, overlays, texts, counts) = tokio::join!(
        async { if on("annotations") { let (s, pp) = at(); to_value(routes_annotations::list(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("overlays") { let (s, pp) = at(); to_value(routes_overlays::page_overlays(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("texts") { let (s, pp) = at(); to_value(routes_records::page_text(s, pp).await).map(Some) } else { Ok(None) } },
        async { if on("counts") { let (s, pp) = at(); to_value(routes_counts::get_page(s, pp).await).map(Some) } else { Ok(None) } },
    );
    #[allow(unused_mut)]
    let mut body = json!({
        "page": page,
        "annotations": annotations?,
        "overlays": overlays?,
        "texts": texts?,
        "counts": counts?,
    });
    #[cfg(feature = "extras")]
    for part in crate::extras::BUNDLE_PARTS {
        let v = if on(part) { Some(to_value(crate::extras::bundle_part(state.clone(), m.clone(), p.clone(), part).await)?) } else { None };
        body[*part] = json!(v);
    }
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
