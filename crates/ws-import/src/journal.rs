//! A journal of each import on disk, so that an import that was killed (power loss, a crash, the
//! terminal closed) is not forgotten: a restart can list it and resume it.
//!
//! Two small files in the manuscript's library directory, beside `provenance.json`:
//! `import-journal.json` (state, process, progress; rewritten as the import advances) and
//! `import-plan.json` (the plan being imported; written once and removed when the import is
//! done). Removing the manuscript removes both. Nothing here needs the network or the database.
use crate::error::{io_err, ImportError, Result};
use crate::job::slug_in_use;
use crate::plan::{ImportPlan, Metadata};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ws_core::now_ms;
use ws_library::provenance::{part_path, Layout};

const JOURNAL: &str = "import-journal.json";
const PLAN: &str = "import-plan.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    pub slug: String,
    pub title: String,
    pub state: JournalState,
    /// The process that ran the import.
    pub pid: u32,
    pub started_ms: i64,
    pub updated_ms: i64,
    pub pages_done: u64,
    pub total: u64,
    pub error: Option<String>,
    /// What was being imported (a path or URL), for display.
    pub input: String,
    pub metadata: Metadata,
}

/// An import that started and never finished.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interrupted {
    pub slug: String,
    pub title: String,
    pub input: String,
    pub pages_done: u64,
    pub total: u64,
    pub started_ms: i64,
    pub updated_ms: i64,
}

fn dir_of(library: &Path, slug: &str) -> Result<PathBuf> {
    Ok(Layout::new(library, slug)?.manuscript_dir)
}

fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<()> {
    let dest = dir.join(name);
    let part = part_path(&dest);
    let text = serde_json::to_vec(value).map_err(|e| ImportError::Refused(format!("{name}: {e}")))?;
    std::fs::write(&part, text).map_err(io_err(&part))?;
    std::fs::rename(&part, &dest).map_err(io_err(&dest))
}

fn read_json<T: for<'a> Deserialize<'a>>(dir: &Path, name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(dir.join(name)).ok()?).ok()
}

/// Record that an import of `plan` into `slug` has begun. Best effort: a journal that cannot be
/// written must not stop the import.
pub(crate) fn begin(library: &Path, slug: &str, title: &str, meta: &Metadata, plan: &ImportPlan) {
    let Ok(dir) = dir_of(library, slug) else { return };
    let now = now_ms();
    let journal = Journal {
        slug: slug.to_string(),
        title: title.to_string(),
        state: JournalState::Running,
        pid: std::process::id(),
        started_ms: now,
        updated_ms: now,
        pages_done: 0,
        total: plan.pages.len() as u64,
        error: None,
        input: plan.input.clone(),
        metadata: meta.clone(),
    };
    let _ = write_json(&dir, PLAN, plan);
    let _ = write_json(&dir, JOURNAL, &journal);
}

/// Record progress or the end of the import (`state`). Best effort.
pub(crate) fn update(library: &Path, slug: &str, state: JournalState, pages_done: u64, total: u64, error: Option<String>) {
    let Ok(dir) = dir_of(library, slug) else { return };
    let Some(mut j) = read_json::<Journal>(&dir, JOURNAL) else { return };
    j.state = state;
    j.updated_ms = now_ms();
    j.pages_done = pages_done;
    j.total = total.max(j.total);
    j.error = error;
    let _ = write_json(&dir, JOURNAL, &j);
    if state == JournalState::Done {
        let _ = std::fs::remove_file(dir.join(PLAN));
    }
}

/// Whether the process that wrote `j` is still running it.
fn is_live(library: &Path, j: &Journal) -> bool {
    if j.pid == std::process::id() {
        return slug_in_use(library, &j.slug);
    }
    // Another process: look for it where the platform lists processes. Where it cannot be told,
    // the import counts as interrupted (resuming a live one is refused by its slug being busy).
    Path::new("/proc").join(j.pid.to_string()).exists()
}

/// Imports into this library that started and did not finish, and are not running now: oldest first.
pub fn interrupted(library: &Path) -> Vec<Interrupted> {
    let Ok(rd) = std::fs::read_dir(library.join("manuscripts")) else { return Vec::new() };
    let mut out: Vec<Interrupted> = rd
        .flatten()
        .filter_map(|e| read_json::<Journal>(&e.path(), JOURNAL))
        .filter(|j| j.state == JournalState::Running && !is_live(library, j))
        .map(|j| Interrupted {
            slug: j.slug,
            title: j.title,
            input: j.input,
            pages_done: j.pages_done,
            total: j.total,
            started_ms: j.started_ms,
            updated_ms: j.updated_ms,
        })
        .collect();
    out.sort_by_key(|i| i.started_ms);
    out
}

/// The journal and plan to resume `slug` from. A finished import has nothing to resume.
pub(crate) fn load(library: &Path, slug: &str) -> Result<(Journal, ImportPlan)> {
    let dir = dir_of(library, slug)?;
    let journal: Journal = read_json(&dir, JOURNAL).ok_or_else(|| ImportError::NoSuchImport(slug.to_string()))?;
    if journal.state == JournalState::Done {
        return Err(ImportError::Refused(format!("the import of {slug:?} finished; there is nothing to resume")));
    }
    let plan: ImportPlan = read_json(&dir, PLAN)
        .ok_or_else(|| ImportError::Refused(format!("the import of {slug:?} has no saved plan; import it again from its source")))?;
    Ok((journal, plan))
}
