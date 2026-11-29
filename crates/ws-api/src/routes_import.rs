//! `/api/import/*` and `/api/discover`: preview, start and follow imports.
//!
//! Every route here is on both listeners except the upload (see
//! `routes_upload`). A client never sends a plan: `POST /api/import` takes
//! the id a preview returned.
use crate::auth::{Identity, Listener};
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use ws_import::catalogue::Rows;
use ws_import::MetadataEdits;

/// Most rows one catalogue import may name.
const MAX_ROWS: usize = 20_000;

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewBody {
    input: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct StartBody {
    plan_id: String,
    #[serde(default)]
    edits: MetadataEdits,
}

/// Run blocking importer work off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError::internal("import task", e))?
}

/// Local agents may name a path on this machine; browsers may not.
fn allow_paths(listener: Listener) -> bool {
    listener == Listener::Agent
}

pub(crate) async fn preview(
    State(state): State<AppState>,
    listener: axum::Extension<Listener>,
    Identity(author): Identity,
    body: Result<Json<PreviewBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(PreviewBody { input }) = body?;
    let (imp, owner, paths) = (state.importer.clone(), crate::importer::owner_key(&author), allow_paths(listener.0));
    let out = blocking(move || imp.preview(&input, &owner, paths)).await?;
    Ok(Json(serde_json::to_value(out).map_err(|e| ApiError::internal("plan json", e))?))
}

pub(crate) async fn start(
    State(state): State<AppState>,
    Identity(author): Identity,
    body: Result<Json<StartBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(StartBody { plan_id, edits }) = body?;
    let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
    let viewers = [owner.clone()];
    let job = blocking(move || imp.start(&plan_id, edits, &owner, &viewers)).await?;
    let (store, a) = (state.store.clone(), author);
    let note = json!({"job": job.id, "slug": job.slug, "title": job.title});
    let _ = crate::error::blocking(move || store.append_event(&a, "import.requested", note)).await;
    Ok(Json(json!({ "job": job })))
}

/// Jobs belong to who started them (or who an add-on started them for): others see 404.
pub(crate) async fn jobs(State(state): State<AppState>, Identity(author): Identity) -> Json<Value> {
    Json(json!({ "jobs": state.importer.jobs_of(&crate::importer::owner_key(&author)) }))
}

pub(crate) async fn job(State(state): State<AppState>, Identity(author): Identity, Path(id): Path<u64>) -> ApiResult<Json<Value>> {
    let j = state.importer.job_of(id, &crate::importer::owner_key(&author));
    j.map(|j| Json(json!({ "job": j }))).ok_or_else(|| ApiError::not_found(format!("no job {id}")))
}

pub(crate) async fn cancel(State(state): State<AppState>, Identity(author): Identity, Path(id): Path<u64>) -> ApiResult<Json<Value>> {
    let done = state.importer.cancel_of(id, &crate::importer::owner_key(&author));
    done.map(|c| Json(json!({ "cancelled": c }))).ok_or_else(|| ApiError::not_found(format!("no job {id}")))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UploadRef {
    upload_id: String,
}

fn row_json(r: &ws_import::catalogue::CatalogueRow) -> Value {
    json!({"index": r.index, "id": r.id, "manifest_url": r.manifest_url, "title": r.title, "shelfmark": r.shelfmark,
           "date": r.date, "licence": r.licence, "institution": r.institution})
}

pub(crate) async fn catalogue_preview(State(state): State<AppState>, Identity(author): Identity, body: Result<Json<UploadRef>, JsonRejection>) -> ApiResult<Json<Value>> {
    let Json(UploadRef { upload_id }) = body?;
    let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
    let cat = blocking(move || imp.catalogue_read(&upload_id, &owner)).await?;
    let d = &cat.detected;
    Ok(Json(json!({
        "columns": cat.columns,
        "detected": {"manifest": d.manifest, "title": d.title, "shelfmark": d.shelfmark, "date": d.date,
                     "licence": d.licence, "institution": d.institution, "id": d.id},
        "rows": cat.rows.iter().map(row_json).collect::<Vec<_>>(),
    })))
}

/// `"all"`, or a list of 0-based row indices.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum RowsBody {
    Word(String),
    Indices(Vec<usize>),
}

#[derive(Debug, Deserialize)]
pub(crate) struct CatalogueBody {
    upload_id: String,
    rows: RowsBody,
}

pub(crate) async fn catalogue_import(
    State(state): State<AppState>,
    Identity(author): Identity,
    body: Result<Json<CatalogueBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(CatalogueBody { upload_id, rows }) = body?;
    let rows = match rows {
        RowsBody::Word(w) if w == "all" => Rows::All,
        RowsBody::Word(_) => return Err(ApiError::BadRequest("rows must be \"all\" or a list of row numbers".into())),
        RowsBody::Indices(i) if i.len() <= MAX_ROWS => Rows::Indices(i),
        RowsBody::Indices(_) => return Err(ApiError::BadRequest(format!("at most {MAX_ROWS} rows at a time"))),
    };
    let (imp, owner) = (state.importer.clone(), crate::importer::owner_key(&author));
    let viewers = [owner.clone()];
    let started = blocking(move || imp.catalogue_import(&upload_id, &rows, &owner, &viewers)).await?;
    let results: Vec<Value> = started
        .into_iter()
        .map(|(index, r)| match r {
            Ok(job) => json!({"index": index, "job": job}),
            Err(error) => json!({"index": index, "error": error}),
        })
        .collect();
    let (store, author) = (state.store.clone(), author);
    let note = json!({"rows": results.len(), "jobs": results.iter().filter(|r| r.get("job").is_some()).count()});
    let _ = crate::error::blocking(move || store.append_event(&author, "import.requested", note)).await;
    Ok(Json(json!({ "results": results })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct DiscoverQuery {
    q: String,
    source: Option<String>,
    #[serde(default = "first_page")]
    page: u32,
}

fn first_page() -> u32 {
    1
}

/// `GET /api/discover?q=&source=&page=`: one result per source, with its error if it had one.
pub(crate) async fn discover(State(state): State<AppState>, query: Result<Query<DiscoverQuery>, QueryRejection>) -> ApiResult<Json<Value>> {
    let Query(q) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let results = state.importer.search(&q.q, q.source.as_deref(), q.page).await?;
    Ok(Json(results))
}
