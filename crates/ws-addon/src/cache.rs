//! A cache of [`Candidate::read`] for listings that run often (`GET /api/addons`): an add-on's
//! manifest is parsed and its wasm hashed again only when one of the two files changed (size,
//! modification time and, on Unix, inode and change time). Listing only: approving and running
//! an add-on always read and hash the files afresh.
use crate::host::Candidate;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: (i64, i64),
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Some(Stamp {
        len: m.len(),
        modified: m.modified().ok(),
        #[cfg(unix)]
        ino: m.ino(),
        #[cfg(unix)]
        ctime: (m.ctime(), m.ctime_nsec()),
    })
}

#[derive(Debug, Clone)]
struct Entry {
    manifest: Option<Stamp>,
    /// The wasm file the manifest names and its stamp (none when the manifest could not be read).
    wasm: Option<(PathBuf, Option<Stamp>)>,
    found: Result<Candidate, String>,
}

/// Cached reads of the add-ons under one or more directories.
#[derive(Debug, Default)]
pub struct CandidateCache {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    /// Full reads done (for tests).
    reads: Mutex<u64>,
}

impl CandidateCache {
    pub fn new() -> CandidateCache {
        CandidateCache::default()
    }

    /// Like [`Candidate::scan`], reusing the previous result of an add-on whose files did not change.
    pub fn scan(&self, root: &Path) -> Vec<(PathBuf, Result<Candidate, String>)> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("addon.toml").is_file())
            .collect();
        dirs.sort();
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|d, _| !d.starts_with(root) || dirs.contains(d));
        dirs.into_iter()
            .map(|d| {
                let manifest = stamp(&d.join("addon.toml"));
                let fresh = entries.get(&d).is_some_and(|e| {
                    manifest.is_some()
                        && e.manifest == manifest
                        && e.wasm.as_ref().is_none_or(|(path, s)| stamp(path) == *s)
                });
                if !fresh {
                    *self.reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                    let found = Candidate::read(&d).map_err(|e| e.to_string());
                    let wasm = found.as_ref().ok().and_then(|c| c.manifest.entry.as_deref()).map(|entry| {
                        let path = d.join(entry);
                        let s = stamp(&path);
                        (path, s)
                    });
                    entries.insert(d.clone(), Entry { manifest, wasm, found });
                }
                let found = entries[&d].found.clone();
                (d, found)
            })
            .collect()
    }

    /// How many add-ons were read in full (not served from the cache) so far.
    pub fn full_reads(&self) -> u64 {
        *self.reads.lock().unwrap_or_else(|e| e.into_inner())
    }
}
