-- Append-only: every change is a new row; the highest id per
-- (manuscript, page, field) is the current value.
CREATE TABLE page_measurements (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    manuscript TEXT NOT NULL,
    page       TEXT NOT NULL,
    field      TEXT NOT NULL,
    value      INTEGER,                 -- NULL = cleared / not counted
    note       TEXT,
    author     TEXT NOT NULL,
    ts_ms      INTEGER NOT NULL
);
CREATE INDEX page_measurements_latest ON page_measurements(manuscript, page, field, id);
