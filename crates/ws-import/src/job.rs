//! Import jobs: a registry polled by `jobs()`/`job()`, and a small worker
//! pool so thousands of queued rows never mean thousands of threads.
use crate::dedupe::find_duplicate;
use crate::error::{ImportError, Result};
use crate::plan::{ImportCtx, ImportPlan, Metadata, MetadataEdits};
use crate::run;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use ws_core::now_ms;
use ws_library::provenance::Layout;

/// Imports running at once; the rest wait as `Queued`.
pub const WORKERS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub u64);

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_finished(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed | JobState::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatus {
    pub id: JobId,
    pub slug: String,
    pub title: String,
    pub state: JobState,
    /// `queued`, `pages`, `tiles`, `done`.
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    /// `(page, reason)` for pages that could not be imported.
    pub failed_pages: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub started_ms: i64,
    pub finished_ms: Option<i64>,
}

struct Entry {
    library: std::path::PathBuf,
    status: JobStatus,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    jobs: BTreeMap<u64, Entry>,
}

fn registry() -> &'static Mutex<Registry> {
    static R: OnceLock<Mutex<Registry>> = OnceLock::new();
    R.get_or_init(Mutex::default)
}

fn lock() -> std::sync::MutexGuard<'static, Registry> {
    registry().lock().unwrap_or_else(|e| e.into_inner())
}

/// All jobs of this process, oldest first.
pub fn jobs() -> Vec<JobStatus> {
    lock().jobs.values().map(|e| e.status.clone()).collect()
}

pub fn job(id: JobId) -> Option<JobStatus> {
    lock().jobs.get(&id.0).map(|e| e.status.clone())
}

/// Ask a job to stop; pages already imported stay (use `remove` to undo them).
/// Returns whether there was an unfinished job to ask.
pub fn cancel(id: JobId) -> bool {
    match lock().jobs.get(&id.0) {
        Some(e) if !e.status.state.is_finished() => {
            e.cancel.store(true, Ordering::SeqCst);
            true
        }
        _ => false,
    }
}

pub(crate) fn update(id: JobId, f: impl FnOnce(&mut JobStatus)) {
    if let Some(e) = lock().jobs.get_mut(&id.0) {
        f(&mut e.status);
    }
}

/// Whether an unfinished job is importing into `slug`.
pub(crate) fn slug_in_use(library: &std::path::Path, slug: &str) -> bool {
    lock().jobs.values().any(|e| e.library == library && e.status.slug == slug && !e.status.state.is_finished())
}

type Task = Box<dyn FnOnce() + Send>;

fn queue() -> &'static Sender<Task> {
    static Q: OnceLock<Sender<Task>> = OnceLock::new();
    Q.get_or_init(|| {
        let (tx, rx) = channel::<Task>();
        let rx = Arc::new(Mutex::new(rx));
        for n in 0..WORKERS {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("ws-import-{n}"))
                .spawn(move || loop {
                    let task = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    match task {
                        Ok(t) => t(),
                        Err(_) => break,
                    }
                })
                .expect("import worker thread");
        }
        tx
    })
}

fn slug_base(title: &str) -> String {
    // A manuscript slug is ASCII (`Layout::new`): other scripts in the title are dropped, not refused.
    let ascii: String = ws_library::slug::slugify(title).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let words: Vec<&str> = ascii.split('-').filter(|w| !w.is_empty()).collect();
    let s = ws_library::slug::truncate_slug(&words.join("-"), 60);
    if s.is_empty() { "manuscript".to_string() } else { s }
}

/// The plan's metadata with the user's edits laid over it.
pub fn apply_edits(base: &Metadata, e: &MetadataEdits) -> Metadata {
    let pick = |edit: &Option<String>, orig: &Option<String>| {
        edit.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).or_else(|| orig.clone())
    };
    Metadata {
        title: pick(&e.title, &base.title),
        shelfmark: pick(&e.shelfmark, &base.shelfmark),
        institution: pick(&e.institution, &base.institution),
        date: pick(&e.date, &base.date),
        licence: pick(&e.licence, &base.licence),
        attribution: pick(&e.attribution, &base.attribution),
        source_url: base.source_url.clone(),
        manifest_id: base.manifest_id.clone(),
    }
}

