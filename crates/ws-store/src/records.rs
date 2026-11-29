//! Generic versioned records: findings, test definitions and results, page
//! text layers. Append-only; the latest row per (collection, manuscript, key)
//! is the current version, and a write identical to it writes nothing.
use crate::{events, Result, Store, StoreError};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use ws_core::{now_ms, Author, Event};

/// Kind of the event a record write or delete emits.
pub const EVENT_RECORD_UPDATED: &str = "record.updated";

/// One version of a record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Record {
    pub collection: String,
    pub manuscript: String,
    pub key: String,
    pub page: Option<String>,
    pub body: Value,
    /// 1 for the first version, counting every write (deletes included).
    pub version: i64,
    pub author: Author,
    pub ts_ms: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// A record listed without its body (see [`Store::list_record_meta`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordMeta {
    pub key: String,
    pub version: i64,
    pub author: Author,
    pub ts_ms: i64,
    /// The requested top-level body fields (strings; null when absent or not a string).
    pub fields: serde_json::Map<String, Value>,
    /// Size of the stored body in bytes.
    pub bytes: usize,
}

/// Which page the record's latest row (deleted rows included) may be on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PagePolicy {
    #[default]
    Any,
    /// The record must not exist yet, or its latest row must be on exactly this page.
    MustBe(Option<String>),
}

/// Conditions checked inside the write's transaction (compare-and-swap).
/// The default checks nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Precondition {
    pub page: PagePolicy,
    /// The record must exist and its latest version must be this one.
    pub version: Option<i64>,
}

/// A record to write. `body` must be a JSON object.
#[derive(Debug, Clone)]
pub struct RecordWrite<'a> {
    pub collection: &'a str,
    pub manuscript: &'a str,
    pub key: &'a str,
    pub page: Option<&'a str>,
    pub body: Value,
}

type Raw = (String, String, String, Option<String>, String, i64, String, i64, i64);

const COLS: &str = "r.collection, r.manuscript, r.key, r.page, r.body, r.deleted, r.author, r.ts_ms,
    (SELECT COUNT(*) FROM records v WHERE v.collection = r.collection AND v.manuscript = r.manuscript
       AND v.key = r.key AND v.id <= r.id)";

fn raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?))
}

fn decode(t: Raw) -> Result<Record> {
    let (collection, manuscript, key, page, body, deleted, author, ts_ms, version) = t;
    Ok(Record {
        collection,
        manuscript,
        key,
        page,
        body: serde_json::from_str(&body)?,
        version,
        author: author.parse().map_err(|e| StoreError::Corrupt(format!("record author: {e}")))?,
        ts_ms,
        deleted: deleted != 0,
    })
}

const LATEST: &str = "r.id = (SELECT MAX(id) FROM records x
    WHERE x.collection = r.collection AND x.manuscript = r.manuscript AND x.key = r.key)";

fn latest(conn: &Connection, collection: &str, manuscript: &str, key: &str) -> Result<Option<Record>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM records r WHERE r.collection = ?1 AND r.manuscript = ?2 AND r.key = ?3 AND {LATEST}"),
        params![collection, manuscript, key],
        raw,
    )
    .optional()?
    .map(decode)
    .transpose()
}

fn insert(conn: &Connection, w: &RecordWrite<'_>, body: &str, deleted: bool, author: &Author) -> Result<Event> {
    conn.execute(
        "INSERT INTO records (collection, manuscript, key, page, body, deleted, author, ts_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![w.collection, w.manuscript, w.key, w.page, body, deleted as i64, author.to_string(), now_ms()],
    )?;
    events::insert(
        conn,
        author,
        EVENT_RECORD_UPDATED,
        json!({"collection": w.collection, "manuscript": w.manuscript, "key": w.key, "page": w.page}),
    )
}

impl Store {
    /// Write a new version unless it equals the current one. Returns the
    /// current record and the event, if anything was written.
    pub fn put_record(&self, w: &RecordWrite<'_>, author: &Author) -> Result<(Record, Option<Event>)> {
        self.put_record_if(w, author, &Precondition::default())
    }

