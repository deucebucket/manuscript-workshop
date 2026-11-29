//! The importer hub: the one place the HTTP routes, the MCP tools' agent API
//! and the add-on host functions meet `ws-import`.
//!
//! `ws_import::start` trusts the plan it is given, so no client ever supplies
//! one. A preview is kept here under a random id (with the identity that made
//! it) and `start` takes that id. Plans, uploads waiting for a plan, texts
//! waiting to be imported and removal confirmations all expire; an upload's
//! directory goes with its last plan or job.
use crate::error::ApiError;
use crate::import_view::PlanView;
use crate::inbox;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use ws_core::Event;
use ws_discover::Discover;
use ws_import::{ImportCtx, ImportError, ImportPlan, JobId, JobStatus, MetadataEdits};

/// How long a preview, an unused upload or a pending text is kept.
pub const PLAN_TTL: Duration = Duration::from_secs(3600);
/// How long a removal confirmation token is valid.
pub const CONFIRM_TTL: Duration = Duration::from_secs(300);
/// Most previews kept at once, and per caller; the oldest go first.
const MAX_PLANS: usize = 128;
const MAX_PLANS_PER_OWNER: usize = 16;
/// Most uploads waiting at once, and per caller.
const MAX_UPLOADS: usize = 128;
const MAX_UPLOADS_PER_OWNER: usize = 16;
/// Transcriptions kept waiting, and their total size.
pub(crate) const MAX_TEXTS: usize = 16;
pub(crate) const MAX_TEXTS_PER_OWNER: usize = 4;
pub(crate) const MAX_TEXT_BYTES_TOTAL: usize = 96 << 20;

/// Who made a plan or a confirmation, as a key that cannot be confused
/// between a person and an agent of the same name.
pub fn owner_key(author: &ws_core::Author) -> String {
    match author {
        ws_core::Author::User(n) => format!("user:{n}"),
        ws_core::Author::Agent(n) => format!("agent:{n}"),
        ws_core::Author::Model(n) => format!("model:{n}"),
    }
}

/// Upload size caps (from `[import]` in the config).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_upload: u64,
    pub max_files: usize,
    pub max_inbox: u64,
}

impl Limits {
    pub fn from_config(c: &crate::ImportConfig) -> Limits {
        Limits { max_upload: c.max_upload_mb << 20, max_files: c.max_upload_files, max_inbox: c.max_inbox_mb << 20 }
    }
}

pub(crate) struct Upload {
    pub owner: String,
    pub created: Instant,
    pub bytes: u64,
}

pub(crate) struct PlanRec {
    pub plan: ImportPlan,
    pub owner: String,
    pub upload: Option<String>,
    pub created: Instant,
}

#[derive(Default)]
pub(crate) struct Inner {
    pub uploads: HashMap<String, Upload>,
    pub plans: HashMap<String, PlanRec>,
    pub texts: HashMap<String, crate::importer_ops::TextRec>,
    pub confirms: HashMap<String, crate::importer_ops::Confirm>,
    /// Uploads that running jobs still read from, with how many.
    pub held: HashMap<String, usize>,
    /// Who may see and cancel each job (ws-import's registry knows no owners).
    pub job_viewers: HashMap<u64, Vec<String>>,
    pub last_disk_scan: Option<Instant>,
}

/// What a preview returns.
#[derive(Debug, Serialize)]
pub struct PlanOut {
    pub plan_id: String,
    pub plan: PlanView,
    pub expires_in_s: u64,
}


/// Most log events one watcher tick forwards to live streams.
const FORWARD_MAX: u32 = 256;
pub struct Importer {
    pub(crate) ctx: ImportCtx,
    pub(crate) discover: Discover,
    pub(crate) inbox: PathBuf,
    pub(crate) limits: Limits,
    pub(crate) bus: broadcast::Sender<Event>,
    /// Announces manuscripts that appear or disappear (`manuscript.added` / `.removed`).
    pub(crate) library: Arc<crate::library_watch::LibraryWatch>,
    ttl: Mutex<Duration>,
    pub(crate) inner: Mutex<Inner>,
}

impl Importer {
    pub fn new(ctx: ImportCtx, discover: Discover, inbox: PathBuf, limits: Limits, bus: broadcast::Sender<Event>) -> Importer {
        let library = Arc::new(crate::library_watch::LibraryWatch::new(&ctx.store));
        Importer { ctx, discover, inbox, limits, bus, library, ttl: Mutex::new(PLAN_TTL), inner: Mutex::default() }
    }

    pub fn ctx(&self) -> &ImportCtx {
        &self.ctx
    }

