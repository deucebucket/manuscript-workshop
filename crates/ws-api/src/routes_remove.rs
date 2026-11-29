//! Removing a manuscript (browser listener only): a preview that says what
//! goes and what stays, then a `DELETE` that needs the token the preview gave.
use crate::auth::Identity;
use crate::error::{ApiError, ApiResult};
use crate::routes_import::blocking;
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) async fn remove_preview(State(state): State<AppState>, Identity(author): Identity, Path(m): Path<String>) -> ApiResult<Json<Value>> {
    let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
    Ok(Json(blocking(move || imp.remove_preview(&m, &owner)).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ConfirmQuery {
    confirm: Option<String>,
}

pub(crate) async fn remove(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    Query(q): Query<ConfirmQuery>,
) -> ApiResult<Json<Value>> {
    let confirm = q.confirm.filter(|c| !c.is_empty()).ok_or_else(|| {
        ApiError::Forbidden("a confirm token is required: GET /api/manuscripts/<m>/remove-preview first".into())
    })?;
    let imp = state.importer.clone();
    let report = blocking(move || imp.remove(&m, &confirm, &author)).await?;
    Ok(Json(json!({ "removed": report })))
}
