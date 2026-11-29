//! Per-page measurements (counts). Append-only; the latest row per field wins.
use crate::{events, Result, Store, StoreError};
use rusqlite::{params, Connection};
use serde_json::json;
use ws_core::{now_ms, Author, CountChange, Event, Measurement, MAX_COUNT};

/// Kind of the event a counts change emits.
pub const EVENT_COUNTS_UPDATED: &str = "counts.updated";

type Raw = (String, String, String, Option<i64>, Option<String>, String, i64, Option<String>);

fn decode(t: Raw) -> Result<Measurement> {
    let (manuscript, page, field, value, note, author, ts_ms, data) = t;
    Ok(Measurement {
        data: data.map(|d| serde_json::from_str(&d)).transpose()?,
        manuscript,
        page,
        field,
        value,
        note,
        author: author.parse().map_err(|e| StoreError::Corrupt(format!("measurement author: {e}")))?,
        ts_ms,
    })
}

/// Latest row per (page, field) of the manuscript, or only of `page`.
fn latest(conn: &Connection, slug: &str, page: Option<&str>) -> Result<Vec<Measurement>> {
    let mut st = conn.prepare(
        "SELECT m.manuscript, m.page, m.field, m.value, m.note, m.author, m.ts_ms, m.data
         FROM page_measurements m
         WHERE m.manuscript = ?1 AND (?2 IS NULL OR m.page = ?2)
           AND m.id = (SELECT MAX(id) FROM page_measurements x
                       WHERE x.manuscript = m.manuscript AND x.page = m.page AND x.field = m.field)
         ORDER BY m.page, m.field",
    )?;
    let rows = st.query_map(params![slug, page], row)?;
    rows.map(|r| decode(r?)).collect()
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

impl Store {
    /// Current value of every field recorded on the page.
    pub fn page_counts(&self, slug: &str, page: &str) -> Result<Vec<Measurement>> {
        latest(&self.conn(), slug, Some(page))
    }

    /// Every recorded row of a page, newest first (at most `limit`).
    pub fn page_count_history(&self, slug: &str, page: &str, limit: u32) -> Result<Vec<Measurement>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT manuscript, page, field, value, note, author, ts_ms, data FROM page_measurements
             WHERE manuscript = ?1 AND page = ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![slug, page, limit], row)?;
        rows.map(|r| decode(r?)).collect()
    }

    /// Current value of every recorded (page, field) in the manuscript.
    pub fn manuscript_counts(&self, slug: &str) -> Result<Vec<Measurement>> {
        latest(&self.conn(), slug, None)
    }

    /// Record changes on a page in one transaction. A change that leaves
    /// both value and note as they are writes nothing. Returns the event
    /// (`counts.updated`) if anything was written. Field names are not
    /// checked here: the caller knows which fields are configured.
    pub fn set_counts(&self, slug: &str, page: &str, changes: &[CountChange], author: &Author) -> Result<Option<Event>> {
        self.set_counts_for(slug, page, changes, author, None)
    }

    /// Like [`set_counts`](Self::set_counts), for a writer acting for someone
    /// else (an add-on run by a user): the event payload also carries
    /// `on_behalf_of`.
    pub fn set_counts_for(&self, slug: &str, page: &str, changes: &[CountChange], author: &Author, on_behalf_of: Option<&str>) -> Result<Option<Event>> {
        for c in changes {
            if c.field.is_empty() {
                return Err(StoreError::Invalid("empty field name".into()));
            }
            if c.value.is_some_and(|v| !(0..=MAX_COUNT).contains(&v)) {
                return Err(StoreError::Invalid(format!("{}: value must be between 0 and {MAX_COUNT}", c.field)));
            }
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let current = latest(&tx, slug, Some(page))?;
        let now = now_ms();
        let mut written = Vec::new();
        for c in changes {
            let cur = current.iter().find(|m| m.field == c.field);
            let note = match &c.note {
                Some(n) if n.trim().is_empty() => None,
                Some(n) => Some(n.trim().to_string()),
                None => cur.and_then(|m| m.note.clone()),
            };
            if cur.map_or((None, None, None), |m| (m.value, m.note.clone(), m.data.clone())) == (c.value, note.clone(), c.data.clone()) {
                continue;
            }
            let data = c.data.as_ref().map(serde_json::to_string).transpose()?;
            tx.execute(
                "INSERT INTO page_measurements (manuscript, page, field, value, note, author, ts_ms, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![slug, page, c.field, c.value, note, author.to_string(), now, data],
            )?;
            written.push(c.field.clone());
        }
        if written.is_empty() {
            return Ok(None);
        }
        let ev = events::insert(
            &tx,
            author,
            EVENT_COUNTS_UPDATED,
            match on_behalf_of {
                Some(u) => json!({"manuscript": slug, "page": page, "fields": written, "on_behalf_of": u}),
                None => json!({"manuscript": slug, "page": page, "fields": written}),
            },
        )?;
        tx.commit()?;
        Ok(Some(ev))
    }
}
