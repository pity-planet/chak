//! Rows of the memory and their full-text index. Both change together or not at all.

use crate::{db, Store};
use ol_core::{AppError, AppResult, ErrorCode};
use ol_recall::{expression, grams, initials};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

pub struct Memory<'a> {
    pub kind: &'a str,
    pub body: &'a str,
    /// Path or address it leads back to.
    pub target: Option<&'a str>,
    /// Identifier of the app it came from.
    pub source: Option<&'a str>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub id: i64,
    pub score: f64,
    pub project: Option<String>,
    pub reason: Option<String>,
    pub kind: String,
    pub body: String,
    pub target: Option<String>,
    pub source: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Search<'a> {
    pub project: Option<&'a str>,
    pub query: &'a str,
    pub kind: Option<&'a str>,
    pub since: i64,
    pub limit: u32,
}

fn row(r: &Row) -> rusqlite::Result<Found> {
    Ok(Found {
        id: r.get(0)?,
        kind: r.get(1)?,
        body: r.get(2)?,
        target: r.get(3)?,
        source: r.get(4)?,
        at: r.get(5)?,
        score: r.get(6)?,
        project: r.get(7)?,
        reason: r.get(8)?,
    })
}

const LOCATION: &str = "recall_database";
fn open_copy(path: &std::path::Path) -> AppResult<rusqlite::Connection> {
    use rusqlite::OpenFlags;
    let conn = rusqlite::Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(db)?;
    conn.pragma_update(None, "trusted_schema", false).map_err(db)?;
    conn.pragma_update(None, "secure_delete", true).map_err(db)?;
    Ok(conn)
}
impl Store {
    pub(crate) fn open_memory(&mut self) -> AppResult<()> {
        if let Some(path) = self.setting(LOCATION)? {
            self.memory_db = Some(
                open_copy(std::path::Path::new(&path))
                    .and_then(|conn| {
                        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(db)?;
                        if check != "ok" {
                            return Err(AppError::internal("복사 기록이 손상되었습니다."));
                        }
                        conn.prepare("SELECT project,reason FROM memory").map_err(db)?;
                        Ok(conn)
                    })
                    .map_err(|_| ()),
            );
        }
        Ok(())
    }
    fn memory_conn(&self) -> AppResult<&rusqlite::Connection> {
        match &self.memory_db {
            None => Ok(&self.conn),
            Some(Ok(c)) => Ok(c),
            Some(Err(())) => Err(AppError::invalid(
                "복사 기록을 저장한 폴더를 열 수 없습니다. 드라이브를 연결한 뒤 앱을 다시 여세요.",
            )),
        }
    }
    pub fn migrate_memory(&mut self, path: &std::path::Path, expected: (i64, i64)) -> AppResult<()> {
        let absolute = path
            .parent()
            .ok_or_else(|| AppError::invalid("저장할 폴더를 선택하세요."))?
            .canonicalize()
            .map_err(crate::io)?
            .join(path.file_name().ok_or_else(|| AppError::invalid("파일 이름이 필요합니다."))?);
        let path = absolute.as_path();
        let location = path
            .to_str()
            .filter(|_| path.is_absolute())
            .ok_or_else(|| AppError::invalid("새 폴더의 위치를 확인하세요."))?;
        if self.memory_size()? != expected {
            return Err(AppError::invalid("그사이 복사 기록이 바뀌었습니다. 다시 시도하세요."));
        }
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let _new = options
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|_| AppError::invalid("이 폴더에 저장할 수 없습니다. 다른 폴더를 선택하세요."))?;
        let mut conn = open_copy(path)?;
        let tx = conn.transaction().map_err(db)?;
        tx.execute_batch(crate::migrations::MIGRATIONS[4]).map_err(db)?;
        tx.execute_batch("ALTER TABLE memory ADD COLUMN project TEXT; ALTER TABLE memory ADD COLUMN reason TEXT;")
            .map_err(db)?;
        {
            let mut all = self
                .memory_conn()?
                .prepare("SELECT id,kind,body,target,source,at,bytes,project,reason FROM memory ORDER BY id")
                .map_err(db)?;
            let mut rows = all.query([]).map_err(db)?;
            let mut put = tx
                .prepare(
                    "INSERT INTO memory(id,kind,body,target,source,at,bytes,project,reason)
 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                )
                .map_err(db)?;
            let mut index =
                tx.prepare("INSERT INTO memory_index(rowid,grams,initials) VALUES(?1,?2,?3)").map_err(db)?;
            while let Some(row) = rows.next().map_err(db)? {
                let id: i64 = row.get(0).map_err(db)?;
                let body: String = row.get(2).map_err(db)?;
                let target: Option<String> = row.get(3).map_err(db)?;
                let text = format!("{} {}", body, target.unwrap_or_default());
                let values = (0..9)
                    .map(|i| row.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(db)?;
                put.execute(rusqlite::params_from_iter(values)).map_err(db)?;
                index.execute(params![id, grams(&text), initials(&text)]).map_err(db)?;
            }
        }
        let actual: (i64, i64) = tx
            .query_row("SELECT COUNT(*),COALESCE(SUM(bytes),0) FROM memory", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db)?;
        tx.execute("INSERT INTO memory_index(memory_index) VALUES('integrity-check')", []).map_err(db)?;
        if actual != expected {
            return Err(AppError::internal("복사 기록을 제대로 옮기지 못했습니다. 기존 위치를 계속 사용합니다."));
        }
        tx.commit().map_err(db)?;
        self.set_setting(LOCATION, location)?;
        self.memory_db = Some(Ok(conn));
        Ok(())
    }

