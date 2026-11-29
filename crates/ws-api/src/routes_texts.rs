//! Importing a transcription into a manuscript: preview, then import under a layer name.
//!
//! The preview takes the file as the raw request body (`?format=` and
//! `?name=` optional), or `{"upload_id": ..}` for a CSV/TSV already uploaded.
//! It returns the format, the pages matched and sample lines, a suggestion when pages are left
//! over, and a `text_id` that the import then names; the text is kept here, not sent back.
//!
//! Alignment: by default pages are matched by label, image name, or order when the counts are
//! equal. `align` (`auto`, `order`, `map`), `start` (the manuscript page the first text page goes
//! to) and `map` (text page to manuscript page: an object in a JSON body, `a=b;c=d` or CSV text
//! in the query) choose another; the import takes them too, else uses the preview's.
use crate::auth::Identity;
use crate::error::{ApiError, ApiResult};
use crate::inbox::{self, FileKind};
use crate::routes_import::blocking;
use crate::AppState;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header::CONTENT_TYPE, HeaderMap};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use ws_texts::{AlignOptions, Format};

/// Body cap of the preview: exactly the largest text the importer reads. The body limit stops
/// reading at the cap, so an oversized text is never held in memory.
pub(crate) const MAX_TEXT_BODY: usize = ws_texts::MAX_INPUT_BYTES;
/// A JSON body (an upload id) is tiny.
const MAX_JSON_BODY: usize = 4096;

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewQuery {
    format: Option<String>,
    name: Option<String>,
    align: Option<String>,
    start: Option<String>,
    map: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UploadBody {
    upload_id: String,
    format: Option<String>,
    #[serde(flatten)]
    align: AlignOptions,
}

fn format_of(s: Option<&str>) -> ApiResult<Option<Format>> {
    s.filter(|s| !s.is_empty()).map(|s| s.parse::<Format>().map_err(ApiError::BadRequest)).transpose()
}

pub(crate) async fn preview(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    Query(q): Query<PreviewQuery>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let body = body.map_err(|e| if e.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE { ApiError::PayloadTooLarge } else { ApiError::BadRequest(e.body_text()) })?;
    let json_body = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.to_ascii_lowercase().starts_with("application/json"));
    let (bytes, name, format, align) = if json_body {
        if body.len() > MAX_JSON_BODY {
            return Err(ApiError::PayloadTooLarge);
        }
        let UploadBody { upload_id, format, align } = serde_json::from_slice(&body).map_err(|e| ApiError::BadRequest(format!("invalid JSON: {e}")))?;
        let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
        let (bytes, name) = blocking(move || {
            let path = inbox::input_path(&imp.upload_dir(&upload_id, &owner)?)?;
            let name = path.file_name().and_then(|n| n.to_str()).map(str::to_string);
            if path.is_dir() || name.as_deref().and_then(inbox::kind_of) != Some(FileKind::Catalogue) {
                return Err(ApiError::BadRequest("only an uploaded CSV or TSV can be read as a text; send other texts as the request body".into()));
            }
            // Size first, and read through a cap too, so a file that grows is not slurped either.
            let max = ws_texts::MAX_INPUT_BYTES as u64;
            let file = std::fs::File::open(&path).map_err(|e| ApiError::internal("upload read", e))?;
            if file.metadata().map_err(|e| ApiError::internal("upload read", e))?.len() > max {
                return Err(ApiError::PayloadTooLarge);
            }
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(file, max + 1), &mut bytes).map_err(|e| ApiError::internal("upload read", e))?;
            if bytes.len() as u64 > max {
                return Err(ApiError::PayloadTooLarge);
            }
            Ok((bytes, name))
        })
        .await?;
        (bytes, name, format_of(format.as_deref())?, align)
    } else {
        let align = AlignOptions::from_parts(q.align.as_deref(), q.start.as_deref(), q.map.as_deref()).map_err(ApiError::BadRequest)?;
        (body.to_vec(), q.name, format_of(q.format.as_deref())?, align)
    };
    if bytes.is_empty() {
        return Err(ApiError::BadRequest("the text is empty".into()));
    }
    let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
    let (text_id, preview) = blocking(move || imp.text_preview(&m, bytes, name.as_deref(), format, align, &owner)).await?;
    let mut out = serde_json::to_value(preview).map_err(|e| ApiError::internal("preview json", e))?;
    out["text_id"] = json!(text_id);
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ImportBody {
    text_id: String,
    layer: String,
    #[serde(flatten)]
    align: AlignOptions,
}

pub(crate) async fn import(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    body: Result<Json<ImportBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(ImportBody { text_id, layer, align }) = body?;
    let imp = state.importer.clone();
    let counts = blocking(move || imp.text_import(&m, &text_id, layer.trim(), align, &author)).await?;
    Ok(Json(serde_json::to_value(counts).map_err(|e| ApiError::internal("counts json", e))?))
}
