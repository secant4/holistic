CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE watch_dirs (
    id      INTEGER PRIMARY KEY,
    path    TEXT NOT NULL UNIQUE COLLATE NOCASE,
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE clips (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE COLLATE NOCASE,
    name         TEXT NOT NULL,
    size_bytes   INTEGER NOT NULL,
    modified_ms  INTEGER NOT NULL,
    created_ms   INTEGER NOT NULL,
    duration_ms  INTEGER,
    width        INTEGER,
    height       INTEGER,
    fps          REAL,
    codec        TEXT,
    audio_streams INTEGER NOT NULL DEFAULT 0,
    partial_hash TEXT NOT NULL,
    game         TEXT NOT NULL DEFAULT '',
    notes        TEXT NOT NULL DEFAULT '',
    rating       INTEGER NOT NULL DEFAULT 0 CHECK (rating BETWEEN 0 AND 5),
    favorite     INTEGER NOT NULL DEFAULT 0,
    missing      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX clips_hash ON clips(partial_hash);
CREATE INDEX clips_created ON clips(created_ms DESC);

CREATE TABLE tags (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE clip_tags (
    clip_id INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
    tag_id  INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (clip_id, tag_id)
) WITHOUT ROWID;

CREATE TABLE editor_projects (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    data       TEXT NOT NULL,
    updated_ms INTEGER NOT NULL
);

CREATE TABLE deck_profiles (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    data       TEXT NOT NULL,
    updated_ms INTEGER NOT NULL
);

CREATE TABLE froobies_items (
    key        TEXT PRIMARY KEY,
    data       TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'claimed', 'dismissed')),
    active     INTEGER NOT NULL DEFAULT 1,
    first_seen_ms INTEGER NOT NULL,
    last_seen_ms  INTEGER NOT NULL
);

CREATE TABLE froobies_state (
    source          TEXT PRIMARY KEY,
    etag            TEXT,
    last_modified   TEXT,
    last_success_ms INTEGER,
    next_allowed_ms INTEGER NOT NULL DEFAULT 0,
    failures        INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT
);

CREATE TABLE telemetry_snapshots (
    at_ms     INTEGER PRIMARY KEY,
    cpu_pct   REAL NOT NULL,
    ram_bytes INTEGER NOT NULL,
    data      TEXT NOT NULL
);
