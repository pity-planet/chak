//! Append-only list. Never edit a migration that has shipped; add a new one.

pub const MIGRATIONS: &[&str] = &[
    // 1: settings, modules and the redacted run ledger
    "CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
     CREATE TABLE modules(id TEXT PRIMARY KEY, enabled INTEGER NOT NULL CHECK(enabled IN (0,1))) STRICT;
     CREATE TABLE run_ledger(
        id INTEGER PRIMARY KEY, at TEXT NOT NULL, request_id TEXT NOT NULL, command TEXT NOT NULL,
        source TEXT NOT NULL, outcome TEXT NOT NULL, duration_ms INTEGER NOT NULL) STRICT;",
    // 2: project, widget, permission, job and history metadata
    "CREATE TABLE projects(
        id TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT, archived INTEGER NOT NULL DEFAULT 0,
        rev INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL) STRICT;
     CREATE TABLE widgets(
        id TEXT PRIMARY KEY, kind TEXT NOT NULL, props TEXT NOT NULL DEFAULT '{}',
        layout TEXT NOT NULL DEFAULT '{}', enabled INTEGER NOT NULL DEFAULT 1, rev INTEGER NOT NULL DEFAULT 1) STRICT;
     CREATE TABLE permission_choices(
        capability TEXT PRIMARY KEY, choice TEXT NOT NULL CHECK(choice IN ('allowed','declined')), at TEXT NOT NULL) STRICT;
     CREATE TABLE jobs(
        id TEXT PRIMARY KEY, kind TEXT NOT NULL,
        status TEXT NOT NULL CHECK(status IN ('queued','running','cancelling','succeeded','failed','partial')),
        progress REAL NOT NULL DEFAULT 0, error_code TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL) STRICT;
     CREATE TABLE history(
        id INTEGER PRIMARY KEY, source TEXT NOT NULL, kind TEXT NOT NULL, pointer TEXT,
        at TEXT NOT NULL, expires_at TEXT) STRICT;
     CREATE INDEX history_expiry ON history(expires_at) WHERE expires_at IS NOT NULL;",
    // 3: window layouts and the recovery journal for edge slots
    "CREATE TABLE window_layouts(id TEXT PRIMARY KEY, created_at TEXT NOT NULL, body TEXT NOT NULL) STRICT;
     CREATE TABLE window_recovery(slot INTEGER PRIMARY KEY, body TEXT NOT NULL) STRICT;",
    // 4: small things the user writes down: notes, checklist, habits, days. Deleting only marks a row.
    "CREATE TABLE items(
        id TEXT PRIMARY KEY, kind TEXT NOT NULL, body TEXT NOT NULL, position REAL NOT NULL,
        created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT) STRICT;
     CREATE INDEX items_by_kind ON items(kind, position) WHERE deleted_at IS NULL;",
    // 5: the memory. The index holds pairs of letters only and gives rows back by number.
    "CREATE TABLE memory(
        id INTEGER PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('text','link','file')), body TEXT NOT NULL,
        target TEXT, source TEXT, at INTEGER NOT NULL, bytes INTEGER NOT NULL) STRICT;
     CREATE INDEX memory_by_time ON memory(at);
     CREATE INDEX memory_by_size ON memory(bytes);
     CREATE VIRTUAL TABLE memory_index USING fts5(grams, initials, content='', contentless_delete=1,
        tokenize='unicode61 remove_diacritics 0');",
    // 6: journal of files moved by rules. An entry is written before its file is touched.
    "CREATE TABLE flow_journal(
        id INTEGER PRIMARY KEY, batch INTEGER NOT NULL, rule TEXT NOT NULL, at TEXT NOT NULL, entry TEXT NOT NULL,
        state TEXT NOT NULL DEFAULT 'planned' CHECK(state IN ('planned','done','failed','undone'))) STRICT;
     CREATE INDEX flow_by_batch ON flow_journal(batch);",    "ALTER TABLE memory ADD COLUMN project TEXT;
     ALTER TABLE memory ADD COLUMN reason TEXT;
     ALTER TABLE flow_journal ADD COLUMN failure TEXT; ALTER TABLE flow_journal ADD COLUMN retry TEXT;",
    // 8: songs that were heard
    "CREATE TABLE songs(
        id INTEGER PRIMARY KEY, at TEXT NOT NULL, player TEXT NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL,
        album TEXT NOT NULL, key TEXT NOT NULL) STRICT;",
    // 9: the same list also keeps when a song became a favourite and when it was none any more
    "ALTER TABLE songs ADD COLUMN what TEXT NOT NULL DEFAULT 'heard';
     CREATE INDEX songs_by_time ON songs(at);",
];
