//! Local SQLite store: open, integrity check, migrate with backup, recover without deleting anything.

mod memory;
mod migrations;

pub use memory::{Found, Memory, Search};
use migrations::MIGRATIONS;
use ol_core::{AppError, AppResult, ErrorCode, LedgerEntry, ModuleId};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FILE: &str = "operating-layer.db";
const LEDGER_LIMIT: i64 = 5_000;
/// Some years of music.
const SONGS_LIMIT: i64 = 50_000;
const KEPT_BACKUPS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenOutcome {
    Ready,
    Migrated {
        from: usize,
    },
    /// The damaged database was moved aside and a new one started.
    Recovered,
}

pub struct Store {
    memory_db: Option<Result<Connection, ()>>,
    conn: Connection,
    outcome: OpenOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerRow {
    pub at: String,
    pub command: String,
    pub source: String,
    pub outcome: String,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub body: String,
    pub updated_at: String,
}

/// Full metadata for a note row, kept stable for future cloud sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRow {
    pub id: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// What happened to a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SongEvent {
    #[default]
    Heard,
    Liked,
    Unliked,
}
impl SongEvent {
    fn word(self) -> &'static str {
        match self {
            Self::Heard => "heard",
            Self::Liked => "liked",
            Self::Unliked => "unliked",
        }
    }
    fn of(word: &str) -> Self {
        match word {
            "liked" => Self::Liked,
            "unliked" => Self::Unliked,
            _ => Self::Heard,
        }
    }
}
/// One day of music: which, and how many songs were heard and became favourites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SongDay {
    pub day: String,
    pub heard: u32,
    pub liked: u32,
}

/// A song that was heard, or became a favourite.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Song {
    pub id: i64,
    pub at: String,
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub what: SongEvent,
    /// What the player calls it.
    #[serde(skip)]
    pub key: String,
}

/// Files one rule handled in one go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlowBatch {
    pub failure: Option<String>,
    pub batch: i64,
    pub rule: String,
    pub at: String,
    pub done: i64,
    /// Taken back again.
    pub undone: i64,
}

/// Database errors can quote values, so only the error kind reaches the message.
fn db(e: rusqlite::Error) -> AppError {
    let kind = e.sqlite_error_code().map_or_else(|| "other".to_owned(), |c| format!("{c:?}"));
    AppError::internal(format!("데이터를 저장하거나 읽지 못했습니다 ({kind})."))
}
fn io(e: std::io::Error) -> AppError {
    AppError::internal(format!("데이터 파일을 열지 못했습니다 ({:?}).", e.kind()))
}
fn stamp() -> String {
    ol_core::now_rfc3339().chars().filter(char::is_ascii_alphanumeric).collect()
}
fn parse_rfc3339(at: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()
}

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(3))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "secure_delete", true)?;
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), None));
    }
    Ok(conn)
}

fn is_damaged(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase))
}

fn version(conn: &Connection) -> AppResult<usize> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(db)?;
    usize::try_from(v).map_err(|_| AppError::internal("데이터 버전을 확인할 수 없습니다."))
}

fn migrate(conn: &mut Connection, steps: &[&str]) -> AppResult<()> {
    let from = version(conn)?;
    for (i, sql) in steps.iter().enumerate().skip(from) {
        let tx = conn.transaction().map_err(db)?;
        tx.execute_batch(sql).map_err(db)?;
        tx.pragma_update(None, "user_version", i64::try_from(i + 1).unwrap_or(i64::MAX)).map_err(db)?;
        tx.commit().map_err(db)?;
    }
    Ok(())
}

