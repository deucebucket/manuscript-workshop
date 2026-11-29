//! The importer hub's other operations: texts, removal, catalogue batches.
use crate::error::ApiError;
use crate::importer::{owner_key, Importer, MAX_TEXT_BYTES_TOTAL, MAX_TEXTS, MAX_TEXTS_PER_OWNER};
use crate::inbox::{self, random_id, FileKind};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;
use ws_core::Author;
use ws_import::catalogue::{self, Catalogue, Rows};
use ws_import::JobStatus;
use ws_texts::{AlignOptions, Format, ImportCounts, Preview};

/// One catalogue row's start: its index and the job it started, or why it did not.
pub type RowStart = (usize, Result<JobStatus, String>);

/// A transcription read and checked, waiting for the user to name its layer.
pub(crate) struct TextRec {
    pub manuscript: String,
    pub owner: String,
    pub format: Format,
    /// The alignment asked for at preview time; the import uses it unless it is given another.
    pub align: AlignOptions,
    pub bytes: Vec<u8>,
    pub created: Instant,
}

/// A removal the user has seen the preview of.
pub(crate) struct Confirm {
    pub slug: String,
    pub owner: String,
    pub created: Instant,
}

impl Importer {
    // ---- texts ----

    /// Parse and align `bytes` against the pages of `manuscript`, and keep them for `text_import`.
    pub fn text_preview(&self, manuscript: &str, bytes: Vec<u8>, name: Option<&str>, format: Option<Format>, align: AlignOptions, owner: &str) -> Result<(String, Preview), ApiError> {
        self.sweep();
        let pages = self.ctx.store.list_pages(manuscript)?;
        if pages.is_empty() && !self.ctx.store.list_manuscripts()?.iter().any(|m| m.slug == manuscript) {
            return Err(ApiError::not_found(format!("no manuscript {manuscript:?}")));
        }
        let format = format.unwrap_or_else(|| ws_texts::detect(&bytes, name));
        let preview = ws_texts::preview_as_with(&bytes, format, &pages, &align).map_err(|e| ApiError::BadRequest(e.to_string()))?;
        let id = random_id();
        let mut g = self.lock();
        // Over the caps, the caller's own oldest texts go first, then anyone's.
        loop {
            let mine = g.texts.values().filter(|t| t.owner == owner).count();
            let over = mine >= MAX_TEXTS_PER_OWNER || g.texts.len() >= MAX_TEXTS || g.texts.values().map(|t| t.bytes.len()).sum::<usize>() + bytes.len() > MAX_TEXT_BYTES_TOTAL;
            if !over {
                break;
            }
            let own_first = mine > 0;
            let Some(oldest) = g.texts.iter().filter(|(_, t)| !own_first || t.owner == owner).min_by_key(|(_, t)| t.created).map(|(k, _)| k.clone()) else { break };
            g.texts.remove(&oldest);
        }
        g.texts.insert(id.clone(), TextRec { manuscript: manuscript.to_string(), owner: owner.to_string(), format, align, bytes, created: Instant::now() });
        Ok((id, preview))
    }

    /// Write the kept text as the text layer `layer` of `manuscript`, authored by `author`.
    /// `align` overrides the alignment asked for at preview time when it is not the default.
    pub fn text_import(&self, manuscript: &str, text_id: &str, layer: &str, align: AlignOptions, author: &Author) -> Result<ImportCounts, ApiError> {
        self.sweep();
        let (bytes, format, kept) = {
            let g = self.lock();
            let rec = g.texts.get(text_id).filter(|t| t.manuscript == manuscript && t.owner == owner_key(author));
            let rec = rec.ok_or_else(|| ApiError::not_found("no such text (previews expire after an hour; preview again)"))?;
            (rec.bytes.clone(), rec.format, rec.align.clone())
        };
        let pages = self.ctx.store.list_pages(manuscript)?;
        let parsed = ws_texts::parse(&bytes, format).map_err(|e| ApiError::BadRequest(e.to_string()))?;
        let alignment = ws_texts::align_with(&parsed, &pages, if align.is_default() { &kept } else { &align });
        if alignment.matches.is_empty() {
            return Err(ApiError::BadRequest("nothing to import: no page of the text matches a page of the manuscript".into()));
        }
        let layers = ws_texts::to_layers(&parsed, &alignment, &pages, layer);
        let counts = ws_texts::import(&self.ctx.store, manuscript, layer, &layers, author).map_err(|e| match e {
            ws_texts::TextError::Invalid(m) => ApiError::BadRequest(m),
            other => ApiError::internal("texts", other),
        })?;
        self.lock().texts.remove(text_id);
        Ok(counts)
    }

