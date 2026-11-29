-- Generic versioned records (findings, test definitions, test results, page
-- text layers). Append-only: every change is a new row; the highest id per
-- (collection, manuscript, key) is the current version. A row with
-- deleted = 1 hides the record but keeps its history.
CREATE TABLE records (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    collection TEXT NOT NULL,
    manuscript TEXT NOT NULL,
    key        TEXT NOT NULL,
    page       TEXT,                    -- NULL = the whole manuscript
    body       TEXT NOT NULL,           -- JSON object
    deleted    INTEGER NOT NULL DEFAULT 0,
    author     TEXT NOT NULL,
    ts_ms      INTEGER NOT NULL
);
CREATE INDEX records_latest ON records(collection, manuscript, key, id);
CREATE INDEX records_page ON records(collection, manuscript, page);

-- Chat with the research assistant: one row per message, grouped by conversation.
CREATE TABLE chat_messages (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation TEXT NOT NULL,
    author       TEXT NOT NULL,
    role         TEXT NOT NULL,         -- user | assistant | notice
    content      TEXT NOT NULL,
    meta         TEXT NOT NULL,         -- JSON object
    ts_ms        INTEGER NOT NULL
);
CREATE INDEX chat_messages_conversation ON chat_messages(conversation, id);