/// Exactly the name this store gives its backups: `backup-v`, three digits, a time and `.db`.
fn is_backup(name: &str) -> bool {
    let Some((version, time)) =
        name.strip_prefix("backup-v").and_then(|n| n.strip_suffix(".db")).and_then(|n| n.split_once('-'))
    else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    version.len() == 3
        && digits(version)
        && time.len() >= 15
        && time.is_char_boundary(8)
        && digits(&time[..8])
        && time[8..].starts_with('T')
        && time.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn files_with_prefix(dir: &Path, prefix: &str) -> AppResult<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let entry = entry.map_err(io)?;
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

impl Store {
    /// A complete copy in one file.
    pub fn copy_to(&self, path: &Path) -> AppResult<()> {
        self.conn.execute("VACUUM INTO ?1", [path.to_string_lossy()]).map(drop).map_err(db)
    }
    /// Lets go of the files. What is stored from here on is lost with the process.
    pub fn close(&mut self) {
        if let Ok(empty) = Connection::open_in_memory() {
            drop(std::mem::replace(&mut self.conn, empty));
        }
    }

    pub fn open(dir: &Path) -> AppResult<Self> {
        Self::open_with(dir, MIGRATIONS)
    }

    fn open_with(dir: &Path, steps: &[&str]) -> AppResult<Self> {
        std::fs::create_dir_all(dir).map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
        }
        let path = dir.join(FILE);
        let mut outcome = OpenOutcome::Ready;
        let mut conn = match connect(&path) {
            Ok(c) => c,
            Err(e) if is_damaged(&e) => {
                let id = stamp();
                for suffix in ["", "-wal", "-shm"] {
                    let from = dir.join(format!("{FILE}{suffix}"));
                    if from.exists() {
                        std::fs::rename(&from, dir.join(format!("damaged-{id}-{FILE}{suffix}"))).map_err(io)?;
                    }
                }
                outcome = OpenOutcome::Recovered;
                connect(&path).map_err(db)?
            }
            Err(e) => return Err(db(e)),
        };
        let from = version(&conn)?;
        if from > steps.len() {
            return Err(AppError::new(
                ErrorCode::Conflict,
                "더 새로운 버전의 앱에서 만든 데이터입니다. 앱을 업데이트하세요. 데이터는 바꾸지 않았습니다.",
            ));
        }
        if from > 0 && from < steps.len() {
            let backup = dir.join(format!("backup-v{from:03}-{}.db", stamp()));
            conn.execute("VACUUM INTO ?1", [backup.to_string_lossy()]).map_err(db)?;
            outcome = OpenOutcome::Migrated { from };
            // Only files this store wrote itself, oldest first.
            let mut backups = files_with_prefix(dir, "backup-v")?;
            backups.retain(|p| p.file_name().is_some_and(|n| is_backup(&n.to_string_lossy())));
            for old in backups.iter().take(backups.len().saturating_sub(KEPT_BACKUPS)) {
                std::fs::remove_file(old).map_err(io)?;
            }
        }
        migrate(&mut conn, steps)?;
        // Jobs cannot survive the process that ran them.
        if steps.len() >= 2 {
            conn.execute(
                "UPDATE jobs SET status='failed', error_code='Interrupted', updated_at=?1
                 WHERE status IN ('queued','running','cancelling')",
                [ol_core::now_rfc3339()],
            )
            .map_err(db)?;
        }
        let mut store = Self { conn, outcome, memory_db: None };
        if steps.len() >= 7 {
            store.open_memory()?;
        }
        Ok(store)
    }

    pub fn outcome(&self) -> &OpenOutcome {
        &self.outcome
    }
    pub fn schema_version(&self) -> AppResult<usize> {
        version(&self.conn)
    }

    pub fn setting(&self, key: &str) -> AppResult<Option<String>> {
        self.conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional().map_err(db)
    }
    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [key, value],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Modules missing from the table are off.
    pub fn enabled_modules(&self) -> AppResult<BTreeSet<ModuleId>> {
        let mut q = self.conn.prepare("SELECT id FROM modules WHERE enabled=1").map_err(db)?;
        let ids = q.query_map([], |r| r.get::<_, String>(0)).map_err(db)?;
        let mut out = BTreeSet::new();
        for id in ids {
            out.extend(ModuleId::from_id(&id.map_err(db)?));
        }
        Ok(out)
    }
    /// Whether it was ever turned on or off by hand.
    pub fn module_decided(&self, module: ModuleId) -> AppResult<bool> {
        self.conn
            .query_row("SELECT EXISTS(SELECT 1 FROM modules WHERE id=?1)", [module.as_str()], |r| r.get(0))
            .map_err(db)
    }
    pub fn set_module(&self, module: ModuleId, enabled: bool) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT INTO modules(id,enabled) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled",
                params![module.as_str(), enabled],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Bodies are JSON owned by the window module.
    pub fn window_layouts(&self) -> AppResult<Vec<String>> {
        self.bodies("SELECT body FROM window_layouts ORDER BY created_at")
    }
    pub fn put_window_layout(&self, id: &str, created_at: &str, body: &str) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO window_layouts(id,created_at,body) VALUES(?1,?2,?3)",
                [id, created_at, body],
            )
            .map(drop)
            .map_err(db)
    }
    pub fn remove_window_layout(&self, id: &str) -> AppResult<bool> {
        self.conn.execute("DELETE FROM window_layouts WHERE id=?1", [id]).map(|n| n > 0).map_err(db)
    }
    pub fn window_recovery(&self) -> AppResult<Vec<String>> {
        self.bodies("SELECT body FROM window_recovery ORDER BY slot")
    }
    pub fn put_window_recovery(&self, slot: u32, body: &str) -> AppResult<()> {
        self.conn
            .execute("INSERT OR REPLACE INTO window_recovery(slot,body) VALUES(?1,?2)", params![slot, body])
            .map(drop)
            .map_err(db)
    }
    pub fn remove_window_recovery(&self, slot: u32) -> AppResult<()> {
        self.conn.execute("DELETE FROM window_recovery WHERE slot=?1", [slot]).map(drop).map_err(db)
    }
    fn bodies(&self, sql: &str) -> AppResult<Vec<String>> {
        let mut q = self.conn.prepare(sql).map_err(db)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }

    pub fn new_flow_batch(&self) -> AppResult<i64> {
        self.conn.query_row("SELECT COALESCE(MAX(batch),0)+1 FROM flow_journal", [], |r| r.get(0)).map_err(db)
    }
    pub fn add_flow_entry(&self, batch: i64, rule: &str, at: &str, entry: &str) -> AppResult<i64> {
        self.conn
            .execute(
                "INSERT INTO flow_journal(batch,rule,at,entry) VALUES(?1,?2,?3,?4)",
                params![batch, rule, at, entry],
            )
            .map_err(db)?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn set_flow_state(&self, id: i64, state: &str) -> AppResult<()> {
        self.conn.execute("UPDATE flow_journal SET state=?2 WHERE id=?1", params![id, state]).map(drop).map_err(db)
    }
    /// What can still be taken back, in the order it was done. An entry left at "planned" by a crash may or may not
    /// have happened; taking it back checks the file first either way.
    pub fn flow_entries(&self, batch: i64) -> AppResult<Vec<(i64, String)>> {
        let mut q = self
            .conn
            .prepare("SELECT id, entry FROM flow_journal WHERE batch=?1 AND state IN ('planned','done') ORDER BY id")
            .map_err(db)?;
        let rows = q.query_map([batch], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    pub fn failed_files(&self, batch: i64) -> AppResult<Vec<String>> {
        let mut q = self
            .conn
            .prepare(
                "SELECT retry FROM flow_journal WHERE batch=?1 AND state='failed' AND retry IS NOT NULL ORDER BY id",
            )
            .map_err(db)?;
        let rows = q.query_map([batch], |row| row.get(0)).map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    pub fn fail_flow(&self, id: i64, why: &str, retry: &str) -> AppResult<()> {
        self.conn
            .execute("UPDATE flow_journal SET state='failed',failure=?2,retry=?3 WHERE id=?1", params![id, why, retry])
            .map(drop)
            .map_err(db)
    }
    pub fn flow_batches(&self, limit: u32) -> AppResult<Vec<FlowBatch>> {
        let mut q = self
            .conn
            .prepare(
                "SELECT batch, MIN(rule), MIN(at), SUM(state IN ('planned','done')), SUM(state='undone'),GROUP_CONCAT(failure,' · ') FROM flow_journal
                 GROUP BY batch ORDER BY batch DESC LIMIT ?1",
            )
            .map_err(db)?;
        let rows = q
            .query_map([limit], |r| {
                Ok(FlowBatch {
                    failure: r.get(5)?,
                    batch: r.get(0)?,
                    rule: r.get(1)?,
                    at: r.get(2)?,
                    done: r.get(3)?,
                    undone: r.get(4)?,
                })
            })
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }

    /// In the user's own order.
    pub fn items(&self, kind: &str, deleted: bool) -> AppResult<Vec<Item>> {
        let mut q = self
            .conn
            .prepare("SELECT id,body,updated_at FROM items WHERE kind=?1 AND (deleted_at IS NOT NULL)=?2 ORDER BY position, id")
            .map_err(db)?;
        let rows = q
            .query_map(params![kind, deleted], |r| Ok(Item { id: r.get(0)?, body: r.get(1)?, updated_at: r.get(2)? }))
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    pub fn replace_alarm(&self, row: &Item, body: &str) -> AppResult<bool> {
        self.conn.execute("UPDATE items SET body=?1, updated_at=?2 WHERE id=?3 AND kind='alarm' AND deleted_at IS NULL AND body=?4",
            params![body,ol_core::now_rfc3339(),row.id,row.body]).map(|n|n==1).map_err(db)
    }

    /// New ones come first. An existing row keeps its place and kind.
    pub fn put_item(&self, id: &str, kind: &str, body: &str) -> AppResult<()> {
        let now = ol_core::now_rfc3339();
        let n = self
            .conn
            .execute(
                "INSERT INTO items(id,kind,body,position,created_at,updated_at)
                 VALUES(?1,?2,?3,(SELECT COALESCE(MIN(position),0)-1 FROM items WHERE kind=?2),?4,?4)
                 ON CONFLICT(id) DO UPDATE SET body=excluded.body, updated_at=excluded.updated_at WHERE kind=excluded.kind",
                [id, kind, body, &now],
            )
            .map_err(db)?;
        if n == 0 {
            return Err(AppError::new(ErrorCode::Conflict, "다른 종류의 항목입니다."));
        }
        Ok(())
    }
    /// Returns the kind. A deleted row can be brought back.
    pub fn set_item_deleted(&self, id: &str, deleted: bool) -> AppResult<String> {
        let at = deleted.then(ol_core::now_rfc3339);
        self.conn
            .query_row("UPDATE items SET deleted_at=?2 WHERE id=?1 RETURNING kind", params![id, at], |r| r.get(0))
            .optional()
            .map_err(db)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "항목을 찾을 수 없습니다."))
    }
    pub fn order_items(&self, kind: &str, ids: &[String]) -> AppResult<()> {
        let mut q = self.conn.prepare("UPDATE items SET position=?3 WHERE id=?1 AND kind=?2").map_err(db)?;
        for (i, id) in ids.iter().enumerate() {
            q.execute(params![id, kind, i as f64]).map_err(db)?;
        }
        Ok(())
    }

    /// Notes sorted newest-first by `updated_at` (or `deleted_at` when listing recently deleted).
    pub fn notes(&self, deleted: bool) -> AppResult<Vec<NoteRow>> {
        let mut q = self
            .conn
            .prepare(
                "SELECT id,body,created_at,updated_at,deleted_at FROM items
                 WHERE kind='note' AND (deleted_at IS NOT NULL)=?1",
            )
            .map_err(db)?;
        let rows = q
            .query_map([deleted], |r| {
                Ok(NoteRow {
                    id: r.get(0)?,
                    body: r.get(1)?,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                    deleted_at: r.get(4)?,
                })
            })
            .map_err(db)?;
        let mut out: Vec<NoteRow> = rows.collect::<Result<_, _>>().map_err(db)?;
        let stamp_of = |row: &NoteRow| {
            let raw = if deleted { row.deleted_at.as_deref().unwrap_or(&row.updated_at) } else { &row.updated_at };
            (parse_rfc3339(raw).map_or(i128::MIN, time::OffsetDateTime::unix_timestamp_nanos), raw.to_owned())
        };
        out.sort_by(|a, b| stamp_of(b).cmp(&stamp_of(a)).then_with(|| a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn note_body(&self, id: &str) -> AppResult<Option<(String, Option<String>)>> {
        self.conn
            .query_row("SELECT body, deleted_at FROM items WHERE id=?1 AND kind='note'", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(db)
    }

    /// Permanently deletes soft-deleted notes older than `days`.
    pub fn purge_expired_notes(&self, days: i64) -> AppResult<usize> {
        let cutoff = time::OffsetDateTime::now_utc() - time::Duration::days(days.max(0));
        self.purge_notes_before(cutoff)
    }

    fn purge_notes_before(&self, cutoff: time::OffsetDateTime) -> AppResult<usize> {
        let mut q = self
            .conn
            .prepare("SELECT id, deleted_at FROM items WHERE kind='note' AND deleted_at IS NOT NULL")
            .map_err(db)?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(db)?;
        let expired: Vec<String> = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)?
            .into_iter()
            .filter_map(|(id, at)| parse_rfc3339(&at).is_some_and(|t| t <= cutoff).then_some(id))
            .collect();
        drop(q);
        let mut removed = 0usize;
        for id in expired {
            removed += self.conn.execute("DELETE FROM items WHERE id=?1 AND kind='note'", [id]).map_err(db)?;
        }
        Ok(removed)
    }

    pub fn remove_note_permanently(&self, id: &str, only_deleted: bool) -> AppResult<bool> {
        self.conn
            .execute(
                "DELETE FROM items WHERE id=?1 AND kind='note' AND (?2=0 OR deleted_at IS NOT NULL)",
                params![id, only_deleted],
            )
            .map(|n| n > 0)
            .map_err(db)
    }

    pub fn clear_deleted_notes(&self) -> AppResult<usize> {
        self.conn.execute("DELETE FROM items WHERE kind='note' AND deleted_at IS NOT NULL", []).map_err(db)
    }

    /// Id and time are given here.
    pub fn add_song(&self, s: &Song) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT INTO songs(at,player,title,artist,album,key,what) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                [ol_core::now_rfc3339().as_str(), &s.player, &s.title, &s.artist, &s.album, &s.key, s.what.word()],
            )
            .map_err(db)?;
        self.conn
            .execute("DELETE FROM songs WHERE id <= ?1", [self.conn.last_insert_rowid() - SONGS_LIMIT])
            .map(drop)
            .map_err(db)
    }
    /// Those that were heard, the latest first; with an id, only that one, whatever it is.
    /// Latest explicit state across days, ignoring playback events.
    pub fn favourites(&self) -> AppResult<Vec<Song>> {
        self.songs_where(
            "what='liked' AND id IN (SELECT max(id) FROM songs WHERE what IN ('liked','unliked')
             GROUP BY player,title,artist,album) ORDER BY id DESC",
            &[],
        )
    }

    pub fn last_favourite(&self, player: &str, title: &str, artist: &str, album: &str) -> AppResult<Option<bool>> {
        let rows = self.songs_where(
            "player=?1 AND title=?2 AND artist=?3 AND album=?4 AND what!='heard' ORDER BY id DESC LIMIT 1",
            &[&player, &title, &artist, &album],
        )?;
        Ok(rows.first().map(|s| s.what == SongEvent::Liked))
    }

    pub fn songs(&self, limit: u32, id: Option<i64>) -> AppResult<Vec<Song>> {
        self.songs_where("(?2 IS NULL AND what='heard') OR id=?2 ORDER BY id DESC LIMIT ?1", params![limit, id])
    }
    /// Everything of one day, in its order. `offset` is how many minutes the clock on the wall is ahead.
    pub fn songs_of(&self, day: &str, offset: i32) -> AppResult<Vec<Song>> {
        self.songs_where("date(at, ?2)=?1 ORDER BY id", params![day, format!("{offset} minutes")])
    }
    /// All days with music, the latest first.
    pub fn song_days(&self, offset: i32) -> AppResult<Vec<SongDay>> {
        let mut q = self
            .conn
            .prepare(
                "SELECT date(at, ?1) AS day, sum(what='heard'), sum(what='liked') FROM songs WHERE day IS NOT NULL
                 GROUP BY day ORDER BY day DESC LIMIT 4000",
            )
            .map_err(db)?;
        let rows = q
            .query_map([format!("{offset} minutes")], |r| {
                Ok(SongDay { day: r.get(0)?, heard: r.get(1)?, liked: r.get(2)? })
            })
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    fn songs_where(&self, which: &str, with: &[&dyn rusqlite::ToSql]) -> AppResult<Vec<Song>> {
        let text = format!("SELECT id,at,player,title,artist,album,key,what FROM songs WHERE {which}");
        let mut q = self.conn.prepare(&text).map_err(db)?;
        let rows = q
            .query_map(with, |r| {
                Ok(Song {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    player: r.get(2)?,
                    title: r.get(3)?,
                    artist: r.get(4)?,
                    album: r.get(5)?,
                    key: r.get(6)?,
                    what: SongEvent::of(&r.get::<_, String>(7)?),
                })
            })
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    pub fn forget_songs(&self) -> AppResult<usize> {
        self.conn.execute("DELETE FROM songs", []).map_err(db)
    }

    pub fn record(&self, e: &LedgerEntry) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT INTO run_ledger(at,request_id,command,source,outcome,duration_ms) VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    ol_core::now_rfc3339(),
                    e.request_id,
                    e.command,
                    e.source.as_str(),
                    e.outcome,
                    i64::try_from(e.duration_ms).unwrap_or(i64::MAX)
                ],
            )
            .map_err(db)?;
        self.conn
            .execute("DELETE FROM run_ledger WHERE id <= ?1", [self.conn.last_insert_rowid() - LEDGER_LIMIT])
            .map_err(db)?;
        Ok(())
    }
    pub fn ledger(&self, limit: u32) -> AppResult<Vec<LedgerRow>> {
        let mut q = self
            .conn
            .prepare("SELECT at,command,source,outcome,duration_ms FROM run_ledger ORDER BY id DESC LIMIT ?1")
            .map_err(db)?;
        let rows = q
            .query_map([limit], |r| {
                Ok(LedgerRow {
                    at: r.get(0)?,
                    command: r.get(1)?,
                    source: r.get(2)?,
                    outcome: r.get(3)?,
                    duration_ms: r.get(4)?,
                })
            })
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }
    pub fn clear_ledger(&self) -> AppResult<usize> {
        self.conn.execute("DELETE FROM run_ledger", []).map_err(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ol_core::Source;

    #[test]
    fn an_alarm_only_replaces_its_live_snapshot() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        s.put_item("a", "alarm", "old").unwrap();
        let row = s.items("alarm", false).unwrap().remove(0);
        s.put_item("a", "alarm", "edited").unwrap();
        assert!(!s.replace_alarm(&row, "off").unwrap());
        let edited = s.items("alarm", false).unwrap().remove(0);
        assert_eq!(edited.body, "edited");
        s.set_item_deleted("a", true).unwrap();
        assert!(!s.replace_alarm(&edited, "off").unwrap());
        s.set_item_deleted("a", false).unwrap();
        assert!(s.replace_alarm(&edited, "off").unwrap());
    }
    fn entry() -> LedgerEntry {
        LedgerEntry {
            request_id: "r".into(),
            command: "c".into(),
            source: Source::LocalUi,
            outcome: "ok",
            duration_ms: 1,
        }
    }

    #[test]
    fn items_keep_their_order_and_can_come_back() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        for id in ["a", "b", "c"] {
            s.put_item(id, "note", id).unwrap();
        }
        let ids = |s: &Store| s.items("note", false).unwrap().into_iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids(&s), ["c", "b", "a"]);
        s.order_items("note", &["b".into(), "a".into(), "c".into()]).unwrap();
        s.put_item("a", "note", "changed").unwrap();
        assert_eq!(ids(&s), ["b", "a", "c"]);
        assert!(s.put_item("a", "habit", "x").is_err());
        assert_eq!(s.set_item_deleted("a", true).unwrap(), "note");
        assert_eq!(ids(&s), ["b", "c"]);
        assert_eq!(s.items("note", true).unwrap()[0].body, "changed");
        s.set_item_deleted("a", false).unwrap();
        assert_eq!(ids(&s), ["b", "a", "c"]);
        assert!(s.set_item_deleted("zzz", true).is_err());
    }

    #[test]
    fn notes_sort_by_modified_time_and_keep_identity() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        s.put_item("note-1", "note", r#"{"text":"첫 메모"}"#).unwrap();
        s.put_item("note-2", "note", r#"{"text":"둘째 메모"}"#).unwrap();
        s.conn
            .execute(
                "UPDATE items SET created_at='2026-12-01T00:00:00Z', updated_at='2026-12-20T09:00:00Z' WHERE id='note-1'",
                [],
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE items SET created_at='2026-12-02T00:00:00Z', updated_at='2026-12-21T09:00:00Z' WHERE id='note-2'",
                [],
            )
            .unwrap();
        let rows = s.notes(false).unwrap();
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["note-2", "note-1"]);
        // Editing note-1 preserves its id and created_at while updating updated_at.
        s.put_item("note-1", "note", r#"{"text":"고친 첫 메모","pinned":true}"#).unwrap();
        let rows = s.notes(false).unwrap();
        assert_eq!(rows[0].id, "note-1");
        assert_eq!(rows[0].created_at, "2026-12-01T00:00:00Z");
        assert_ne!(rows[0].updated_at, "2026-12-20T09:00:00Z");
        assert!(rows[0].deleted_at.is_none());
    }

    #[test]
    fn deleted_notes_expire_after_thirty_days_and_can_be_cleared() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        for id in ["live", "recent", "old"] {
            s.put_item(id, "note", &format!(r#"{{"text":"{id}"}}"#)).unwrap();
        }
        s.conn.execute("UPDATE items SET deleted_at='2026-12-20T00:00:00Z' WHERE id='recent'", []).unwrap();
        s.conn.execute("UPDATE items SET deleted_at='2026-11-29T23:59:59Z' WHERE id='old'", []).unwrap();
        let cutoff = parse_rfc3339("2026-11-30T00:00:00Z").unwrap();
        assert_eq!(s.purge_notes_before(cutoff).unwrap(), 1);
        assert_eq!(s.notes(false).unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["live"]);
        assert_eq!(s.notes(true).unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["recent"]);
        assert!(!s.remove_note_permanently("live", true).unwrap());
        assert!(s.note_body("live").unwrap().is_some());
        assert_eq!(s.clear_deleted_notes().unwrap(), 1);
        assert!(s.notes(true).unwrap().is_empty());
        assert!(s.remove_note_permanently("live", false).unwrap());
        assert!(s.notes(false).unwrap().is_empty());
    }

    #[test]
    fn existing_v4_notes_survive_upgrade() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open_with(d.path(), &MIGRATIONS[..4]).unwrap();
            s.put_item("legacy-1", "note", r#"{"text":"예전 메모"}"#).unwrap();
        }
        let s = Store::open(d.path()).unwrap();
        let rows = s.notes(false).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "legacy-1");
        assert_eq!(rows[0].body, r#"{"text":"예전 메모"}"#);
        assert!(rows[0].deleted_at.is_none());
    }

    #[test]
    fn failed_files_are_not_undoable() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let row = s.add_flow_entry(1, "rule", "now", "entry").unwrap();
        s.fail_flow(row, "실패", "a").unwrap();
        assert_eq!(s.failed_files(1).unwrap(), ["a"]);
        assert!(s.flow_entries(1).unwrap().is_empty());
        assert_eq!(s.flow_batches(10).unwrap()[0].failure.as_deref(), Some("실패"));
    }
    #[test]
    fn fresh_store_has_everything_off() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.schema_version().unwrap(), MIGRATIONS.len());
        assert_eq!(s.outcome(), &OpenOutcome::Ready);
        assert!(s.enabled_modules().unwrap().is_empty());
        assert_eq!(s.setting("theme").unwrap(), None);
    }

    #[test]
    fn a_retired_module_does_not_hide_the_others() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open(d.path()).unwrap();
            s.conn.execute("INSERT INTO modules(id,enabled) VALUES('games',1)", []).unwrap();
            s.set_module(ModuleId::Focus, true).unwrap();
        }
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.enabled_modules().unwrap(), BTreeSet::from([ModuleId::Focus]));
        assert_eq!(
            s.conn.query_row("SELECT enabled FROM modules WHERE id='games'", [], |r| r.get::<_, i32>(0)).unwrap(),
            1
        );
    }

    #[test]
    fn values_survive_reopen() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open(d.path()).unwrap();
            s.set_setting("theme", "dark").unwrap();
            s.set_setting("theme", "light").unwrap();
            s.set_module(ModuleId::File, true).unwrap();
            s.set_module(ModuleId::Flow, true).unwrap();
            s.set_module(ModuleId::Flow, false).unwrap();
        }
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.setting("theme").unwrap().as_deref(), Some("light"));
        assert_eq!(s.enabled_modules().unwrap(), BTreeSet::from([ModuleId::File]));
        // What was turned off stays decided; what was never touched is not.
        let decided = |m| s.module_decided(m).unwrap();
        assert!(decided(ModuleId::File) && decided(ModuleId::Flow) && !decided(ModuleId::Window));
    }

    #[test]
    fn upgrade_keeps_data_and_writes_a_usable_backup() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open_with(d.path(), &MIGRATIONS[..1]).unwrap();
            s.set_setting("theme", "dark").unwrap();
        }
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.outcome(), &OpenOutcome::Migrated { from: 1 });
        assert_eq!(s.setting("theme").unwrap().as_deref(), Some("dark"));
        s.conn.execute("INSERT INTO projects(id,name,created_at) VALUES('p','n','t')", []).unwrap();
        let backups = files_with_prefix(d.path(), "backup-v001-").unwrap();
        assert_eq!(backups.len(), 1);
        let b = Connection::open(&backups[0]).unwrap();
        assert_eq!(version(&b).unwrap(), 1);
        assert_eq!(b.query_row("SELECT value FROM settings", [], |r| r.get::<_, String>(0)).unwrap(), "dark");
    }

    #[test]
    fn failed_migration_rolls_back() {
        let d = tempfile::tempdir().unwrap();
        Store::open_with(d.path(), &MIGRATIONS[..1]).unwrap().set_setting("k", "v").unwrap();
        let bad = [MIGRATIONS[0], "CREATE TABLE half(x); INSERT INTO missing VALUES(1);"];
        assert!(Store::open_with(d.path(), &bad).is_err());
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.setting("k").unwrap().as_deref(), Some("v"));
        let half: i64 =
            s.conn.query_row("SELECT count(*) FROM sqlite_master WHERE name='half'", [], |r| r.get(0)).unwrap();
        assert_eq!(half, 0);
    }

    #[test]
    fn damaged_file_is_kept_and_a_new_store_starts() {
        let d = tempfile::tempdir().unwrap();
        let junk = vec![0x5a_u8; 8192];
        std::fs::write(d.path().join(FILE), &junk).unwrap();
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.outcome(), &OpenOutcome::Recovered);
        s.set_setting("k", "v").unwrap();
        let kept = files_with_prefix(d.path(), "damaged-").unwrap();
        assert_eq!(std::fs::read(&kept[0]).unwrap(), junk);
    }

    #[test]
    fn newer_store_is_left_untouched() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open(d.path()).unwrap();
            s.conn.pragma_update(None, "user_version", 99).unwrap();
        }
        assert_eq!(Store::open(d.path()).err().unwrap().code, ErrorCode::Conflict);
        let c = Connection::open(d.path().join(FILE)).unwrap();
        assert_eq!(version(&c).unwrap(), 99);
    }

    #[test]
    fn interrupted_jobs_become_failed() {
        let d = tempfile::tempdir().unwrap();
        {
            let s = Store::open(d.path()).unwrap();
            s.conn
                .execute("INSERT INTO jobs(id,kind,status,created_at,updated_at) VALUES('j','k','running','t','t')", [])
                .unwrap();
        }
        let s = Store::open(d.path()).unwrap();
        let st: String = s.conn.query_row("SELECT status FROM jobs", [], |r| r.get(0)).unwrap();
        assert_eq!(st, "failed");
    }

    #[test]
    fn ledger_is_bounded_and_clearable() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        s.conn
            .execute(
                "INSERT INTO run_ledger(id,at,request_id,command,source,outcome,duration_ms)
                 VALUES(1,'t','r','old','local-ui','ok',0),(5001,'t','r','c','local-ui','ok',0)",
                [],
            )
            .unwrap();
        s.record(&entry()).unwrap();
        let rows = s.ledger(10).unwrap();
        assert!(rows.iter().all(|r| r.command != "old"));
        assert_eq!(s.clear_ledger().unwrap(), 2);
        assert!(s.ledger(10).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn songs_are_bounded_go_along_and_can_be_forgotten() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let add = |title: &str| {
            let one = Song { title: title.into(), player: "spotify".into(), key: "k".into(), ..Song::default() };
            s.add_song(&one).unwrap();
        };
        s.conn
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < ?1)
                 INSERT INTO songs(at,player,title,artist,album,key) SELECT '2026-01-01T00:00:00Z','spotify','전','','','' FROM n",
                [SONGS_LIMIT],
            )
            .unwrap();
        ["하나", "둘", "셋"].iter().for_each(|t| add(t));
        let all = s.songs(99_999, None).unwrap();
        assert_eq!((all.len() as i64, all[0].title.as_str()), (SONGS_LIMIT, "셋"));
        assert_eq!(s.songs(1, Some(all[5].id)).unwrap(), all[5..6]);
        let out = tempfile::tempdir().unwrap();
        let copy = out.path().join("copy.db");
        s.copy_to(&copy).unwrap();
        let taken: i64 = connect(&copy).unwrap().query_row("SELECT count(*) FROM songs", [], |r| r.get(0)).unwrap();
        assert_eq!(taken, SONGS_LIMIT);
        assert_eq!(s.forget_songs().unwrap() as i64, SONGS_LIMIT);
        assert!(s.songs(10, None).unwrap().is_empty() && s.songs(1, Some(all[0].id)).unwrap().is_empty());
    }

    #[test]
    fn a_day_of_music_goes_by_the_clock_on_the_wall() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        for (at, title, what) in [
            ("2026-12-25T14:30:00.5Z", "밤", "heard"),
            ("2026-12-25T15:10:00Z", "자정 뒤", "heard"),
            ("2026-12-26T01:00:00Z", "아침", "heard"),
            ("2026-12-26T01:01:00Z", "아침", "liked"),
            ("2026-12-26T01:02:00Z", "아침", "unliked"),
        ] {
            let sql = "INSERT INTO songs(at,player,title,artist,album,key,what) VALUES(?1,'spotify',?2,'','','',?3)";
            s.conn.execute(sql, [at, title, what]).unwrap();
        }
        let days: Vec<_> = s.song_days(540).unwrap().into_iter().map(|d| (d.day, d.heard, d.liked)).collect();
        assert_eq!(days, [("2026-12-26".into(), 2, 1), ("2026-12-25".into(), 1, 0)]);
        let of = s.songs_of("2026-12-26", 540).unwrap();
        assert_eq!(
            of.iter().map(|x| x.what).collect::<Vec<_>>(),
            [SongEvent::Heard, SongEvent::Heard, SongEvent::Liked, SongEvent::Unliked]
        );
        // The list of what was heard has nothing else in it.
        assert_eq!(s.songs(9, None).unwrap().len(), 3);
        assert!(s.favourites().unwrap().is_empty());
        let mut favourite = of[2].clone();
        s.add_song(&favourite).unwrap();
        assert_eq!(s.favourites().unwrap().len(), 1);
        favourite.what = SongEvent::Unliked;
        s.add_song(&favourite).unwrap();
        assert!(s.favourites().unwrap().is_empty());
        assert!(s.songs_of("x' OR 1", 540).unwrap().is_empty());
        for (day, event, liked) in [("01", "liked", true), ("02", "heard", true), ("03", "unliked", false)] {
            s.conn.execute(
                "INSERT INTO songs(at,player,title,artist,album,key,what) VALUES(?1,'apple_music','곡','','','',?2)",
                [format!("2026-12-{day}T00:00:00Z"), event.into()],
            ).unwrap();
            assert_eq!(s.last_favourite("apple_music", "곡", "", "").unwrap(), Some(liked));
            assert_eq!(s.favourites().unwrap().len(), usize::from(liked));
        }
    }

    #[cfg(unix)]
    #[test]
    fn data_folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("data");
        Store::open(&dir).unwrap();
        assert_eq!(std::fs::metadata(dir).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn exported_copy_is_independent_and_cannot_be_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let copy = d.path().join("사본.db");
        s.set_setting("theme", "dark").unwrap();
        s.copy_to(&copy).unwrap();
        s.set_setting("theme", "light").unwrap();
        let before = std::fs::read(&copy).unwrap();
        assert!(s.copy_to(&copy).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), before);
        let b = Connection::open(copy).unwrap();
        assert_eq!(version(&b).unwrap(), MIGRATIONS.len());
        assert_eq!(
            b.query_row("SELECT value FROM settings WHERE key='theme'", [], |r| r.get::<_, String>(0)).unwrap(),
            "dark"
        );
    }

    #[test]
    fn rotation_only_removes_store_backups() {
        let d = tempfile::tempdir().unwrap();
        Store::open_with(d.path(), &MIGRATIONS[..1]).unwrap();
        let note = d.path().join("backup-v-notes.txt");
        std::fs::write(&note, b"mine").unwrap();
        for i in 0..KEPT_BACKUPS {
            std::fs::write(d.path().join(format!("backup-v001-{i}.db")), b"backup").unwrap();
        }
        Store::open(d.path()).unwrap();
        assert_eq!(std::fs::read(note).unwrap(), b"mine");
    }
}