    // ---- removal ----

    /// What removing `slug` would delete and what would still point at it, plus
    /// the single-use token that `remove` needs.
    pub fn remove_preview(&self, slug: &str, owner: &str) -> Result<Value, ApiError> {
        self.sweep();
        let store = &self.ctx.store;
        let ms = store.list_manuscripts()?.into_iter().find(|m| m.slug == slug);
        let ms = ms.ok_or_else(|| ApiError::not_found(format!("no manuscript {slug:?}")))?;
        let pages = store.list_pages(slug)?.len();
        let refs = store.manuscript_refs(slug)?;
        let importing = ws_import::jobs().iter().any(|j| j.slug == slug && !j.state.is_finished());
        let token = random_id();
        {
            let mut g = self.lock();
            let mine: Vec<String> = g.confirms.iter().filter(|(_, c)| c.owner == owner).map(|(k, _)| k.clone()).collect();
            if mine.len() >= 16 {
                g.confirms.retain(|k, _| !mine.contains(k));
            }
        }
        self.lock().confirms.insert(token.clone(), Confirm { slug: slug.to_string(), owner: owner.to_string(), created: Instant::now() });
        Ok(json!({
            "slug": slug,
            "title": ms.title,
            "pages": pages,
            "will_remove": ["the manuscript and its pages in the library", "its original images, provenance record and tiles on disk"],
            "references_left": {"annotations": refs.annotations, "records": refs.records, "measurements": refs.measurements},
            "references_note": "annotations, records and measurements that point at it are kept in the database and are not deleted",
            "importing": importing,
            "confirm": token,
            "confirm_expires_in_s": crate::importer::CONFIRM_TTL.as_secs(),
        }))
    }

    /// Remove `slug` if `confirm` is the live token `remove_preview` gave `author`.
    pub fn remove(&self, slug: &str, confirm: &str, author: &Author) -> Result<ws_import::RemoveReport, ApiError> {
        self.sweep();
        {
            let mut g = self.lock();
            let ok = g.confirms.get(confirm).is_some_and(|c| c.slug == slug && c.owner == owner_key(author));
            if !ok {
                return Err(ApiError::Forbidden("confirm token missing, expired or for another manuscript: read the remove preview first".into()));
            }
            g.confirms.remove(confirm);
        }
        let report = ws_import::remove(slug, &self.ctx).map_err(|e| self.api_error(e))?;
        if let Ok(e) = self.ctx.store.append_event(author, "import.remove_confirmed", json!({"slug": slug})) {
            // Live streams read the log up to this event, `import.removed` included.
            let _ = self.bus.send(e);
        }
        self.library.check(&self.ctx.store, &self.bus);
        Ok(report)
    }

    // ---- catalogues ----

    fn catalogue_path(&self, upload_id: &str, owner: &str) -> Result<std::path::PathBuf, ApiError> {
        let path = inbox::input_path(&self.upload_dir(upload_id, owner)?)?;
        let is_table = path.is_file() && path.file_name().and_then(|n| n.to_str()).and_then(inbox::kind_of) == Some(FileKind::Catalogue);
        if !is_table {
            return Err(ApiError::BadRequest("the upload is not a CSV or TSV catalogue".into()));
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).map_err(|e| ApiError::internal("catalogue", e))?;
        if size > MAX_CATALOGUE_BYTES {
            return Err(ApiError::PayloadTooLarge);
        }
        Ok(path)
    }

