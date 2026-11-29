//! Removing a manuscript's rows (import undo). Annotations, records and
//! measurements that point at it are never deleted here: they are counted so
//! the caller can report them.
use crate::{events, Result, Store};
use rusqlite::params;
use serde_json::json;
use ws_core::Author;

/// Event appended when a manuscript is removed.
pub const EVENT_IMPORT_REMOVED: &str = "import.removed";

/// How much user work still points at a manuscript slug.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ManuscriptRefs {
    pub annotations: u64,
    /// Distinct live records (latest version per key, not deleted).
    pub records: u64,
    pub measurements: u64,
}

/// What [`Store::remove_manuscript`] deleted and what it left.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemovedRows {
    pub pages: u64,
    pub manuscript: bool,
    pub left_behind: ManuscriptRefs,
}

fn refs(conn: &rusqlite::Connection, slug: &str) -> Result<ManuscriptRefs> {
    let count = |sql: &str| -> Result<u64> { Ok(conn.query_row(sql, params![slug], |r| r.get::<_, i64>(0))? as u64) };
    Ok(ManuscriptRefs {
        annotations: count("SELECT COUNT(*) FROM annotations WHERE manuscript = ?1")?,
        records: count(
            "SELECT COUNT(*) FROM records r WHERE r.manuscript = ?1 AND r.deleted = 0 AND r.id = \
             (SELECT MAX(id) FROM records WHERE collection = r.collection AND manuscript = r.manuscript AND key = r.key)",
        )?,
        measurements: count("SELECT COUNT(*) FROM page_measurements WHERE manuscript = ?1")?,
    })
}

impl Store {
    /// Annotations, records and measurements that point at `slug`.
    pub fn manuscript_refs(&self, slug: &str) -> Result<ManuscriptRefs> {
        refs(&self.conn(), slug)
    }

    /// Delete the pages and the manuscript row of `slug` and append an
    /// `import.removed` event, in one transaction. Everything else that
    /// mentions the slug stays, and is counted in the result.
    pub fn remove_manuscript(&self, slug: &str, author: &Author) -> Result<RemovedRows> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let left_behind = refs(&tx, slug)?;
        let pages = tx.execute("DELETE FROM pages WHERE manuscript = ?1", params![slug])? as u64;
        let manuscript = tx.execute("DELETE FROM manuscripts WHERE slug = ?1", params![slug])? > 0;
        let payload = json!({
            "slug": slug,
            "pages": pages,
            "annotations": left_behind.annotations,
            "records": left_behind.records,
            "measurements": left_behind.measurements,
        });
        events::insert(&tx, author, EVENT_IMPORT_REMOVED, payload)?;
        tx.commit()?;
        Ok(RemovedRows { pages, manuscript, left_behind })
    }
}
