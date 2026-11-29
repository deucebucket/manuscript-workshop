//! SQLite store: manuscripts, pages, annotations, the event log and agent tokens.
//! Synchronous; async callers wrap calls in `spawn_blocking`.
mod annotations;
mod chat;
mod counts;
mod events;
mod manuscripts;
mod migrate;
mod records;
mod removal;
mod tokens;

pub use chat::{ChatConversation, ChatMessage, CHAT_ROLES, EVENT_CHAT_MESSAGE};
pub use counts::EVENT_COUNTS_UPDATED;
pub use records::{PagePolicy, Precondition, Record, RecordMeta, RecordWrite, EVENT_RECORD_UPDATED};
pub use manuscripts::{page_id_problem, EVENT_MANUSCRIPT_IMPORTED};
pub use removal::{ManuscriptRefs, RemovedRows, EVENT_IMPORT_REMOVED};

use rusqlite::Connection;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid stored data: {0}")]
    Corrupt(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    /// A conditional write found the record changed (compare-and-swap failed).
    #[error("conflict: {0}")]
    Conflict(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    /// Open (creating if needed) the database in WAL mode and apply migrations.
    pub fn open(path: &Path) -> Result<Store> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate::run(&mut conn)?;
        Ok(Store { conn: Arc::new(Mutex::new(conn)) })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A poisoned lock only means another thread panicked; SQLite state is still consistent.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Consistent online copy using SQLite's backup API.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        let conn = self.conn();
        let mut dst = Connection::open(path)?;
        let backup = rusqlite::backup::Backup::new(&conn, &mut dst)?;
        backup.run_to_completion(256, std::time::Duration::from_millis(5), None)?;
        Ok(())
    }
}