    /// [`put_record`](Self::put_record) that first checks `pre` against the
    /// latest row in the same transaction; a mismatch is `StoreError::Conflict`
    /// and writes nothing.
    pub fn put_record_if(&self, w: &RecordWrite<'_>, author: &Author, pre: &Precondition) -> Result<(Record, Option<Event>)> {
        if w.collection.is_empty() || w.manuscript.is_empty() || w.key.is_empty() {
            return Err(StoreError::Invalid("collection, manuscript and key must not be empty".into()));
        }
        if !w.body.is_object() {
            return Err(StoreError::Invalid("record body must be a JSON object".into()));
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let current = latest(&tx, w.collection, w.manuscript, w.key)?;
        if let PagePolicy::MustBe(want) = &pre.page {
            if let Some(cur) = &current {
                if cur.page != *want {
                    return Err(StoreError::Conflict(format!("record {} is on page {:?}, not {:?}", w.key, cur.page, want)));
                }
            }
        }
        if let Some(v) = pre.version {
            if current.as_ref().map(|c| c.version) != Some(v) {
                return Err(StoreError::Conflict(format!("record {} is not at version {v}", w.key)));
            }
        }
        if let Some(cur) = current {
            if !cur.deleted && cur.page.as_deref() == w.page && cur.body == w.body {
                return Ok((cur, None));
            }
        }
        let ev = insert(&tx, w, &serde_json::to_string(&w.body)?, false, author)?;
        let rec = latest(&tx, w.collection, w.manuscript, w.key)?
            .ok_or_else(|| StoreError::NotFound(format!("record {}", w.key)))?;
        tx.commit()?;
        Ok((rec, Some(ev)))
    }

    /// Hide a record (its history stays). `None` if it was already deleted.
    pub fn delete_record(&self, collection: &str, manuscript: &str, key: &str, author: &Author) -> Result<Option<Event>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let cur = latest(&tx, collection, manuscript, key)?
            .ok_or_else(|| StoreError::NotFound(format!("{collection} {key:?} in {manuscript:?}")))?;
        if cur.deleted {
            return Ok(None);
        }
        let w = RecordWrite { collection, manuscript, key, page: cur.page.as_deref(), body: cur.body.clone() };
        let ev = insert(&tx, &w, &serde_json::to_string(&cur.body)?, true, author)?;
        tx.commit()?;
        Ok(Some(ev))
    }

    /// The current version, if the record exists and is not deleted.
    pub fn get_record(&self, collection: &str, manuscript: &str, key: &str) -> Result<Option<Record>> {
        Ok(latest(&self.conn(), collection, manuscript, key)?.filter(|r| !r.deleted))
    }