    /// The same thing again only moves to the top. Returns its number.
    pub fn remember(&mut self, m: &Memory) -> AppResult<i64> {
        let tx = self.memory_conn()?.unchecked_transaction().map_err(db)?;
        // The size narrows the search for an equal text down to a handful of rows.
        let bytes = i64::try_from(m.body.len()).unwrap_or(i64::MAX);
        let known: Option<i64> = tx
            .query_row(
                "SELECT id FROM memory WHERE bytes=?4 AND kind=?1 AND body=?2 AND target IS ?3",
                params![m.kind, m.body, m.target, bytes],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let id = if let Some(id) = known {
            tx.execute("UPDATE memory SET at=?2, source=?3 WHERE id=?1", params![id, m.at, m.source]).map_err(db)?;
            id
        } else {
            tx.execute(
                "INSERT INTO memory(kind,body,target,source,at,bytes) VALUES(?1,?2,?3,?4,?5,?6)",
                params![m.kind, m.body, m.target, m.source, m.at, bytes],
            )
            .map_err(db)?;
            let id = tx.last_insert_rowid();
            let text = format!("{} {}", m.body, m.target.unwrap_or_default());
            tx.execute(
                "INSERT INTO memory_index(rowid,grams,initials) VALUES(?1,?2,?3)",
                params![id, grams(&text), initials(&text)],
            )
            .map_err(db)?;
            id
        };
        tx.commit().map_err(db)?;
        Ok(id)
    }

    pub fn memory_project(&self, id: i64, project: Option<&str>) -> AppResult<()> {
        self.memory_conn()?
            .execute("UPDATE memory SET project=?2 WHERE id=?1", params![id, project])
            .map(drop)
            .map_err(db)
    }
    pub fn memory_reason(&self, id: i64, reason: Option<&str>) -> AppResult<()> {
        self.memory_conn()?
            .execute("UPDATE memory SET reason=?2 WHERE id=?1", params![id, reason])
            .map(drop)
            .map_err(db)
    }
    pub fn trim_count(&self, before: i64, largest: i64) -> AppResult<i64> {
        self.memory_conn()?.query_row("SELECT COUNT(*) FROM (SELECT at,SUM(bytes) OVER (ORDER BY at DESC,id DESC) AS kept FROM memory) WHERE at<?1 OR kept>?2",params![before,largest],|r|r.get(0)).map_err(db)
    }
    pub fn vector_search(&self, s: &Search) -> AppResult<Vec<Found>> {
        use ol_recall::WordVector;
        if s.query.trim().is_empty() {
            return self.recall(s);
        }
        let query = WordVector::new(s.query);
        let mut q=self.memory_conn()?.prepare("SELECT id,kind,body,target,source,at,0.0,project,reason FROM memory WHERE (?1 IS NULL OR kind=?1) AND at>=?2 AND (?3 IS NULL OR project=?3) ORDER BY at DESC,id DESC LIMIT 1000").map_err(db)?;
        let rows = q.query_map(params![s.kind, s.since, s.project], row).map_err(db)?;
        let mut hits = Vec::new();
        for row in rows {
            let mut f = row.map_err(db)?;
            let text =
                format!("{} {}", f.body.chars().take(512).collect::<String>(), f.target.as_deref().unwrap_or_default());
            f.score = query.cosine(&WordVector::new(&text));
            if f.score > 0. {
                hits.push(f)
            }
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(s.limit.clamp(1, 200) as usize);
        Ok(hits)
    }
    pub fn recall(&self, s: &Search) -> AppResult<Vec<Found>> {
        let limit = s.limit.clamp(1, 200);
        let rows = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> AppResult<Vec<Found>> {
            let mut q = self.memory_conn()?.prepare_cached(sql).map_err(db)?;
            let found = q.query_map(p, row).map_err(db)?;
            found.collect::<Result<_, _>>().map_err(db)
        };
        match expression(s.query) {
            Some(e) => rows(
                "SELECT m.id,m.kind,m.body,m.target,m.source,m.at,-bm25(memory_index),m.project,m.reason FROM memory_index i JOIN memory m ON m.id=i.rowid
                 WHERE memory_index MATCH ?1 AND (?2 IS NULL OR m.kind=?2) AND m.at>=?3 AND (?5 IS NULL OR m.project=?5) ORDER BY 7 DESC,m.at DESC, m.id DESC LIMIT ?4",
                &[&e, &s.kind, &s.since, &limit,&s.project],
            ),
            None if s.query.trim().is_empty() => rows(
                "SELECT id,kind,body,target,source,at,0.0,project,reason FROM memory WHERE (?1 IS NULL OR kind=?1) AND at>=?2 AND (?4 IS NULL OR project=?4) ORDER BY at DESC, id DESC LIMIT ?3",
                &[&s.kind, &s.since, &limit,&s.project],
            ),
            None => Ok(Vec::new()),
        }
    }
    pub fn memory(&self, id: i64) -> AppResult<Found> {
        self.memory_conn()?
            .query_row("SELECT id,kind,body,target,source,at,0.0,project,reason FROM memory WHERE id=?1", [id], row)
            .optional()
            .map_err(db)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "이미 삭제된 기록입니다."))
    }

