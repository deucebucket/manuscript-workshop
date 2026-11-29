//! `POST /api/import/upload` (browser listener only): a zip, a PDF, page
//! images or a CSV/TSV catalogue, streamed to disk into an exclusive
//! directory under `<data_dir>/inbox/`, then named in `input: "upload:<id>"`.
//!
//! The body is either `multipart/form-data` (one part per file; the part's
//! file name is reduced to its last component, so a dropped folder arrives
//! flat) or the raw bytes of one file with its name in `?name=`.
//! Each file's type is checked by extension and by its first bytes; anything
//! else is refused and the whole upload is removed, as it is when a cap
//! (`[import] max_upload_mb`, `max_upload_files`, `max_inbox_mb`) is passed.
use crate::auth::Identity;
use crate::error::{ApiError, ApiResult};
use crate::importer::Importer;
use crate::inbox::{self, FileKind};
use crate::AppState;
use axum::body::Bytes;
use axum::extract::{FromRequest, Query, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Deserialize)]
pub(crate) struct UploadQuery {
    /// File name, for a raw (non-multipart) body.
    name: Option<String>,
}

/// Room for multipart framing above the cap on the file bytes.
pub(crate) const FRAMING_SLACK: usize = 1 << 20;

/// One file being written: type checked on the first bytes, size counted.
struct Sink {
    imp: Arc<Importer>,
    upload: String,
    file: tokio::fs::File,
    kind: FileKind,
    head: Vec<u8>,
    checked: bool,
    size: u64,
}

impl Sink {
    async fn create(imp: &Arc<Importer>, upload: &str, dir: &Path, raw_name: &str) -> ApiResult<(Sink, String)> {
        let name = inbox::safe_name(raw_name).ok_or_else(|| ApiError::BadRequest("a file has no usable name".into()))?;
        let kind = inbox::kind_of(&name).ok_or_else(|| {
            ApiError::BadRequest(format!("{name}: only zip, PDF, jpg, png, tif and csv/tsv files can be uploaded"))
        })?;
        let (file, name) = create_unique(dir, &name).await?;
        Ok((Sink { imp: imp.clone(), upload: upload.to_string(), file, kind, head: Vec::new(), checked: false, size: 0 }, name))
    }

    async fn push(&mut self, chunk: &[u8]) -> ApiResult<()> {
        self.imp.add_upload_bytes(&self.upload, chunk.len() as u64)?;
        self.size += chunk.len() as u64;
        if !self.checked {
            self.head.extend_from_slice(&chunk[..chunk.len().min(inbox::SNIFF_LEN)]);
            if self.head.len() >= inbox::SNIFF_LEN {
                self.check()?;
            }
        }
        self.file.write_all(chunk).await.map_err(|e| ApiError::internal("upload write", e))
    }

    fn check(&mut self) -> ApiResult<()> {
        self.checked = true;
        if inbox::sniff(self.kind, &self.head) {
            Ok(())
        } else {
            Err(ApiError::BadRequest("a file's content does not match its type".into()))
        }
    }

    async fn finish(mut self) -> ApiResult<u64> {
        if !self.checked {
            self.check()?;
        }
        self.file.flush().await.map_err(|e| ApiError::internal("upload write", e))?;
        Ok(self.size)
    }
}

/// Create `name` in `dir`, or `<n>-name` if that exists; never overwrite.
async fn create_unique(dir: &Path, name: &str) -> ApiResult<(tokio::fs::File, String)> {
    for n in 0..10_000u32 {
        let candidate = if n == 0 { name.to_string() } else { format!("{n}-{name}") };
        let mut opts = tokio::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.open(dir.join(&candidate)).await {
            Ok(f) => return Ok((f, candidate)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(ApiError::internal("upload create", e)),
        }
    }
    Err(ApiError::BadRequest("too many files with the same name".into()))
}

fn multipart_error(e: axum::extract::multipart::MultipartError) -> ApiError {
    if e.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::PayloadTooLarge
    } else {
        ApiError::BadRequest(e.body_text())
    }
}

async fn receive(imp: &Arc<Importer>, id: &str, dir: &Path, query: UploadQuery, req: Request, state: &AppState) -> ApiResult<Vec<(String, u64, FileKind)>> {
    let multipart = req.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.to_ascii_lowercase().starts_with("multipart/form-data"));
    let mut files: Vec<(String, u64, FileKind)> = Vec::new();
    if multipart {
        let mut mp = axum::extract::Multipart::from_request(req, state).await.map_err(|e| ApiError::BadRequest(e.body_text()))?;
        while let Some(mut field) = mp.next_field().await.map_err(multipart_error)? {
            let Some(raw) = field.file_name().map(str::to_string) else { continue };
            if files.len() >= imp.limits().max_files {
                return Err(ApiError::BadRequest(format!("at most {} files per upload", imp.limits().max_files)));
            }
            let (mut sink, name) = Sink::create(imp, id, dir, &raw).await?;
            let kind = sink.kind;
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                sink.push(&chunk).await?;
            }
            files.push((name, sink.finish().await?, kind));
        }
    } else {
        let raw = query.name.ok_or_else(|| ApiError::BadRequest("a raw upload needs ?name=<file name>".into()))?;
        let (mut sink, name) = Sink::create(imp, id, dir, &raw).await?;
        let kind = sink.kind;
        let mut body = req.into_body().into_data_stream();
        while let Some(chunk) = body.next().await {
            let chunk: Bytes = chunk.map_err(|_| ApiError::PayloadTooLarge)?;
            sink.push(&chunk).await?;
        }
        files.push((name, sink.finish().await?, kind));
    }
    inbox::check_mix(&files.iter().map(|f| f.2).collect::<Vec<_>>())?;
    Ok(files)
}

pub(crate) async fn upload(
    State(state): State<AppState>,
    Identity(author): Identity,
    Query(query): Query<UploadQuery>,
    req: Request,
) -> ApiResult<Json<Value>> {
    let imp = state.importer.clone();
    // A body that says up front it is too big is refused before anything is made.
    let declared = axum::body::HttpBody::size_hint(req.body()).upper();
    if declared.is_some_and(|n| n > imp.limits().max_upload.saturating_add(FRAMING_SLACK as u64)) {
        return Err(ApiError::PayloadTooLarge);
    }
    let (id, dir): (String, PathBuf) = {
        let (imp, owner) = (imp.clone(), crate::importer::owner_key(&author));
        crate::routes_import::blocking(move || imp.begin_upload(&owner)).await?
    };
    match receive(&imp, &id, &dir, query, req, &state).await {
        Ok(files) => Ok(Json(json!({
            "upload_id": id,
            "files": files.iter().map(|(n, s, k)| json!({"name": n, "size": s, "kind": k})).collect::<Vec<_>>(),
        }))),
        Err(e) => {
            imp.abort_upload(&id);
            Err(e)
        }
    }
}