    /// A change stamp for some collections of a manuscript: the newest row id among them (0 when empty).
    /// Records are append-only (a write or a delete adds a row), so the stamp moves on every change.
    pub fn collections_stamp(&self, collections: &[&str], manuscript: &str) -> Result<i64> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT COALESCE(MAX(id), 0) FROM records WHERE collection = ?1 AND manuscript = ?2")?;
        let mut best = 0i64;
        for c in collections {
            best = best.max(st.query_row(params![c, manuscript], |r| r.get::<_, i64>(0))?);
        }
        Ok(best)
    }

    /// Whether any manuscript has ever had a record written in one of `collections` (deletions
    /// are not looked at): a cheap "does this feature have data" check.
    pub fn any_records(&self, collections: &[&str]) -> Result<bool> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT EXISTS(SELECT 1 FROM records WHERE collection = ?1 AND deleted = 0)")?;
        for c in collections {
            if st.query_row(params![c], |r| r.get::<_, bool>(0))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Current, undeleted records of a collection, optionally only those on `page`, by key.
    pub fn list_records(&self, collection: &str, manuscript: &str, page: Option<&str>) -> Result<Vec<Record>> {
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT {COLS} FROM records r
             WHERE r.collection = ?1 AND r.manuscript = ?2 AND (?3 IS NULL OR r.page = ?3) AND {LATEST}
               AND r.deleted = 0
             ORDER BY r.key"
        ))?;
        let rows = st.query_map(params![collection, manuscript, page], raw)?;
        rows.map(|r| decode(r?)).collect()
    }

    /// Current, undeleted records of a collection without their bodies: key, version, author, time
    /// and the listed top-level string fields of the body (read in SQLite, so big bodies are never
    /// decoded here).
    pub fn list_record_meta(&self, collection: &str, manuscript: &str, fields: &[&str]) -> Result<Vec<RecordMeta>> {
        if fields.iter().any(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
            return Err(StoreError::Invalid("field names are letters, digits and _".into()));
        }
        let picks: String = fields.iter().map(|f| format!(", json_extract(r.body, '$.{f}')")).collect();
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT r.key, r.author, r.ts_ms, length(r.body),
               (SELECT COUNT(*) FROM records v WHERE v.collection = r.collection AND v.manuscript = r.manuscript
                  AND v.key = r.key AND v.id <= r.id){picks}
             FROM records r WHERE r.collection = ?1 AND r.manuscript = ?2 AND r.deleted = 0
               AND r.id = (SELECT MAX(id) FROM records x
                 WHERE x.collection = r.collection AND x.manuscript = r.manuscript AND x.key = r.key)
             ORDER BY r.key"
        ))?;
        let rows = st.query_map(params![collection, manuscript], |r| {
            let mut picked = serde_json::Map::new();
            for (i, f) in fields.iter().enumerate() {
                let v = match r.get_ref(5 + i)? {
                    rusqlite::types::ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                    _ => Value::Null,
                };
                picked.insert((*f).to_string(), v);
            }
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, picked))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (key, author, ts_ms, bytes, version, fields) = row?;
            out.push(RecordMeta {
                key,
                version,
                author: author.parse().map_err(|e| StoreError::Corrupt(format!("record author: {e}")))?,
                ts_ms,
                fields,
                bytes: bytes.max(0) as usize,
            });
        }
        Ok(out)
    }

    /// Current, undeleted records of a collection on one page, without decoding their bodies:
    /// key, version, author and time, plus the listed top-level body fields (any JSON scalar) and,
    /// for each name in `lengths`, the length of that top-level array (as `<name>_len`).
    /// Read in SQLite, so a page's multi-megabyte bodies are never parsed here.
    pub fn list_page_record_meta(&self, collection: &str, manuscript: &str, page: &str, fields: &[&str], lengths: &[&str]) -> Result<Vec<RecordMeta>> {
        let plain = |f: &&str| !f.is_empty() && f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !fields.iter().all(plain) || !lengths.iter().all(plain) {
            return Err(StoreError::Invalid("field names are letters, digits and _".into()));
        }
        let picks: String = fields
            .iter()
            .map(|f| format!(", json_extract(r.body, '$.{f}')"))
            .chain(lengths.iter().map(|f| format!(", json_array_length(r.body, '$.{f}')")))
            .collect();
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT r.key, r.author, r.ts_ms, length(r.body),
               (SELECT COUNT(*) FROM records v WHERE v.collection = r.collection AND v.manuscript = r.manuscript
                  AND v.key = r.key AND v.id <= r.id){picks}
             FROM records r WHERE r.collection = ?1 AND r.manuscript = ?2 AND r.page = ?3 AND {LATEST}
               AND r.deleted = 0
             ORDER BY r.key"
        ))?;
        let names: Vec<String> = fields.iter().map(|f| f.to_string()).chain(lengths.iter().map(|f| format!("{f}_len"))).collect();
        let rows = st.query_map(params![collection, manuscript, page], |r| {
            let mut picked = serde_json::Map::new();
            for (i, name) in names.iter().enumerate() {
                use rusqlite::types::ValueRef;
                let v = match r.get_ref(5 + i)? {
                    ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(x) => json!(x),
                    _ => Value::Null,
                };
                picked.insert(name.clone(), v);
            }
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, picked))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (key, author, ts_ms, bytes, version, fields) = row?;
            out.push(RecordMeta {
                key,
                version,
                author: author.parse().map_err(|e| StoreError::Corrupt(format!("record author: {e}")))?,
                ts_ms,
                fields,
                bytes: bytes.max(0) as usize,
            });
        }
        Ok(out)
    }

    /// Every version of a record, oldest first.
    pub fn record_history(&self, collection: &str, manuscript: &str, key: &str) -> Result<Vec<Record>> {
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT {COLS} FROM records r WHERE r.collection = ?1 AND r.manuscript = ?2 AND r.key = ?3 ORDER BY r.id"
        ))?;
        let rows = st.query_map(params![collection, manuscript, key], raw)?;
        rows.map(|r| decode(r?)).collect()
    }
}
