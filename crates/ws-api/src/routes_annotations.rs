//! Annotation routes. The author is always the caller's [`Identity`].
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::AppState;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use ws_core::{Annotation, AnnotationKind, NewAnnotation, Region};

/// A `NewAnnotation` as clients send it. The path names the manuscript and
/// page, so those two are optional here; if given they must agree with the
/// path. There is no author field: unknown keys, `author` included, are ignored.
#[derive(Debug, Deserialize)]
pub(crate) struct CreateBody {
    manuscript: Option<String>,
    page: Option<String>,
    region: Option<Region>,
    kind: AnnotationKind,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
    parent: Option<i64>,
    /// Template fields: a JSON object.
    #[serde(default)]
    fields: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateBody {
    body: Option<String>,
    status: Option<String>,
    tags: Option<Vec<String>>,
    #[serde(default)]
    fields: Option<serde_json::Value>,
}

/// Template fields must be a small JSON object.
fn check_fields(f: &Option<serde_json::Value>) -> ApiResult<()> {
    match f {
        None => Ok(()),
        Some(v) if v.is_object() && v.to_string().len() <= 16 * 1024 => Ok(()),
        Some(_) => Err(ApiError::BadRequest("fields must be a JSON object of at most 16 KB".into())),
    }
}

pub(crate) async fn list(
    State(state): State<AppState>,
    Path((m, p)): Path<(String, String)>,
) -> ApiResult<Json<Vec<Annotation>>> {
    require_page(&state.store, &m, &p).await?;
    let store = state.store;
    Ok(Json(blocking(move || store.list_annotations(&m, &p)).await?))
}

pub(crate) async fn create(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, p)): Path<(String, String)>,
    body: Result<Json<CreateBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Annotation>)> {
    let Json(body) = body?;
    let current = require_page(&state.store, &m, &p).await?.image.sha256;
    for (field, given, expected) in [("manuscript", &body.manuscript, &m), ("page", &body.page, &p)] {
        if given.as_ref().is_some_and(|g| g != expected) {
            return Err(ApiError::BadRequest(format!("{field} in the body does not match the URL")));
        }
    }
    if let Some(region) = &body.region {
        region.validate().map_err(|e| ApiError::BadRequest(e.to_string()))?;
        // Coordinates only mean something on the image they were drawn on.
        if region.image != current {
            return Err(ApiError::StaleImage { current });
        }
    }
    check_fields(&body.fields)?;
    let new = NewAnnotation {
        manuscript: m,
        page: p,
        region: body.region,
        kind: body.kind,
        body: body.body,
        tags: body.tags,
        parent: body.parent,
        fields: body.fields,
    };
    let store = state.store;
    let (annotation, event) = blocking(move || store.create_annotation(&new, &author)).await?;
    // No subscribers is not an error: the event is already in the log.
    let _ = state.bus.send(event);
    Ok((StatusCode::CREATED, Json(annotation)))
}

pub(crate) async fn update(
    State(state): State<AppState>,
    Identity(author): Identity,
    id: Result<Path<i64>, PathRejection>,
    body: Result<Json<UpdateBody>, JsonRejection>,
) -> ApiResult<Json<Annotation>> {
    let Path(id) = id?;
    let Json(body) = body?;
    check_fields(&body.fields)?;
    let store = state.store;
    let (annotation, event) =
        blocking(move || store.update_annotation_fields(id, body.body, body.status, body.tags, body.fields, &author)).await?;
    let _ = state.bus.send(event);
    Ok(Json(annotation))
}
