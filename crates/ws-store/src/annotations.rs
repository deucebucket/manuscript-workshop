use crate::{events, Result, Store, StoreError};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use ws_core::{now_ms, Annotation, Author, Event, NewAnnotation};

const COLS: &str = "id, author, created_ms, updated_ms, status, manuscript, page, region, kind, body, tags, parent, fields";

fn corrupt(what: &str, e: impl std::fmt::Display) -> StoreError {
    StoreError::Corrupt(format!("{what}: {e}"))
}

type RawRow = (i64, String, i64, i64, Option<String>, String, String, Option<String>, String, String, String, Option<i64>, Option<String>);

fn raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?))
}

fn decode(t: RawRow) -> Result<Annotation> {
    let (id, author, created_ms, updated_ms, status, manuscript, page, region, kind, body, tags, parent, fields) = t;
    Ok(Annotation {
        id,
        author: author.parse().map_err(|e| corrupt("author", e))?,
        created_ms,
        updated_ms,
        status,
        manuscript,
        page,
        region: region.map(|s| serde_json::from_str(&s)).transpose()?,
        kind: serde_json::from_value(json!(kind)).map_err(|e| corrupt("kind", e))?,
        body,
        tags: serde_json::from_str(&tags)?,
        parent,
        fields: fields.map(|f| serde_json::from_str(&f)).transpose()?,
    })
}

fn fetch(conn: &Connection, id: i64) -> Result<Option<Annotation>> {
    conn.query_row(&format!("SELECT {COLS} FROM annotations WHERE id = ?1"), params![id], raw)
        .optional()?
        .map(decode)
        .transpose()
}

impl Store {
    /// Insert an annotation and its `annotation.created` event in one transaction.
    pub fn create_annotation(&self, n: &NewAnnotation, author: &Author) -> Result<(Annotation, Event)> {
        if let Some(region) = &n.region {
            region.validate().map_err(|e| StoreError::Invalid(e.to_string()))?;
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some(p) = n.parent {
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM annotations WHERE id = ?1)", params![p], |r| r.get(0))?;
            if !exists {
                return Err(StoreError::Invalid(format!("parent annotation {p} does not exist")));
            }
        }
        let now = now_ms();
        let kind = serde_json::to_value(n.kind)?;
        let region = n.region.as_ref().map(serde_json::to_string).transpose()?;
        tx.execute(
            "INSERT INTO annotations (author, created_ms, updated_ms, status, manuscript, page, region, kind, body, tags, parent, fields)
             VALUES (?1, ?2, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![author.to_string(), now, n.manuscript, n.page, region, kind.as_str().unwrap_or_default(), n.body, serde_json::to_string(&n.tags)?, n.parent,
                    n.fields.as_ref().map(serde_json::to_string).transpose()?],
        )?;
        let id = tx.last_insert_rowid();
        let ann = fetch(&tx, id)?.ok_or_else(|| StoreError::NotFound(format!("annotation {id}")))?;
        let ev = events::insert(
            &tx,
            author,
            "annotation.created",
            json!({"id": id, "manuscript": n.manuscript, "page": n.page}),
        )?;
        tx.commit()?;
        Ok((ann, ev))
    }

    /// Patch body/status/tags (author of the annotation is unchanged) and emit `annotation.updated`.
    pub fn update_annotation(
        &self,
        id: i64,
        body: Option<String>,
        status: Option<String>,
        tags: Option<Vec<String>>,
        author: &Author,
    ) -> Result<(Annotation, Event)> {
        self.update_annotation_fields(id, body, status, tags, None, author)
    }

    /// Like `update_annotation`, also replacing the template fields when `fields` is given.
    pub fn update_annotation_fields(
        &self,
        id: i64,
        body: Option<String>,
        status: Option<String>,
        tags: Option<Vec<String>>,
        fields: Option<serde_json::Value>,
        author: &Author,
    ) -> Result<(Annotation, Event)> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let cur = fetch(&tx, id)?.ok_or_else(|| StoreError::NotFound(format!("annotation {id}")))?;
        let body = body.unwrap_or(cur.body);
        let status = status.or(cur.status);
        let tags = tags.unwrap_or(cur.tags);
        let fields = fields.or(cur.fields);
        tx.execute(
            "UPDATE annotations SET body = ?1, status = ?2, tags = ?3, updated_ms = ?4, fields = ?6 WHERE id = ?5",
            params![body, status, serde_json::to_string(&tags)?, now_ms(), id, fields.as_ref().map(serde_json::to_string).transpose()?],
        )?;
        let ann = fetch(&tx, id)?.ok_or_else(|| StoreError::NotFound(format!("annotation {id}")))?;
        let ev = events::insert(
            &tx,
            author,
            "annotation.updated",
            json!({"id": id, "manuscript": ann.manuscript, "page": ann.page}),
        )?;
        tx.commit()?;
        Ok((ann, ev))
    }

    pub fn list_annotations(&self, slug: &str, page: &str) -> Result<Vec<Annotation>> {
        let conn = self.conn();
        let mut st = conn.prepare(&format!(
            "SELECT {COLS} FROM annotations WHERE manuscript = ?1 AND page = ?2 ORDER BY id"
        ))?;
        let rows = st.query_map(params![slug, page], raw)?;
        rows.map(|r| decode(r?)).collect()
    }
}
