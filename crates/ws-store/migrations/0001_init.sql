CREATE TABLE manuscripts (
    slug        TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    source      TEXT NOT NULL,          -- JSON of ws_core::Source
    license     TEXT,
    imported_ms INTEGER NOT NULL
);

CREATE TABLE pages (
    manuscript   TEXT NOT NULL REFERENCES manuscripts(slug),
    page         TEXT NOT NULL,
    label        TEXT NOT NULL,
    page_order   INTEGER NOT NULL,
    image_sha256 TEXT NOT NULL,
    image_width  INTEGER NOT NULL,
    image_height INTEGER NOT NULL,
    image_path   TEXT NOT NULL,
    PRIMARY KEY (manuscript, page)
);

CREATE TABLE annotations (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    author     TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    status     TEXT,
    manuscript TEXT NOT NULL,
    page       TEXT NOT NULL,
    region     TEXT,                    -- JSON of ws_core::Region
    kind       TEXT NOT NULL,
    body       TEXT NOT NULL,
    tags       TEXT NOT NULL,           -- JSON array of strings
    parent     INTEGER REFERENCES annotations(id)
);
CREATE INDEX annotations_page ON annotations(manuscript, page);

CREATE TABLE events (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms   INTEGER NOT NULL,
    author  TEXT NOT NULL,
    kind    TEXT NOT NULL,
    payload TEXT NOT NULL               -- JSON
);

CREATE TABLE agent_tokens (
    token_sha256 TEXT PRIMARY KEY,      -- hex sha256 of the token; plaintext is never stored
    name         TEXT NOT NULL,
    created_ms   INTEGER NOT NULL
);
