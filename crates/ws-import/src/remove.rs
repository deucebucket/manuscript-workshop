//! Undo an import.
use crate::error::{ImportError, Result};
use crate::job::slug_in_use;
use crate::plan::ImportCtx;
use serde::{Deserialize, Serialize};
use std::path::Path;
use ws_core::Author;
use ws_library::provenance::Layout;

/// What `remove` did, and what still points at the removed manuscript.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveReport {
    pub slug: String,
    pub pages_removed: u64,
    pub manuscript_removed: bool,
    /// The library directory (originals, provenance, tiles) was deleted.
    pub directory_removed: bool,
    /// Never deleted silently: they stay in the database.
    pub annotations_left: u64,
    pub records_left: u64,
    pub measurements_left: u64,
}

/// The directory of `slug` under `library_dir/manuscripts`, if it is a real
/// directory (not a link) that lies inside it.
fn library_dir_of(library_dir: &Path, slug: &str) -> Result<Option<std::path::PathBuf>> {
    let layout = Layout::new(library_dir, slug)?;
    let dir = layout.manuscript_dir;
    let meta = match std::fs::symlink_metadata(&dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ImportError::Io { path: dir, source: e }),
    };
    if !meta.is_dir() {
        return Err(ImportError::Refused(format!("{} is not a directory (a link or a file); not touching it", dir.display())));
    }
    let root = library_dir.join("manuscripts");
    let inside = match (dir.canonicalize(), root.canonicalize()) {
        (Ok(d), Ok(r)) => d.parent() == Some(r.as_path()),
        _ => false,
    };
    if !inside {
        return Err(ImportError::Refused(format!("{} is outside the library; not touching it", dir.display())));
    }
    Ok(Some(dir))
}

/// Delete manuscript `slug`: its page rows and manuscript row (in one
/// transaction, with an `import.removed` event), then its library
/// directory (originals, provenance, tiles). Only `library_dir/manuscripts/<slug>`
/// is ever deleted. Annotations, records and measurements that point at
/// the slug are left alone and counted in the report.
pub fn remove(slug: &str, ctx: &ImportCtx) -> Result<RemoveReport> {
    let dir = library_dir_of(&ctx.library_dir, slug)?; // validates the slug and the path first
    if slug_in_use(&ctx.library_dir, slug) {
        return Err(ImportError::Refused(format!("an import into {slug:?} is still running; cancel it first")));
    }
    if !ctx.store.list_manuscripts()?.iter().any(|m| m.slug == slug) && dir.is_none() {
        return Err(ImportError::NoSuchManuscript(slug.to_string()));
    }
    let rows = ctx.store.remove_manuscript(slug, &Author::Agent("importer".to_string()))?;
    let mut directory_removed = false;
    if let Some(dir) = dir {
        std::fs::remove_dir_all(&dir).map_err(|source| ImportError::Io { path: dir, source })?;
        directory_removed = true;
    }
    Ok(RemoveReport {
        slug: slug.to_string(),
        pages_removed: rows.pages,
        manuscript_removed: rows.manuscript,
        directory_removed,
        annotations_left: rows.left_behind.annotations,
        records_left: rows.left_behind.records,
        measurements_left: rows.left_behind.measurements,
    })
}
