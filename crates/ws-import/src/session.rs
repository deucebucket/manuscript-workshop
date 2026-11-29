//! The state of a running import: progress, events, and the records of pages that arrived.
use crate::error::Result;
use crate::job::{update, JobId};
use crate::plan::ImportCtx;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use ws_core::{now_ms, Author, Page};
use ws_library::provenance::{self, Layout, PageProvenance, PageSpec, Provenance};

/// At most this often is an `import.progress` event written.
pub(crate) const EVENT_INTERVAL: Duration = Duration::from_millis(250);
/// `provenance.json` is rewritten this often while pages arrive.
const SAVE_INTERVAL: Duration = Duration::from_secs(2);

fn author() -> Author {
    Author::Agent("importer".to_string())
}

pub(crate) fn emit(ctx: &ImportCtx, kind: &str, payload: Value) {
    let _ = ctx.store.append_event(&author(), kind, payload);
}

pub(crate) struct Session<'a> {
    pub(crate) ctx: &'a ImportCtx,
    pub(crate) id: JobId,
    pub(crate) layout: Layout,
    pub(crate) total: u64,
    pub(crate) done: u64,
    pub(crate) records: Vec<PageProvenance>,
    pub(crate) failed: Vec<(String, String)>,
    pub(crate) tiles: Sender<Page>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) last_event: Instant,
    pub(crate) last_save: Instant,
    pub(crate) provenance: Provenance,
}

impl Session<'_> {
    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub(crate) fn tick(&mut self, phase: &str, done: u64, force: bool) {
        let (total, failed) = (self.total, self.failed.clone());
        update(self.id, |s| {
            s.phase = phase.to_string();
            s.done = done;
            s.total = total;
            s.failed_pages = failed;
        });
        if force || self.last_event.elapsed() >= EVENT_INTERVAL {
            self.last_event = Instant::now();
            let payload = json!({"job": self.id.0, "slug": self.layout.slug, "done": done, "total": total, "phase": phase});
            emit(self.ctx, "import.progress", payload);
        }
    }

    pub(crate) fn save(&mut self) -> Result<()> {
        self.provenance.pages = self.records.clone();
        self.provenance.pages.sort_by_key(|p| p.order);
        self.provenance.fetched_ms = now_ms();
        self.provenance.save(&self.layout.manuscript_dir)?;
        self.last_save = Instant::now();
        Ok(())
    }

    pub(crate) fn accept_record(&mut self, rec: PageProvenance) -> Result<()> {
        let page = provenance::store_page(&self.ctx.store, &self.layout, &rec)?;
        self.records.push(rec);
        let _ = self.tiles.send(page);
        self.done += 1;
        self.tick("pages", self.done, false);
        if self.last_save.elapsed() >= SAVE_INTERVAL {
            self.save()?;
        }
        Ok(())
    }

    pub(crate) fn accept(&mut self, spec: &PageSpec, facts: provenance::FileFacts) -> Result<()> {
        self.accept_record(provenance::record(spec, &facts, now_ms()))
    }

    pub(crate) fn reject(&mut self, page: &str, why: String) {
        self.failed.push((page.to_string(), why));
        self.done += 1;
        self.tick("pages", self.done, false);
    }
}

