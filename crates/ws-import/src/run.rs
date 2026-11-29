//! The body of an import job.
use crate::error::{ImportError, Result};
use crate::fetch::Fetcher;
use crate::job::{update, JobId, JobState};
use crate::plan::{ImportCtx, ImportPlan, Metadata, SourceKind};
use crate::preview::preview;
use crate::session::{emit, Session, EVENT_INTERVAL};
use crate::journal::{self, JournalState};
use crate::transfer::{recorded_path, transfer_pages};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ws_core::{now_ms, Manuscript, Page, Source};
use ws_library::mirror::MAX_MANIFEST_BYTES;
use ws_library::provenance::{Layout, Provenance};

pub(crate) struct Args {
    pub id: JobId,
    pub slug: String,
    pub title: String,
    pub meta: Metadata,
    pub plan: ImportPlan,
    pub allow_duplicate: bool,
    pub cancel: Arc<AtomicBool>,
}

pub(crate) struct Outcome {
    ok: u64,
    total: u64,
    failed: Vec<(String, String)>,
    tile_errors: Vec<String>,
    cancelled: bool,
}


fn fill(a: &mut Metadata, b: &Metadata) {
    macro_rules! f { ($($x:ident),*) => { $( if a.$x.is_none() { a.$x = b.$x.clone(); } )* } }
    f!(title, shelfmark, institution, date, licence, attribution, source_url, manifest_id);
}

/// A copy of the IIIF manifest for the provenance record; best effort.
fn manifest_copy(ctx: &ImportCtx, plan: &ImportPlan) -> Option<Value> {
    let bytes = if crate::detect::is_url(&plan.input) {
        Fetcher::new(ctx.net, Some(ctx.retry)).get(&plan.input, MAX_MANIFEST_BYTES, false).ok()?.bytes
    } else {
        std::fs::read(&plan.input).ok()?
    };
    serde_json::from_slice(&bytes).ok()
}

/// What the manuscript row and provenance record as the source: the real kind of what was imported
/// (folder, zip, PDF, one image, IIIF manifest), with a local path as [`recorded_path`] gives it.
fn source_of(plan: &ImportPlan, library: &std::path::Path) -> Source {
    let path = || recorded_path(&plan.input, library);
    match plan.kind {
        // A manifest read from a file is recorded by its name; a URL as it is.
        SourceKind::IiifManifest if crate::detect::is_url(&plan.input) => Source::Iiif { manifest_url: plan.input.clone() },
        SourceKind::IiifManifest => Source::Iiif { manifest_url: path() },
        SourceKind::Zip => Source::Zip { path: path() },
        SourceKind::Pdf => Source::Pdf { path: path() },
        _ if std::path::Path::new(&plan.input).is_file() => Source::Image { path: path() },
        _ => Source::Folder { path: path() },
    }
}

pub(crate) fn run(ctx: &ImportCtx, args: Args) -> Result<Outcome> {
    let Args { id, slug, title, mut meta, mut plan, allow_duplicate, cancel } = args;
    let mut warnings = plan.warnings.clone();
    if plan.pages.is_empty() && plan.kind == SourceKind::IiifManifest {
        // A queued catalogue row: read its manifest now.
        let found = preview(&plan.input, &ctx.preview_ctx())?;
        if let Some(dup) = found.duplicate_of.filter(|_| !allow_duplicate) {
            return Err(ImportError::Duplicate(dup));
        }
        if found.kind != SourceKind::IiifManifest {
            return Err(ImportError::Refused(format!("{} is not an IIIF manifest", plan.input)));
        }
        fill(&mut meta, &found.metadata);
        warnings.extend(found.warnings);
        plan.pages = found.pages;
    }
    if plan.pages.is_empty() {
        return Err(ImportError::Refused("the plan has no pages".into()));
    }
    let total = plan.pages.len() as u64;
    let layout = Layout::new(&ctx.library_dir, &slug)?;
    layout.create_dirs()?;
    let source = source_of(&plan, &ctx.library_dir);
    let imported_ms = now_ms();
    let title = meta.title.clone().unwrap_or(title);
    ctx.store.upsert_manuscript(&Manuscript {
        slug: slug.clone(),
        title: title.clone(),
        source: source.clone(),
        license: meta.licence.clone(),
        imported_ms,
    })?;
    update(id, |s| {
        s.title = title.clone();
        s.total = total;
        s.warnings = warnings;
    });
    journal::begin(&ctx.library_dir, &slug, &title, &meta, &plan);

    // Tiles are built in the background while pages arrive.
    let (tx, rx) = channel::<Page>();
    let tiles_done = Arc::new(AtomicU64::new(0));
    let tile_errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let worker = {
        let (tiles, done, errors, cancel) = (ctx.tiles.clone(), tiles_done.clone(), tile_errors.clone(), cancel.clone());
        std::thread::Builder::new().name("ws-import-tiles".into()).spawn(move || {
            for page in rx {
                if !cancel.load(Ordering::SeqCst) {
                    let id_url = format!("/iiif/{}/{}", page.manuscript, page.page);
                    if let Err(e) = tiles.ensure_original(&page, &id_url) {
                        errors.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{}: {e}", page.page));
                    }
                }
                done.fetch_add(1, Ordering::SeqCst);
            }
        })
    }
    .map_err(|e| ImportError::Refused(format!("cannot start the tile worker: {e}")))?;

    let manifest = (plan.kind == SourceKind::IiifManifest).then(|| manifest_copy(ctx, &plan)).flatten();
    let mut sess = Session {
        ctx,
        id,
        layout: layout.clone(),
        total,
        done: 0,
        records: Vec::new(),
        failed: Vec::new(),
        tiles: tx,
        cancel: cancel.clone(),
        last_event: Instant::now() - EVENT_INTERVAL,
        last_save: Instant::now(),
        provenance: Provenance { source, manifest, fetched_ms: imported_ms, pages: Vec::new(), metadata: Some(meta) },
    };
    sess.tick("pages", 0, true);
    let transfer = transfer_pages(&mut sess, &plan);
    let _ = sess.save();
    let ok = sess.records.len() as u64;
    let failed = sess.failed.clone();
    sess.tick("pages", sess.done, true);
    drop(sess); // closes the tile queue
    while !worker.is_finished() {
        std::thread::sleep(Duration::from_millis(100));
        let done = tiles_done.load(Ordering::SeqCst);
        let payload = json!({"job": id.0, "slug": slug, "done": done, "total": ok, "phase": "tiles"});
        update(id, |s| {
            s.phase = "tiles".into();
            s.done = done;
            s.total = ok;
        });
        emit_throttled(ctx, &payload);
    }
    let _ = worker.join();
    transfer?;
    let tile_errors = std::mem::take(&mut *tile_errors.lock().unwrap_or_else(|e| e.into_inner()));
    emit(ctx, "import.progress", json!({"job": id.0, "slug": slug, "done": ok, "total": ok, "phase": "tiles"}));
    Ok(Outcome { ok, total, failed, tile_errors, cancelled: cancel.load(Ordering::SeqCst) })
}