    fn drop_where(&mut self, condition: &str, p: &[&dyn rusqlite::ToSql]) -> AppResult<usize> {
        let tx = self.memory_conn()?.unchecked_transaction().map_err(db)?;
        tx.execute(&format!("DELETE FROM memory_index WHERE rowid IN (SELECT id FROM memory WHERE {condition})"), p)
            .map_err(db)?;
        let n = tx.execute(&format!("DELETE FROM memory WHERE {condition}"), p).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(n)
    }
    pub fn forget(&mut self, id: i64) -> AppResult<()> {
        self.drop_where("id=?1", &[&id]).map(drop)
    }
    /// Everything, index and free pages included, so that nothing can be read back from the file.
    pub fn forget_all(&mut self) -> AppResult<usize> {
        let n = self.drop_where("1", &[])?;
        self.memory_conn()?.execute("INSERT INTO memory_index(memory_index) VALUES('delete-all')", []).map_err(db)?;
        self.memory_conn()?
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(db)?;
        Ok(n)
    }
    /// Old rows go first by age, then by size until the rest fits.
    pub fn trim_memory(&mut self, before: i64, largest: i64) -> AppResult<usize> {
        let mut n = self.drop_where("at < ?1", &[&before])?;
        let total: i64 =
            self.memory_conn()?.query_row("SELECT COALESCE(SUM(bytes),0) FROM memory", [], |r| r.get(0)).map_err(db)?;
        if total > largest {
            n += self.drop_where(
                "id IN (SELECT id FROM (SELECT id, SUM(bytes) OVER (ORDER BY at DESC, id DESC) AS kept FROM memory) WHERE kept > ?1)",
                &[&largest],
            )?;
        }
        Ok(n)
    }
    pub fn memory_older_than(&self, before: i64) -> AppResult<i64> {
        self.memory_conn()?.query_row("SELECT COUNT(*) FROM memory WHERE at < ?1", [before], |r| r.get(0)).map_err(db)
    }
    /// Oldest first, one at a time.
    pub fn every_memory(&self, mut f: impl FnMut(Found)) -> AppResult<()> {
        let mut q = self
            .memory_conn()?
            .prepare("SELECT id,kind,body,target,source,at,0.0,project,reason FROM memory ORDER BY at, id")
            .map_err(db)?;
        for r in q.query_map([], row).map_err(db)? {
            f(r.map_err(db)?);
        }
        Ok(())
    }
    /// How many and how many bytes of text.
    pub fn memory_size(&self) -> AppResult<(i64, i64)> {
        self.memory_conn()?
            .query_row("SELECT COUNT(*), COALESCE(SUM(bytes),0) FROM memory", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db)
    }
    /// Builds the index anew from the rows, for when a search misses what is plainly there.
    pub fn rebuild_memory(&mut self) -> AppResult<usize> {
        let tx = self.memory_conn()?.unchecked_transaction().map_err(db)?;
        tx.execute("INSERT INTO memory_index(memory_index) VALUES('delete-all')", []).map_err(db)?;
        let mut n = 0;
        {
            let mut all = tx.prepare("SELECT id, body, COALESCE(target,'') FROM memory").map_err(db)?;
            let mut put = tx.prepare("INSERT INTO memory_index(rowid,grams,initials) VALUES(?1,?2,?3)").map_err(db)?;
            let mut rows = all.query([]).map_err(db)?;
            while let Some(r) = rows.next().map_err(db)? {
                let (id, body, target): (i64, String, String) =
                    (r.get(0).map_err(db)?, r.get(1).map_err(db)?, r.get(2).map_err(db)?);
                let text = format!("{body} {target}");
                put.execute(params![id, grams(&text), initials(&text)]).map_err(db)?;
                n += 1;
            }
        }
        tx.commit().map_err(db)?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        (d, s)
    }
    fn text(body: &str, at: i64) -> Memory<'_> {
        Memory { kind: "text", body, target: None, source: Some("app"), at }
    }
    fn hits(s: &Store, q: &str) -> Vec<String> {
        s.recall(&Search { query: q, limit: 50, ..Search::default() }).unwrap().into_iter().map(|f| f.body).collect()
    }

    #[test]
    fn move_reopen() {
        let (d, mut s) = store();
        let path = d.path().join("recall.sqlite");
        let id = s.remember(&text("한글", 1)).unwrap();
        s.memory_project(id, Some("test")).unwrap();
        let plan = s.memory_size().unwrap();
        assert!(s.migrate_memory(&path, (0, 0)).is_err());
        s.migrate_memory(&path, plan).unwrap();
        assert!(s.migrate_memory(&path, plan).is_err());
        s.remember(&text("another", 2)).unwrap();
        drop(s);
        let s = Store::open(d.path()).unwrap();
        assert_eq!(hits(&s, "한글"), ["한글"]);
        assert_eq!(s.memory(id).unwrap().project.as_deref(), Some("test"));
        assert_eq!(hits(&s, "").len(), 2);
        drop(s);
        std::fs::rename(&path, d.path().join("away")).unwrap();
        let s = Store::open(d.path()).unwrap();
        assert!(s.memory_size().is_err());
    }
    #[test]
    fn ranked_project() {
        let (_d, mut s) = store();
        let id = s.remember(&text("alpha", 1)).unwrap();
        s.remember(&text("alpha many more words", 2)).unwrap();
        assert_eq!(hits(&s, "alpha")[0], "alpha");
        assert_eq!(s.vector_search(&Search { query: "alpha beta", limit: 1, ..Search::default() }).unwrap()[0].id, id);
        s.memory_project(id, Some("a")).unwrap();
        s.memory_reason(id, Some("제외")).unwrap();
        for query in ["", "alpha"] {
            let v = s.recall(&Search { project: Some("a"), query, limit: 10, ..Search::default() }).unwrap();
            assert_eq!(v.len(), 1);
            assert_eq!(v[0].reason.as_deref(), Some("제외"));
            assert_eq!(v[0].score > 0., !query.is_empty());
        }
    }
    #[test]
    fn korean_is_found_by_part_and_by_initials() {
        let (_d, mut s) = store();
        for (i, b) in
            ["분기보고서 초안을 검토", "Quarterly Report v2", "회의실 예약", "보고 싶은 영화"].iter().enumerate()
        {
            s.remember(&text(b, i as i64)).unwrap();
        }
        assert_eq!(hits(&s, "보고서"), ["분기보고서 초안을 검토"]);
        assert_eq!(hits(&s, "보고"), ["보고 싶은 영화", "분기보고서 초안을 검토"]);
        assert_eq!(hits(&s, "ㅂㄱㅂㄱㅅ"), ["분기보고서 초안을 검토"]);
        assert_eq!(hits(&s, "report quart"), ["Quarterly Report v2"]);
        assert_eq!(hits(&s, "검토 초안"), ["분기보고서 초안을 검토"]);
        assert_eq!(hits(&s, "").len(), 4);
        assert!(hits(&s, "보서").is_empty() && hits(&s, "\"").is_empty());
    }

    #[test]
    fn the_same_thing_moves_up_instead_of_doubling() {
        let (_d, mut s) = store();
        let a = s.remember(&text("하나", 1)).unwrap();
        s.remember(&text("둘", 2)).unwrap();
        assert_eq!(s.remember(&text("하나", 3)).unwrap(), a);
        assert_eq!(hits(&s, ""), ["하나", "둘"]);
    }

    #[test]
    fn forgetting_reaches_the_index_and_the_file() {
        let (d, mut s) = store();
        for i in 0..200 {
            s.remember(&text(&format!("잊어야할문장{i} zebraword{i}"), i)).unwrap();
        }
        let id = s.recall(&Search { query: "zebraword7", limit: 1, ..Search::default() }).unwrap()[0].id;
        s.forget(id).unwrap();
        assert!(s.memory(id).is_err());
        assert_eq!(s.forget_all().unwrap(), 199);
        assert!(hits(&s, "zebraword").is_empty() && hits(&s, "").is_empty());
        for f in std::fs::read_dir(d.path()).unwrap() {
            let bytes = std::fs::read(f.unwrap().path()).unwrap();
            assert!(!bytes.windows(9).any(|w| w == b"zebraword"), "still in the file");
        }
    }

    #[test]
    fn age_and_size_limits() {
        let (_d, mut s) = store();
        for i in 0..10 {
            s.remember(&text(&format!("{i}{}", "x".repeat(99)), i)).unwrap();
        }
        assert_eq!(s.trim_count(3, 350).unwrap(), 7);
        assert_eq!(s.trim_memory(3, 1_000_000).unwrap(), 3);
        assert_eq!(s.trim_memory(0, 350).unwrap(), 4);
        assert_eq!(s.memory_size().unwrap(), (3, 300));
        assert!(hits(&s, "")[0].starts_with('9'));
    }

    #[test]
    fn rebuilding_gives_the_same_answers() {
        let (_d, mut s) = store();
        s.remember(&Memory {
            kind: "file", body: "계약서.pdf", target: Some("/자료/계약서.pdf"), source: None, at: 1
        })
        .unwrap();
        assert_eq!(s.rebuild_memory().unwrap(), 1);
        assert_eq!(hits(&s, "계약"), ["계약서.pdf"]);
        assert_eq!(hits(&s, "ㄱㅇㅅ").len(), 1);
    }

    /// `cargo test --release -p ol-storage -- --ignored fifty` prints the numbers for the report.
    #[test]
    #[ignore = "takes a while"]
    fn fifty_thousand_rows() {
        let (d, mut s) = store();
        let words = [
            "보고서",
            "회의록",
            "계약",
            "일정",
            "사진",
            "영수증",
            "design",
            "budget",
            "초안",
            "검토",
            "프로젝트",
            "invoice",
        ];
        let t = std::time::Instant::now();
        for i in 0..50_000usize {
            let b: Vec<&str> = (0..12).map(|k| words[(i * 7 + k * 5 + i / 11) % words.len()]).collect();
            s.remember(&text(&format!("{} 번호{i}", b.join(" ")), i as i64)).unwrap();
        }
        let fill = t.elapsed();
        let mut times: Vec<f64> = Vec::new();
        for i in 0..100usize {
            let q = format!("{} 번호{}", words[i % words.len()], i * 499);
            let t = std::time::Instant::now();
            let _ = hits(&s, if i % 3 == 0 { words[i % words.len()] } else { &q });
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let size: u64 = std::fs::read_dir(d.path()).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
        println!("fill {fill:?}, query p50 {:.1} ms p95 {:.1} ms, {} MB", times[50], times[95], size / 1_000_000);
    }
}
