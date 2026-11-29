use crate::{events, Result, Store, StoreError};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;
use ws_core::{Author, Event, ImageVersion, Manuscript, Page};

/// Kind of the event a page import emits.
pub const EVENT_MANUSCRIPT_IMPORTED: &str = "manuscript.imported";

fn page_from_row(r: &Row<'_>) -> rusqlite::Result<Page> {
    Ok(Page {
        manuscript: r.get(0)?,
        page: r.get(1)?,
        label: r.get(2)?,
        order: r.get(3)?,
        image: ImageVersion { sha256: r.get(4)?, width: r.get(5)?, height: r.get(6)?, rel_path: r.get(7)? },
    })
}

const PAGE_COLS: &str =
    "manuscript, page, label, page_order, image_sha256, image_width, image_height, image_path";

/// Why `id` cannot be a page id, if it cannot: it names a file and a URL segment, so it must be
/// a plain, non-empty name (no separators, no dot-names, no control characters).
pub fn page_id_problem(id: &str) -> Option<&'static str> {
    if id.trim().is_empty() {
        Some("is empty")
    } else if id.contains(['/', '\\']) {
        Some("contains a path separator")
    } else if id.starts_with('.') {
        Some("starts with a dot")
    } else if id.chars().any(char::is_control) {
        Some("contains a control character")
    } else if id.len() > 200 {
        Some("is longer than 200 bytes")
    } else {
        None
    }
}

fn write_page(conn: &Connection, p: &Page) -> Result<()> {
    if let Some(why) = page_id_problem(&p.page) {
        return Err(StoreError::Invalid(format!("page id {:?} {why}", p.page)));
    }
    conn.execute(
        "INSERT INTO pages (manuscript, page, label, page_order, image_sha256, image_width, image_height, image_path)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(manuscript, page) DO UPDATE SET label=excluded.label, page_order=excluded.page_order,
           image_sha256=excluded.image_sha256, image_width=excluded.image_width,
           image_height=excluded.image_height, image_path=excluded.image_path",
        params![p.manuscript, p.page, p.label, p.order, p.image.sha256, p.image.width, p.image.height, p.image.rel_path],
    )?;
    Ok(())
}

fn read_page(conn: &Connection, slug: &str, page: &str) -> Result<Option<Page>> {
    Ok(conn
        .query_row(
            &format!("SELECT {PAGE_COLS} FROM pages WHERE manuscript = ?1 AND page = ?2"),
            params![slug, page],
            page_from_row,
        )
        .optional()?)
}

impl Store {
    pub fn upsert_manuscript(&self, m: &Manuscript) -> Result<()> {
        self.conn().execute(
            "INSERT INTO manuscripts (slug, title, source, license, imported_ms) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(slug) DO UPDATE SET title=excluded.title, source=excluded.source,
               license=excluded.license, imported_ms=excluded.imported_ms",
            params![m.slug, m.title, serde_json::to_string(&m.source)?, m.license, m.imported_ms],
        )?;
        Ok(())
    }

    pub fn upsert_page(&self, p: &Page) -> Result<()> {
        write_page(&self.conn(), p)
    }

    /// Upsert a page and, if that made it new or changed it, append its
    /// `manuscript.imported` event. Returns whether the page changed and
    /// the event emitted; an unchanged page writes and emits nothing.
    /// One transaction: there is never a page without its event, nor the reverse.
    pub fn upsert_page_with_event(&self, p: &Page, author: &Author, payload: Value) -> Result<(bool, Option<Event>)> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if read_page(&tx, &p.manuscript, &p.page)?.as_ref() == Some(p) {
            return Ok((false, None));
        }
        write_page(&tx, p)?;
        let event = events::insert(&tx, author, EVENT_MANUSCRIPT_IMPORTED, payload)?;
        tx.commit()?;
        Ok((true, Some(event)))
    }

    pub fn list_manuscripts(&self) -> Result<Vec<Manuscript>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT slug, title, source, license, imported_ms FROM manuscripts ORDER BY slug")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get(3)?, r.get(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (slug, title, source, license, imported_ms) = row?;
            let source = serde_json::from_str(&source).map_err(|e| StoreError::Corrupt(format!("source: {e}")))?;
            out.push(Manuscript { slug, title, source, license, imported_ms });
        }
        Ok(out)
    }

    pub fn list_pages(&self, slug: &str) -> Result<Vec<Page>> {
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT {PAGE_COLS} FROM pages WHERE manuscript = ?1 ORDER BY page_order, page"
        ))?;
        let rows = st.query_map(params![slug], page_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_page(&self, slug: &str, page: &str) -> Result<Option<Page>> {
        read_page(&self.conn(), slug, page)
    }
}