fn choose_slug(ctx: &ImportCtx, wanted: Option<&str>, title: &str) -> Result<String> {
    let existing: Vec<String> = ctx.store.list_manuscripts()?.into_iter().map(|m| m.slug).collect();
    if let Some(s) = wanted.map(str::trim).filter(|s| !s.is_empty()) {
        Layout::new(&ctx.library_dir, s)?;
        if existing.iter().any(|e| e == s) {
            return Err(ImportError::SlugTaken(s.to_string()));
        }
        return Ok(s.to_string());
    }
    let base = slug_base(title);
    let taken = |s: &str| existing.iter().any(|e| e == s) || slug_in_use(&ctx.library_dir, s);
    if !taken(&base) {
        return Ok(base);
    }
    Ok((2..).map(|n| format!("{base}-{n}")).find(|s| !taken(s)).expect("unbounded range"))
}

/// Start importing `plan` (with the user's `edits`) in the background.
///
/// Refuses a plan that is not directly importable (a collection, catalogue
/// or web page: pick a manifest first) and, unless `edits.allow_duplicate`,
/// one that duplicates a manuscript already in the library.
///
/// The plan comes from the caller: a front door that accepts plans from
/// untrusted clients must only hand over plans it made itself with `preview`.
pub fn start(plan: ImportPlan, edits: MetadataEdits, ctx: &ImportCtx) -> Result<JobId> {
    start_with(plan, edits, ctx, false)
}

/// `quick` limits the duplicate check to what the store knows (for batches).
pub(crate) fn start_with(plan: ImportPlan, edits: MetadataEdits, ctx: &ImportCtx, quick: bool) -> Result<JobId> {
    if !plan.kind.is_importable() {
        return Err(ImportError::Refused(format!("{:?} cannot be imported directly: choose a manifest from it", plan.kind)));
    }
    if plan.pages.is_empty() && plan.kind != crate::plan::SourceKind::IiifManifest {
        return Err(ImportError::Refused("nothing to import: the plan has no pages".into()));
    }
    let meta = apply_edits(&plan.metadata, &edits);
    if !edits.allow_duplicate {
        let hashes: Option<Vec<String>> = plan.pages.iter().map(|p| p.sha256.clone()).collect();
        let hashes = hashes.unwrap_or_default();
        if let Some(slug) = find_duplicate(&ctx.store, &ctx.library_dir, &meta, &hashes, !quick)? {
            return Err(ImportError::Duplicate(slug));
        }
    }
    let title = meta.title.clone().unwrap_or_else(|| "Untitled manuscript".to_string());
    let slug = choose_slug(ctx, edits.slug.as_deref(), &title)?;

    spawn_job(ctx, slug, title, meta, plan, edits.allow_duplicate)
}

/// Continue the import of `slug` that was interrupted (see [`crate::interrupted`]), or that
/// ended with failed pages. The saved plan is run again into the same slug: pages stored with the
/// hash the plan expects are kept, the rest are fetched, and unfinished tile pyramids are rebuilt.
pub fn resume(slug: &str, ctx: &ImportCtx) -> Result<JobId> {
    if slug_in_use(&ctx.library_dir, slug) {
        return Err(ImportError::Refused(format!("{slug:?} is being imported right now")));
    }
    let (journal, plan) = crate::journal::load(&ctx.library_dir, slug)?;
    if !plan.kind.is_importable() {
        return Err(ImportError::Refused(format!("{:?} cannot be resumed", plan.kind)));
    }
    spawn_job(ctx, slug.to_string(), journal.title, journal.metadata, plan, true)
}

fn spawn_job(ctx: &ImportCtx, slug: String, title: String, meta: Metadata, plan: ImportPlan, allow_duplicate: bool) -> Result<JobId> {
    let cancel = Arc::new(AtomicBool::new(false));
    let id = {
        let mut reg = lock();
        reg.next += 1;
        let id = JobId(reg.next);
        let status = JobStatus {
            id,
            slug: slug.clone(),
            title: title.clone(),
            state: JobState::Queued,
            phase: "queued".into(),
            done: 0,
            total: plan.pages.len() as u64,
            error: None,
            failed_pages: Vec::new(),
            warnings: Vec::new(),
            started_ms: now_ms(),
            finished_ms: None,
        };
        reg.jobs.insert(id.0, Entry { library: ctx.library_dir.clone(), status, cancel: cancel.clone() });
        id
    };
    let ctx = ctx.clone();
    let task: Task = Box::new(move || {
        if cancel.load(Ordering::SeqCst) {
            run::finish_cancelled(&ctx, id, &slug);
            return;
        }
        update(id, |s| s.state = JobState::Running);
        let args = run::Args { id, slug: slug.clone(), title, meta, plan, allow_duplicate, cancel };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run::run(&ctx, args)));
        let outcome = outcome.unwrap_or_else(|_| Err(ImportError::Refused("the import crashed".into())));
        run::finish(&ctx, id, &slug, outcome);
    });
    queue().send(task).map_err(|_| ImportError::Refused("the import queue is closed".into()))?;
    Ok(id)
}
