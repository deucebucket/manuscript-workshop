//! Backup of the workshop to an rclone remote, and restore from it.
//!
//! The remote is a parameter: this crate knows nothing about what is being
//! backed up. Only `snapshots_dir` is ever synced (deletions propagate, since
//! its retention is managed here); everything else is copied, so a local
//! deletion can never remove anything from the remote.
mod paths;
pub mod rclone;
pub mod snapshot;

pub use rclone::Rclone;
use std::path::{Path, PathBuf};
use ws_store::Store;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0}")]
    Rclone(String),
    #[error("{0}")]
    Invalid(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Store(#[from] ws_store::StoreError),
}

pub struct Plan {
    /// Paths below are relative to this directory, and so are remote paths.
    pub root: PathBuf,
    pub snapshots_dir: PathBuf,
    /// Directories always copied (e.g. the library), wherever they are. Under
    /// `root` they keep their relative path on the remote; outside it they go
    /// to the remote's top level under their own name.
    pub extra_dirs: Vec<PathBuf>,
    /// An rclone destination such as `remote:some/dir`; must name a directory, never a remote's root.
    pub remote: String,
    /// Files and directories to copy; one `*` is allowed in the final component.
    pub paths: Vec<String>,
    /// Snapshots kept locally (and therefore remotely).
    pub keep: usize,
}

/// What a backup did besides succeed.
#[derive(Debug, Default)]
pub struct Report {
    /// Configured sources that do not exist and were skipped.
    pub skipped: Vec<String>,
    /// Remote path (relative to the remote) of every source that was uploaded.
    pub uploaded: Vec<String>,
}

/// Refuse anything that is not `remote:<non-empty path>`.
pub fn check_remote(remote: &str) -> Result<(), BackupError> {
    match remote.split_once(':') {
        Some((name, path)) if !name.is_empty() && !path.trim_matches('/').is_empty() => Ok(()),
        _ => Err(BackupError::Invalid(format!(
            "remote {remote:?} must be <remote>:<directory>; the root of a remote is never a backup target"
        ))),
    }
}

fn join(remote: &str, rel: &str) -> String {
    format!("{}/{}", remote.trim_end_matches('/'), rel)
}

fn rel_string(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The remote-relative path of `dir`: its path under `root`, or its own name if it lies outside.
fn remote_rel(root: &Path, dir: &Path) -> Result<String, BackupError> {
    if let Ok(rel) = dir.strip_prefix(root) {
        if !rel.as_os_str().is_empty() {
            return Ok(rel_string(rel));
        }
    }
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| BackupError::Invalid(format!("cannot name {} on the remote", dir.display())))
}

/// One thing to upload: where it is, where it goes on the remote (relative), and whether it is a directory.
struct Source {
    local: PathBuf,
    rel: String,
    dir: bool,
}

fn overlaps(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// Every remote path of the run, checked before anything is uploaded or pruned: no source may
/// equal, contain or lie inside the snapshots path (that directory is synced, so a copy placed in
/// it would be deleted on the next run), and no two different local sources may share or nest
/// remote paths. The same local source named twice is kept once.
fn check_remote_paths(snap_rel: &str, sources: Vec<Source>) -> Result<Vec<Source>, BackupError> {
    let mut kept: Vec<Source> = Vec::new();
    for s in sources {
        if overlaps(&s.rel, snap_rel) {
            return Err(BackupError::Invalid(format!(
                "backup source {} maps to remote path {:?}, which overlaps the synced snapshots path {snap_rel:?}",
                s.local.display(),
                s.rel
            )));
        }
        if kept.iter().any(|k| k.local == s.local && k.rel == s.rel) {
            continue;
        }
        if let Some(k) = kept.iter().find(|k| overlaps(&k.rel, &s.rel)) {
            return Err(BackupError::Invalid(format!(
                "backup sources {} and {} map to the same or nested remote paths ({:?}, {:?})",
                k.local.display(),
                s.local.display(),
                k.rel,
                s.rel
            )));
        }
        kept.push(s);
    }
    Ok(kept)
}

/// Snapshot the database, prune old snapshots, sync snapshots and copy the extra dirs and listed paths.
pub fn backup(store: &Store, plan: &Plan, rc: &Rclone) -> Result<Report, BackupError> {
    check_remote(&plan.remote)?;
    let snap_rel = remote_rel(&plan.root, &plan.snapshots_dir)?;
    let mut report = Report::default();
    let mut sources = Vec::new();
    for dir in &plan.extra_dirs {
        let rel = remote_rel(&plan.root, dir)?;
        if dir.is_dir() {
            sources.push(Source { local: dir.clone(), rel, dir: true });
        } else {
            report.skipped.push(dir.display().to_string());
        }
    }
    for pattern in &plan.paths {
        let found = paths::expand(&plan.root, pattern)?;
        if found.is_empty() {
            report.skipped.push(pattern.clone());
        }
        for rel in found {
            let local = plan.root.join(&rel);
            sources.push(Source { dir: local.is_dir(), local, rel: rel_string(&rel) });
        }
    }
    let sources = check_remote_paths(&snap_rel, sources)?;

    snapshot::create(store, &plan.snapshots_dir)?;
    snapshot::prune(&plan.snapshots_dir, plan.keep)?;
    rc.sync_dir(&plan.snapshots_dir, &join(&plan.remote, &snap_rel))?;
    report.uploaded.push(snap_rel);
    for s in sources {
        let dest = join(&plan.remote, &s.rel);
        if s.dir {
            rc.copy_dir(&s.local, &dest)?;
        } else {
            rc.copy_file(&s.local, &dest)?;
        }
        report.uploaded.push(s.rel);
    }
    Ok(report)
}

/// Copy the remote into `to`, which must not exist or be empty. Returns the newest restored snapshot.
/// The fetch goes to a temporary sibling directory that is renamed into place on success, so a
/// failed restore leaves nothing behind and can simply be retried.
pub fn restore(rc: &Rclone, from: &str, to: &Path) -> Result<Option<PathBuf>, BackupError> {
    check_remote(from)?;
    if to.exists() && std::fs::read_dir(to)?.next().is_some() {
        return Err(BackupError::Invalid(format!(
            "{} is not empty; restore only writes into a fresh directory",
            to.display()
        )));
    }
    let name = to.file_name().ok_or_else(|| BackupError::Invalid(format!("{} is not a directory name", to.display())))?;
    let parent = match to.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".{}.partial-{}", name.to_string_lossy(), std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir(&tmp)?;
    let done = rc.fetch(from, &tmp).and_then(|()| Ok(std::fs::rename(&tmp, to)?));
    if let Err(e) = done {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(snapshot::newest_under(to)?)
}