    pub fn discover(&self) -> &Discover {
        &self.discover
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Change how long previews live (tests; the default is one hour).
    pub fn set_plan_ttl(&self, ttl: Duration) {
        *self.ttl.lock().unwrap_or_else(|e| e.into_inner()) = ttl;
    }

    pub(crate) fn ttl(&self) -> Duration {
        *self.ttl.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Drop what has expired, and the upload directories nothing needs any more.
    pub fn sweep(&self) {
        let (now, ttl) = (Instant::now(), self.ttl());
        let mut g = self.lock();
        g.plans.retain(|_, p| now.duration_since(p.created) < ttl);
        g.texts.retain(|_, t| now.duration_since(t.created) < ttl);
        g.confirms.retain(|_, c| now.duration_since(c.created) < CONFIRM_TTL);
        g.job_viewers.retain(|id, _| ws_import::job(JobId(*id)).is_some());
        let wanted: Vec<String> = g.plans.values().filter_map(|p| p.upload.clone()).collect();
        let dead: Vec<String> = g
            .uploads
            .iter()
            .filter(|(id, u)| now.duration_since(u.created) >= ttl && !wanted.contains(id) && !g.held.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in dead {
            g.uploads.remove(&id);
            let _ = std::fs::remove_dir_all(self.inbox.join(&id));
        }
        // Inboxes left by an earlier run that nothing in memory knows about.
        if g.last_disk_scan.is_none_or(|t| now.duration_since(t) > Duration::from_secs(60).min(ttl)) {
            g.last_disk_scan = Some(now);
            for e in std::fs::read_dir(&self.inbox).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= ttl);
                if inbox::valid_id(&name) && !g.uploads.contains_key(&name) && old {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
    }

    /// An import error as an API error, with the inbox path hidden.
    pub(crate) fn api_error(&self, e: ImportError) -> ApiError {
        let msg = e.to_string().replace(&*self.inbox.to_string_lossy(), "(upload)");
        match e {
            ImportError::Duplicate(_) | ImportError::SlugTaken(_) => ApiError::Conflict(msg),
            ImportError::NoSuchManuscript(_) => ApiError::NotFound(msg),
            ImportError::Io { .. } => ApiError::internal("import", msg),
            ImportError::Store(s) => s.into(),
            _ => ApiError::BadRequest(msg),
        }
    }

    // ---- uploads ----

    /// Make the exclusive directory of a new upload.
    pub(crate) fn begin_upload(&self, owner: &str) -> Result<(String, PathBuf), ApiError> {
        self.sweep();
        {
            let g = self.lock();
            let mine = g.uploads.values().filter(|u| u.owner == owner).count();
            if g.uploads.len() >= MAX_UPLOADS || mine >= MAX_UPLOADS_PER_OWNER {
                return Err(ApiError::BadRequest("too many uploads are waiting; import or wait for them to expire".into()));
            }
        }
        let id = inbox::random_id();
        let dir = inbox::create_upload_dir(&self.inbox, &id).map_err(|e| ApiError::internal("inbox", e))?;
        self.lock().uploads.insert(id.clone(), Upload { owner: owner.to_string(), created: Instant::now(), bytes: 0 });
        Ok((id, dir))
    }

    /// Count `n` more bytes of upload `id`, refusing past the caps.
    pub(crate) fn add_upload_bytes(&self, id: &str, n: u64) -> Result<(), ApiError> {
        let mut g = self.lock();
        let others: u64 = g.uploads.iter().filter(|(k, _)| k.as_str() != id).map(|(_, u)| u.bytes).sum();
        let u = g.uploads.get_mut(id).ok_or_else(|| ApiError::not_found("no such upload"))?;
        u.bytes += n;
        if u.bytes > self.limits.max_upload || others + u.bytes > self.limits.max_inbox {
            return Err(ApiError::PayloadTooLarge);
        }
        Ok(())
    }

    pub(crate) fn abort_upload(&self, id: &str) {
        self.lock().uploads.remove(id);
        let _ = std::fs::remove_dir_all(self.inbox.join(id));
    }

    /// The directory of a known upload that `owner` made.
    pub(crate) fn upload_dir(&self, id: &str, owner: &str) -> Result<PathBuf, ApiError> {
        self.sweep();
        if !inbox::valid_id(id) || self.lock().uploads.get(id).is_none_or(|u| u.owner != owner) {
            return Err(ApiError::not_found("no such upload (uploads expire after an hour)"));
        }
        Ok(self.inbox.join(id))
    }

    /// Delete upload `id` unless a plan or a running job still needs it.
    pub(crate) fn release_upload(&self, id: &str) {
        let mut g = self.lock();
        if g.plans.values().any(|p| p.upload.as_deref() == Some(id)) {
            return;
        }
        if let Some(n) = g.held.get_mut(id) {
            *n -= 1;
            if *n > 0 {
                return;
            }
            g.held.remove(id);
        }
        g.uploads.remove(id);
        let _ = std::fs::remove_dir_all(self.inbox.join(id));
    }

    // ---- plans ----

    /// Where an `input` points: a link, an upload (`upload:<id>`), or (only
    /// when `allow_paths`, for local agents) a path on this machine.
    fn resolve_input(&self, input: &str, owner: &str, allow_paths: bool) -> Result<(String, Option<String>), ApiError> {
        let input = input.trim();
        if let Some(id) = input.strip_prefix("upload:") {
            let path = inbox::input_path(&self.upload_dir(id, owner)?)?;
            return Ok((path.to_string_lossy().into_owned(), Some(id.to_string())));
        }
        let lower = input.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") || (allow_paths && !input.is_empty()) {
            return Ok((input.to_string(), None));
        }
        Err(ApiError::BadRequest("input must be a link (http or https) or an upload (upload:<id>)".into()))
    }

    /// Read `input` and keep the resulting plan for `owner` under a new id.
    pub fn preview(&self, input: &str, owner: &str, allow_paths: bool) -> Result<PlanOut, ApiError> {
        self.sweep();
        let (resolved, upload) = self.resolve_input(input, owner, allow_paths)?;
        let plan = ws_import::preview(&resolved, &self.ctx.preview_ctx()).map_err(|e| self.api_error(e))?;
        let shown = upload.as_ref().map(|u| format!("upload:{u}"));
        let view = PlanView::of(&plan, shown);
        let plan_id = inbox::random_id();
        let mut g = self.lock();
        // One caller cannot push another's previews out: its own oldest go first.
        while g.plans.values().filter(|p| p.owner == owner).count() >= MAX_PLANS_PER_OWNER || g.plans.len() >= MAX_PLANS {
            let mine = g.plans.values().any(|p| p.owner == owner);
            let victim = g.plans.iter().filter(|(_, p)| !mine || p.owner == owner).min_by_key(|(_, p)| p.created).map(|(k, _)| k.clone());
            match victim {
                Some(k) => g.plans.remove(&k),
                None => break,
            };
        }
        g.plans.insert(plan_id.clone(), PlanRec { plan, owner: owner.to_string(), upload, created: Instant::now() });
        Ok(PlanOut { plan_id, plan: view, expires_in_s: self.ttl().as_secs() })
    }

    /// Run the plan `plan_id` that `owner` previewed, with the user's edits.
    /// `viewers` are the identity keys that may then see and cancel the job.
    pub fn start(self: &Arc<Self>, plan_id: &str, edits: MetadataEdits, owner: &str, viewers: &[String]) -> Result<JobStatus, ApiError> {
        self.sweep();
        let (plan, upload) = {
            let g = self.lock();
            let rec = g.plans.get(plan_id).filter(|p| p.owner == owner);
            let rec = rec.ok_or_else(|| ApiError::not_found("no such plan (previews expire after an hour; preview again)"))?;
            (rec.plan.clone(), rec.upload.clone())
        };
        let id = ws_import::start(plan, edits, &self.ctx).map_err(|e| self.api_error(e))?;
        {
            let mut g = self.lock();
            g.plans.remove(plan_id);
            g.job_viewers.insert(id.0, viewers.to_vec());
            if let Some(u) = &upload {
                *g.held.entry(u.clone()).or_default() += 1;
            }
        }
        self.watch(vec![id], upload);
        ws_import::job(id).ok_or_else(|| ApiError::internal("import", "the job vanished"))
    }

    /// Until every job in `ids` has finished: push the new events to live
    /// streams (the import writes its progress to the log from its own
    /// threads), then let go of the upload the jobs read from.
    pub(crate) fn watch(self: &Arc<Self>, ids: Vec<JobId>, upload: Option<String>) {
        let this = self.clone();
        let spawned = std::thread::Builder::new().name("ws-import-watch".into()).spawn(move || {
            let mut announced = this.ctx.store.last_event_seq().unwrap_or(0);
            loop {
                let finished = ids.iter().all(|i| ws_import::job(*i).is_none_or(|j| j.state.is_finished()));
                let sent: Vec<i64> = this.library.check(&this.ctx.store, &this.bus).iter().map(|e| e.seq).collect();
                this.forward_events(&mut announced, &sent);
                if finished {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            if let Some(u) = upload {
                this.release_upload(&u);
            }
        });
        if let Err(e) = spawned {
            tracing::error!("import watcher: {e}");
        }
    }

    /// Every event logged since `announced` (at most [`FORWARD_MAX`] per call, oldest first), so a
    /// final `import.done` is never hidden by an event logged right after it.
    /// Events in `already_sent` (the library watch sends its own) are skipped.
    fn forward_events(&self, announced: &mut i64, already_sent: &[i64]) {
        let Ok(events) = self.ctx.store.events_since(*announced, FORWARD_MAX) else { return };
        for e in events {
            *announced = (*announced).max(e.seq);
            if already_sent.contains(&e.seq) {
                continue;
            }
            // No subscribers is fine: the event is in the log.
            let _ = self.bus.send(e);
        }
    }
}
