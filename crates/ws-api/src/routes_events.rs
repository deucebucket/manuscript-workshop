//! The event feed for polling clients, and focus ("look here") requests.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::AppState;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use ws_core::{Event, Region};

/// Kind of the event a focus request appends.
pub const EVENT_FOCUS: &str = "focus";

/// Events returned by `GET /api/events` when `limit` is not given.
pub const DEFAULT_EVENTS_LIMIT: u32 = 100;
/// The most events one `GET /api/events` returns; a larger `limit` gets this many.
pub const MAX_EVENTS_LIMIT: u32 = 500;

#[derive(Debug, Deserialize)]
pub(crate) struct EventsQuery {
    /// Return events after this `seq`.
    #[serde(default)]
    since: u64,
    limit: Option<u64>,
    /// Only events of this kind (for example `font_vote`).
    kind: Option<String>,
}

/// What to look at. `region`, if given, is on the page's current image.
/// Unknown keys, `author` included, are ignored.
#[derive(Debug, Deserialize)]
pub(crate) struct FocusBody {
    manuscript: String,
    page: String,
    region: Option<Region>,
}

/// `GET /api/events?since=<seq>&limit=<n>`: events after `since`, oldest
/// first. To page, pass the last `seq` received as the next `since`.
pub(crate) async fn list(
    State(state): State<AppState>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> ApiResult<Json<Vec<Event>>> {
    let Query(query) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    if query.limit == Some(0) {
        return Err(ApiError::BadRequest("limit must be at least 1".to_string()));
    }
    let limit = query.limit.map_or(DEFAULT_EVENTS_LIMIT, |n| n.min(MAX_EVENTS_LIMIT.into()) as u32);
    // No event has a seq past i64::MAX, so nothing comes after one.
    let since = i64::try_from(query.since).unwrap_or(i64::MAX);
    let store = state.store;
    let kind = query.kind;
    Ok(Json(blocking(move || store.events_since_kind(since, limit, kind.as_deref())).await?))
}

/// `POST /api/focus`: ask every open viewer to look at a page, or at a
/// region of it. Nothing is stored but the event itself.
pub(crate) async fn focus(
    State(state): State<AppState>,
    Identity(author): Identity,
    body: Result<Json<FocusBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Event>)> {
    let Json(FocusBody { manuscript, page, region }) = body?;
    let current = require_page(&state.store, &manuscript, &page).await?.image.sha256;
    if let Some(region) = &region {
        region.validate().map_err(|e| ApiError::BadRequest(e.to_string()))?;
        // Coordinates only mean something on the image they were drawn on.
        if region.image != current {
            return Err(ApiError::StaleImage { current });
        }
    }
    let payload = json!({ "manuscript": manuscript, "page": page, "region": region });
    let store = state.store;
    let event = blocking(move || store.append_event(&author, EVENT_FOCUS, payload)).await?;
    // No subscribers is not an error: the event is already in the log.
    let _ = state.bus.send(event.clone());
    Ok((StatusCode::CREATED, Json(event)))
}