fn emit_throttled(ctx: &ImportCtx, payload: &Value) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_none_or(|t| t.elapsed() >= EVENT_INTERVAL) {
        *last = Some(Instant::now());
        emit(ctx, "import.progress", payload.clone());
    }
}

pub(crate) fn finish_cancelled(ctx: &ImportCtx, id: JobId, slug: &str) {
    journal::update(&ctx.library_dir, slug, JournalState::Cancelled, 0, 0, Some("cancelled".into()));
    // The event is logged before the job reads as finished: a watcher that sees the job finished
    // forwards the log once more and stops, so the final event must already be there.
    emit(ctx, "import.failed", json!({"job": id.0, "slug": slug, "error": "cancelled", "cancelled": true}));
    update(id, |s| {
        s.state = JobState::Cancelled;
        s.phase = "cancelled".into();
        s.error = Some("cancelled".into());
        s.finished_ms = Some(now_ms());
    });
}

pub(crate) fn finish(ctx: &ImportCtx, id: JobId, slug: &str, outcome: Result<Outcome>) {
    match outcome {
        Ok(o) if o.cancelled => finish_cancelled(ctx, id, slug),
        Ok(o) if o.ok == 0 && o.total > 0 => fail(ctx, id, slug, "no page could be imported (see the failed pages)".into(), o.failed),
        Ok(o) => {
            let state = if o.failed.is_empty() { JournalState::Done } else { JournalState::Failed };
            let why = (!o.failed.is_empty()).then(|| format!("{} page(s) failed", o.failed.len()));
            journal::update(&ctx.library_dir, slug, state, o.ok, o.total, why);
            let tile_errors = o.tile_errors.len();
            // Logged before the job reads as finished (see `finish_cancelled`).
            let payload = json!({"job": id.0, "slug": slug, "pages": o.ok, "failed": o.failed.len(), "tile_errors": tile_errors});
            emit(ctx, "import.done", payload);
            update(id, |s| {
                s.state = JobState::Done;
                s.phase = "done".into();
                s.done = o.ok;
                s.total = o.ok;
                s.failed_pages = o.failed.clone();
                s.warnings.extend(o.tile_errors.iter().map(|e| format!("tiles: {e}")));
                s.finished_ms = Some(now_ms());
            });
        }
        Err(e) => fail(ctx, id, slug, e.to_string(), Vec::new()),
    }
}

fn fail(ctx: &ImportCtx, id: JobId, slug: &str, error: String, failed: Vec<(String, String)>) {
    journal::update(&ctx.library_dir, slug, JournalState::Failed, 0, 0, Some(error.clone()));
    // Logged before the job reads as finished (see `finish_cancelled`).
    emit(ctx, "import.failed", json!({"job": id.0, "slug": slug, "error": error}));
    update(id, |s| {
        s.state = JobState::Failed;
        s.phase = "failed".into();
        s.error = Some(error.clone());
        if !failed.is_empty() {
            s.failed_pages = failed;
        }
        s.finished_ms = Some(now_ms());
    });
}
