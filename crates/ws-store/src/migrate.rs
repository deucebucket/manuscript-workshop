use crate::Result;
use rusqlite::Connection;

/// Ordered migrations; index + 1 is the schema version stored in `PRAGMA user_version`.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_page_measurements.sql"),
    include_str!("../migrations/0003_records_and_chat.sql"),
    include_str!("../migrations/0004_count_detail.sql"),
    include_str!("../migrations/0005_annotation_fields.sql"),
];

pub(crate) fn run(conn: &mut Connection) -> Result<()> {
    let current = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}
