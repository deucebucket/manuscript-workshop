use crate::{Result, Store, StoreError};
use rusqlite::{params, Connection};
use serde_json::Value;
use ws_core::{now_ms, Author, Event};

/// Insert an event inside the caller's transaction/connection.
pub(crate) fn insert(conn: &Connection, author: &Author, kind: &str, payload: Value) -> Result<Event> {
    let ts_ms = now_ms();
    conn.execute(
        "INSERT INTO events (ts_ms, author, kind, payload) VALUES (?1, ?2, ?3, ?4)",
        params![ts_ms, author.to_string(), kind, serde_json::to_string(&payload)?],
    )?;
    Ok(Event { seq: conn.last_insert_rowid(), ts_ms, author: author.clone(), kind: kind.to_string(), payload })
}

impl Store {
    pub fn append_event(&self, author: &Author, kind: &str, payload: Value) -> Result<Event> {
        insert(&self.conn(), author, kind, payload)
    }

    /// `seq` of the newest event, or 0 if the log is empty.
    pub fn last_event_seq(&self) -> Result<i64> {
        Ok(self.conn().query_row("SELECT COALESCE(MAX(seq), 0) FROM events", [], |r| r.get(0))?)
    }

    /// Events with `seq` strictly greater than `seq`, oldest first.
    pub fn events_since(&self, seq: i64, limit: u32) -> Result<Vec<Event>> {
        self.events_since_kind(seq, limit, None)
    }

    /// Like [`Store::events_since`], keeping only events of `kind` when one is given.
    pub fn events_since_kind(&self, seq: i64, limit: u32, kind: Option<&str>) -> Result<Vec<Event>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT seq, ts_ms, author, kind, payload FROM events WHERE seq > ?1 AND (?3 IS NULL OR kind = ?3) ORDER BY seq LIMIT ?2",
        )?;
        let rows = st.query_map(params![seq, limit, kind], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, ts_ms, author, kind, payload) = row?;
            out.push(Event {
                seq,
                ts_ms,
                author: author.parse().map_err(|e| StoreError::Corrupt(format!("event author: {e}")))?,
                kind,
                payload: serde_json::from_str(&payload)?,
            });
        }
        Ok(out)
    }
}
