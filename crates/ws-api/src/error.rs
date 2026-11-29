//! API errors, rendered as `{"error": "<message>"}`.
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use ws_store::StoreError;

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    /// The `Host` is not one this listener answers to.
    HostNotAllowed,
    /// A write from a web page of another origin.
    BadOrigin,
    PayloadTooLarge,
    UnsupportedMediaType,
    NotFound(String),
    BadRequest(String),
    /// The caller may not change this record.
    Forbidden(String),
    /// The record changed under a conditional write.
    Conflict(String),
    /// A region was drawn on an image version the page no longer has.
    StaleImage { current: String },
    /// Details are logged where the error is made; the client gets a fixed message.
    Internal,
    /// Too many requests of this kind are running; try again shortly (503).
    Busy(String),
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub(crate) fn not_found(what: impl Into<String>) -> ApiError {
        ApiError::NotFound(what.into())
    }

    /// Log an unexpected failure and hide it from the client.
    pub(crate) fn internal(context: &str, err: impl std::fmt::Display) -> ApiError {
        tracing::error!("{context}: {err}");
        ApiError::Internal
    }
}

impl ApiError {
    /// The message a client is shown.
    pub(crate) fn message(&self) -> String {
        match self {
            ApiError::NotFound(m) | ApiError::BadRequest(m) | ApiError::Forbidden(m) | ApiError::Conflict(m) | ApiError::Busy(m) => m.clone(),
            ApiError::PayloadTooLarge => "request body too large".into(),
            other => format!("{other:?}"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            ApiError::StaleImage { current } => {
                let body = json!({ "error": "stale_image", "current": current });
                return (StatusCode::CONFLICT, Json(body)).into_response();
            }
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized".to_string()),
            ApiError::HostNotAllowed => (StatusCode::MISDIRECTED_REQUEST, "host not allowed".to_string()),
            ApiError::BadOrigin => (StatusCode::FORBIDDEN, "bad_origin".to_string()),
            ApiError::PayloadTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "request body too large".to_string()),
            ApiError::UnsupportedMediaType => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected content-type: application/json".to_string())
            }
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m),
            ApiError::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string()),
            ApiError::Busy(m) => (StatusCode::SERVICE_UNAVAILABLE, m),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> ApiError {
        match e {
            StoreError::NotFound(m) => ApiError::NotFound(format!("not found: {m}")),
            StoreError::Invalid(m) => ApiError::BadRequest(m),
            StoreError::Conflict(m) => ApiError::Conflict(m),
            other => ApiError::internal("store", other),
        }
    }
}

impl From<JsonRejection> for ApiError {
    /// 413 over the body cap, 415 without a JSON content type, and 400
    /// for a body that is not the JSON the route takes.
    fn from(e: JsonRejection) -> ApiError {
        match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge,
            StatusCode::UNSUPPORTED_MEDIA_TYPE => ApiError::UnsupportedMediaType,
            _ => ApiError::BadRequest(e.body_text()),
        }
    }
}

impl From<PathRejection> for ApiError {
    fn from(e: PathRejection) -> ApiError {
        ApiError::BadRequest(e.body_text())
    }
}

/// Run a synchronous store call off the async threads.
pub(crate) async fn blocking<T, F>(f: F) -> ApiResult<T>
where
    F: FnOnce() -> ws_store::Result<T> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(result) => Ok(result?),
        Err(join) => Err(ApiError::internal("store task", join)),
    }
}

/// Fallback for unknown paths.
pub(crate) async fn unknown_route() -> ApiError {
    ApiError::not_found("no such route")
}