    /// Read an uploaded catalogue: at most [`MAX_CATALOGUE_BYTES`] and `catalogue::MAX_ROWS` rows,
    /// refused (not cut short) beyond that.
    pub fn catalogue_read(&self, upload_id: &str, owner: &str) -> Result<Catalogue, ApiError> {
        catalogue::read_limited(&self.catalogue_path(upload_id, owner)?, catalogue::MAX_ROWS).map_err(|e| self.api_error(e))
    }

    /// Queue one import per selected row: `(row index, job or why not)`.
    pub fn catalogue_import(self: &Arc<Self>, upload_id: &str, rows: &Rows, owner: &str, viewers: &[String]) -> Result<Vec<RowStart>, ApiError> {
        let cat = self.catalogue_read(upload_id, owner)?;
        // The cap counts the rows that would become jobs, whichever way they were chosen.
        let wanted = cat.select(rows).iter().filter(|r| r.manifest_url.is_some()).count();
        if wanted > catalogue::MAX_ROWS {
            return Err(ApiError::BadRequest(format!("at most {} rows at a time; {wanted} were chosen", catalogue::MAX_ROWS)));
        }
        let started = catalogue::import_rows(&cat, rows, &self.ctx);
        let ids: Vec<ws_import::JobId> = started.iter().filter_map(|(_, r)| r.as_ref().ok().copied()).collect();
        if !ids.is_empty() {
            let mut g = self.lock();
            for id in &ids {
                g.job_viewers.insert(id.0, viewers.to_vec());
            }
            drop(g);
            *self.lock().held.entry(upload_id.to_string()).or_default() += 1;
            self.watch(ids, Some(upload_id.to_string()));
        }
        Ok(started
            .into_iter()
            .map(|(i, r)| (i, r.map_err(|e| self.api_error(e).message()).and_then(|id| ws_import::job(id).ok_or_else(|| "the job vanished".to_string()))))
            .collect())
    }
}

impl Importer {
    /// Search the enabled sources (or only `source`); errors are per source.
    pub async fn search(&self, text: &str, source: Option<&str>, page: u32) -> Result<Value, ApiError> {
        let text = text.trim();
        if text.is_empty() || text.len() > 300 {
            return Err(ApiError::BadRequest("q must be 1-300 characters".into()));
        }
        let mut q = ws_discover::Query::new(text);
        q.page = page.clamp(1, 1000);
        let sources = self.discover.search_only(&q, source).await;
        Ok(json!({
            "sources": sources,
            "available": self.discover.source_ids(),
            "page": q.page,
        }))
    }
}

/// Largest catalogue file read.
pub const MAX_CATALOGUE_BYTES: u64 = 8 << 20;

impl Importer {
    fn may_see(&self, id: u64, who: &str) -> bool {
        self.lock().job_viewers.get(&id).is_some_and(|v| v.iter().any(|k| k == who))
    }

    /// The jobs `who` started, or that were started on their behalf.
    pub fn jobs_of(&self, who: &str) -> Vec<JobStatus> {
        self.sweep();
        ws_import::jobs().into_iter().filter(|j| self.may_see(j.id.0, who)).collect()
    }

    /// One job, only to someone who may see it (anyone else gets `None`, as for a job that does not exist).
    pub fn job_of(&self, id: u64, who: &str) -> Option<JobStatus> {
        self.may_see(id, who).then(|| ws_import::job(ws_import::JobId(id))).flatten()
    }

    /// Ask a job to stop; `None` unless `who` may see it.
    pub fn cancel_of(&self, id: u64, who: &str) -> Option<bool> {
        self.job_of(id, who).map(|_| ws_import::cancel(ws_import::JobId(id)))
    }
}
