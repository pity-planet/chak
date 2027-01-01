//! The names of files in one small list: who lies in which folder, and what it is called. A folder tells by its date
//! whether anything in it has come, gone or been renamed, so bringing the list up to date only reads the folders where
//! something happened. No watching, nothing in memory between searches.

use crate::{hangul, rules::Rules};
use ol_core::{AppError, AppResult};
use std::cmp::Ordering as Cmp;
use std::collections::{BinaryHeap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"CHKFIND1";
const NOBODY: u32 = u32::MAX;
const FOLDER: u8 = 1;
const KOREAN: u8 = 2;
const PIECES: u8 = 4;
/// Beyond this a list would no longer be small.
const MOST: usize = 6_000_000;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Folder {
    entry: u32,
    first: u32,
    count: u32,
    /// When something in it last came or went, in nanoseconds. 0: look again next time.
    changed: i64,
}
#[derive(Debug, Default)]
pub struct Index {
    key: u64,
    parent: Vec<u32>,
    /// Where each name ends in `names`; it begins where the one before ends.
    end: Vec<u32>,
    flags: Vec<u8>,
    names: String,
    folders: Vec<Folder>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub folder: bool,
}

enum Seen {
    /// As it was: the children of this folder of the old list.
    Same(usize),
    New(Vec<(String, bool, Option<usize>)>, bool),
}

fn stamp(path: &Path) -> i64 {
    let Ok(m) = path.symlink_metadata().and_then(|m| m.modified()) else { return 0 };
    // Some disks only count whole seconds, so what happened just now could still be followed by more.
    if SystemTime::now().duration_since(m).map_or(true, |d| d < Duration::from_secs(2)) {
        return 0;
    }
    m.duration_since(UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_nanos()).ok()).unwrap_or(0)
}

impl Index {
    pub fn len(&self) -> usize {
        self.parent.len()
    }
    pub fn is_empty(&self) -> bool {
        self.folders.iter().all(|f| f.count == 0)
    }
    fn name(&self, i: usize) -> &str {
        let from = if i == 0 { 0 } else { self.end[i - 1] as usize };
        self.names.get(from..self.end[i] as usize).unwrap_or("")
    }
    fn push(&mut self, parent: u32, name: &str, folder: bool) {
        let mut flags = u8::from(folder) * FOLDER;
        if !name.is_ascii() {
            flags |= (u8::from(hangul::has(name)) * KOREAN) | (u8::from(hangul::in_pieces(name)) * PIECES);
        }
        self.parent.push(parent);
        self.names.push_str(name);
        self.end.push(self.names.len() as u32);
        self.flags.push(flags);
    }
    fn folder_of(&self, entry: u32) -> Option<usize> {
        self.folders.binary_search_by_key(&entry, |f| f.entry).ok()
    }
    fn path(&self, mut i: u32) -> PathBuf {
        let mut parts = Vec::new();
        while i != NOBODY {
            parts.push(self.name(i as usize));
            i = self.parent[i as usize];
        }
        parts.iter().rev().collect()
    }

    /// Reads the names, taking over from `old` what has not changed. The second answer tells whether anything has.
    pub fn read(rules: &Rules, old: Option<&Index>, stop: &AtomicBool) -> AppResult<(Index, bool)> {
        let key = key(rules);
        let old = old.filter(|o| o.key == key);
        let mut new = Index { key, ..Index::default() };
        let mut level: Vec<(u32, PathBuf, Option<usize>)> = Vec::new();
        for (i, r) in rules.roots.iter().enumerate() {
            let Some(text) = r.to_str() else { continue };
            level.push((new.len() as u32, r.clone(), old.and_then(|o| o.folder_of(i as u32))));
            new.push(NOBODY, text, true);
        }
        let mut different = old.is_none();
        while !level.is_empty() {
            let seen = crate::each(level.len(), |i| {
                let (_, path, before) = &level[i];
                if stop.load(Ordering::Relaxed) {
                    return (0, Seen::New(Vec::new(), false));
                }
                let changed = stamp(path);
                let known = old.zip(*before);
                if let Some((o, b)) = known.filter(|(o, b)| changed != 0 && o.folders[*b].changed == changed) {
                    debug_assert!(b < o.folders.len());
                    return (changed, Seen::Same(b));
                }
                look(path, rules, known, changed)
            });
            if stop.load(Ordering::Relaxed) {
                return Err(AppError::new(ol_core::ErrorCode::Cancelled, "멈췄습니다."));
            }
            let mut next = Vec::new();
            for ((entry, path, _), (changed, seen)) in level.into_iter().zip(seen) {
                let first = new.len() as u32;
                let mut add = |new: &mut Index, name: &str, open: bool, before: Option<usize>| {
                    let id = new.len() as u32;
                    new.push(entry, name, open);
                    if open {
                        next.push((id, path.join(name), before));
                    }
                };
                match seen {
                    Seen::Same(b) => {
                        if let Some(o) = old {
                            let f = o.folders[b];
                            for c in f.first..f.first + f.count {
                                let open = o.flags[c as usize] & FOLDER != 0;
                                add(&mut new, o.name(c as usize), open, if open { o.folder_of(c) } else { None });
                            }
                        }
                    }
                    Seen::New(children, moved) => {
                        different |= moved;
                        for (name, open, before) in children {
                            add(&mut new, &name, open, before);
                        }
                    }
                }
                let count = new.len() as u32 - first;
                new.folders.push(Folder { entry, first, count, changed });
                if new.len() > MOST || new.names.len() > (u32::MAX / 2) as usize {
                    return Err(AppError::new(
                        ol_core::ErrorCode::Unsupported,
                        "파일이 너무 많아 이름을 모두 담을 수 없습니다.",
                    ));
                }
            }
            level = next;
        }
        Ok((new, different))
    }

    /// The best answers first, and how many there are in all.
    pub fn search(&self, query: &str, most: usize) -> (Vec<Hit>, usize) {
        let terms: Vec<Term> = hangul::whole(query)
            .to_lowercase()
            .split(|c: char| c.is_whitespace() || c == '/' || c == '\\')
            .filter(|t| !t.is_empty())
            .take(8)
            .map(Term::new)
            .collect();
        if terms.is_empty() || most == 0 {
            return (Vec::new(), 0);
        }
        let all = ((1u16 << terms.len()) - 1) as u8;
        // Which words the folders above already have.
        let mut above = vec![0u8; self.len()];
        let mut best: BinaryHeap<Found> = BinaryHeap::with_capacity(most + 1);
        let mut total = 0;
        let mut letters = Letters::default();
        for i in 0..self.len() {
            let parent = self.parent[i];
            if parent == NOBODY {
                continue;
            }
            let (name, flags) = (self.name(i), self.flags[i]);
            let from = above[parent as usize];
            let (mut own, mut rank) = (0u8, 0u32);
            letters.0.clear();
            for (n, t) in terms.iter().enumerate() {
                if let Some(r) = t.find(name, flags, &mut letters) {
                    own |= 1 << n;
                    rank += r;
                }
            }
            if flags & FOLDER != 0 {
                above[i] = own | from;
            }
            if own == 0 || own | from != all {
                continue;
            }
            total += 1;
            rank += 40 * (all & !own).count_ones();
            let found = Found { rank, length: name.len() as u32, entry: i as u32 };
            if best.len() < most {
                best.push(found);
            } else if best.peek().is_some_and(|w| found < *w) {
                best.pop();
                best.push(found);
            }
        }
        let hits = best.into_sorted_vec();
        (
            hits.iter()
                .map(|f| Hit { path: self.path(f.entry), folder: self.flags[f.entry as usize] & FOLDER != 0 })
                .collect(),
            total,
        )
    }

    /// Readable by the user alone, and either whole or not there.
    pub fn save(&self, to: &Path) -> AppResult<()> {
        let fail = |_| AppError::internal("파일 이름 목록을 저장하지 못했습니다.");
        let mut b = Vec::with_capacity(48 + self.len() * 9 + self.names.len() + self.folders.len() * 20);
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&self.key.to_le_bytes());
        for n in [self.len(), self.names.len(), self.folders.len()] {
            b.extend_from_slice(&(n as u32).to_le_bytes());
        }
        self.parent.iter().chain(&self.end).for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&self.flags);
        b.extend_from_slice(self.names.as_bytes());
        for f in &self.folders {
            [f.entry, f.first, f.count].iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
            b.extend_from_slice(&f.changed.to_le_bytes());
        }
        let part = to.with_extension("part");
        let _ = std::fs::remove_file(&part);
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&part).and_then(|mut f| f.write_all(&b)).map_err(fail)?;
        std::fs::rename(&part, to).map_err(fail)
    }
    /// Nothing when it is not there, is damaged, or was made for other folders.
    pub fn load(from: &Path, rules: &Rules) -> Option<Index> {
        let b = std::fs::read(from).ok()?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = b.get(at..at.checked_add(n)?)?;
            at += n;
            Some(s)
        };
        let u32s = |s: &[u8]| -> Vec<u32> { s.as_chunks().0.iter().map(|c| u32::from_le_bytes(*c)).collect() };
        if take(8)? != MAGIC {
            return None;
        }
        let key = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let sizes = u32s(take(12)?);
        let (n, letters, f) = (sizes[0] as usize, sizes[1] as usize, sizes[2] as usize);
        if key != self::key(rules) || n > MOST || f > n {
            return None;
        }
        let parent = u32s(take(n * 4)?);
        let end = u32s(take(n * 4)?);
        let flags = take(n)?.to_vec();
        let names = String::from_utf8(take(letters)?.to_vec()).ok()?;
        let folders: Vec<Folder> = take(f * 20)?
            .as_chunks::<20>()
            .0
            .iter()
            .map(|c| {
                let v = u32s(&c[..12]);
                let mut t = [0; 8];
                t.copy_from_slice(&c[12..]);
                Folder { entry: v[0], first: v[1], count: v[2], changed: i64::from_le_bytes(t) }
            })
            .collect();
        let sound = parent.iter().enumerate().all(|(i, p)| *p == NOBODY || (*p as usize) < i)
            && end.is_sorted()
            && end.last().is_none_or(|e| *e as usize == letters)
            && folders.is_sorted_by(|a, b| a.entry < b.entry)
            && folders
                .iter()
                .all(|f| (f.entry as usize) < n && f.first.checked_add(f.count).is_some_and(|l| l as usize <= n));
        sound.then_some(Index { key, parent, end, flags, names, folders })
    }
}

/// Changes with the rules, so that a list made for other folders is not used.
fn key(rules: &Rules) -> u64 {
    // FNV-1a: the same on every computer and in every version.
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut eat = |b: &[u8]| b.iter().chain(&[0]).for_each(|b| h = (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    eat(&[rules.scope as u8]);
    rules.roots.iter().for_each(|r| eat(r.to_string_lossy().as_bytes()));
    h
}

fn look(path: &Path, rules: &Rules, known: Option<(&Index, usize)>, changed: i64) -> (i64, Seen) {
    let mut before: HashMap<&str, (bool, Option<usize>)> = HashMap::new();
    if let Some((o, b)) = known {
        let f = o.folders[b];
        for c in f.first..f.first + f.count {
            let open = o.flags[c as usize] & FOLDER != 0;
            before.insert(o.name(c as usize), (open, if open { o.folder_of(c) } else { None }));
        }
    }
    let mut moved = false;
    let mut now = Vec::new();
    let Ok(list) = std::fs::read_dir(path) else { return (0, Seen::New(now, !before.is_empty())) };
    let count = before.len();
    for e in list.flatten() {
        let name = e.file_name();
        // The system can still open what has no readable name; there is just no way to type it.
        let Some(name) = name.to_str().filter(|n| rules.listed(n)) else { continue };
        let open = e.file_type().is_ok_and(|t| t.is_dir()) && rules.open(path, name);
        let was = before.get(name);
        moved |= was.is_none_or(|(o, _)| *o != open);
        now.push((name.to_owned(), open, was.and_then(|(_, b)| *b)));
    }
    moved |= now.len() != count;
    (changed, Seen::New(now, moved))
}

/// The letters of the name being looked at without its spaces, and whether each begins a word.
#[derive(Default)]
struct Letters(Vec<(char, bool)>);

struct Term {
    text: String,
    letters: Vec<char>,
    ascii: bool,
    korean: bool,
}
impl Term {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            letters: text.chars().collect(),
            ascii: text.is_ascii(),
            korean: hangul::has(text),
        }
    }
    /// How well it fits: 0 the whole name, 1 its beginning, 2 the beginning of a word, 3 somewhere inside.
    fn find(&self, name: &str, flags: u8, Letters(letters): &mut Letters) -> Option<u32> {
        if self.ascii {
            let (n, t) = (name.as_bytes(), self.text.as_bytes());
            let low = t[0];
            let mut best: Option<u32> = None;
            for at in 0..(n.len() + 1).saturating_sub(t.len()) {
                if n[at].to_ascii_lowercase() == low && n[at..at + t.len()].eq_ignore_ascii_case(t) {
                    let after = &n[at + t.len()..];
                    let r = grade(
                        at == 0,
                        after.is_empty() || after[0] == b'.',
                        at > 0 && !n[at - 1].is_ascii_alphanumeric(),
                    );
                    best = Some(best.map_or(r, |b| b.min(r)));
                    if r <= 2 {
                        break;
                    }
                }
            }
            return best;
        }
        if flags & KOREAN == 0 && (self.korean || name.is_ascii()) {
            return None;
        }
        if letters.is_empty() {
            let mut fill = |text: &str| {
                let mut start = true;
                for c in text.chars().flat_map(char::to_lowercase) {
                    // Few people remember where a name had its spaces.
                    if !c.is_whitespace() {
                        letters.push((c, start));
                    }
                    start = !c.is_alphanumeric();
                }
            };
            if flags & PIECES != 0 {
                fill(&hangul::whole(name));
            } else {
                fill(name);
            }
        }
        let t = &self.letters;
        let mut best: Option<u32> = None;
        for at in 0..(letters.len() + 1).saturating_sub(t.len()) {
            let fits = |(k, c): (usize, &char)| {
                hangul::fits(*c, letters[at + k].0, letters.get(at + k + 1).map(|l| l.0), k + 1 == t.len())
            };
            if t.iter().enumerate().all(fits) {
                let exact = letters[at..at + t.len()].iter().map(|l| l.0).eq(t.iter().copied());
                let after = letters.get(at + t.len());
                let r = grade(at == 0, after.is_none_or(|l| l.0 == '.'), letters[at].1);
                let r = if exact { r } else { r + 10 };
                best = Some(best.map_or(r, |b| b.min(r)));
            }
        }
        best
    }
}
fn grade(start: bool, end: bool, word: bool) -> u32 {
    match (start, end, word) {
        (true, true, _) => 0,
        (true, ..) => 1,
        (_, _, true) => 2,
        _ => 3,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Found {
    rank: u32,
    length: u32,
    entry: u32,
}
impl Ord for Found {
    fn cmp(&self, o: &Self) -> Cmp {
        (self.rank, self.length, self.entry).cmp(&(o.rank, o.length, o.entry))
    }
}
impl PartialOrd for Found {
    fn partial_cmp(&self, o: &Self) -> Option<Cmp> {
        Some(self.cmp(o))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::Scope;
    use std::fs;

    fn names(i: &Index, q: &str) -> Vec<String> {
        i.search(q, 50).0.iter().map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }
    fn read(r: &Rules, old: Option<&Index>) -> (Index, bool) {
        Index::read(r, old, &AtomicBool::new(false)).unwrap()
    }
    fn old(path: &Path) {
        let mut o = fs::OpenOptions::new();
        o.read(true);
        // Windows opens a folder only when told so, and changes its date only for who asks to write that.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.access_mode(0x100).custom_flags(0x0200_0000);
        }
        let f = o.open(path).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
    }

    #[test]
    fn finds_by_parts_initials_and_folders() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("2025 계약");
        fs::create_dir_all(sub.join("node_modules/x")).unwrap();
        for f in [
            "임대 계약서.pdf",
            "Report.PDF",
            "\u{1100}\u{1168}\u{110B}\u{1163}\u{11A8} 초안.txt",
            ".숨김",
            "node_modules/x/계약.js",
        ] {
            fs::write(sub.join(f), "").unwrap();
        }
        fs::write(d.path().join("계약.pdf"), "").unwrap();
        let r = Rules::new(Scope::Mine, d.path(), &[]);
        let (i, new) = read(&r, None);
        assert!(new);
        assert_eq!(names(&i, "계약")[0], "계약.pdf");
        assert_eq!(names(&i, "계약").len(), 4);
        assert_eq!(names(&i, "ㅇㄷ"), ["임대 계약서.pdf"]);
        assert_eq!(names(&i, "계야").len(), 4);
        assert_eq!(names(&i, "임대계약"), ["임대 계약서.pdf"]);
        assert_eq!(names(&i, "ㅇㄷㄱㅇ"), ["임대 계약서.pdf"]);
        assert_eq!(names(&i, "report"), ["Report.PDF"]);
        // One word in the name, the other in the folder.
        assert_eq!(names(&i, "2025 report"), ["Report.PDF"]);
        assert_eq!(names(&i, "2025/임대"), ["임대 계약서.pdf"]);
        assert!(names(&i, "숨김").is_empty() && names(&i, "  ").is_empty());
        assert!(i.search("report", 1).0[0].path.is_file());
    }

    #[test]
    fn only_reads_again_where_something_happened() {
        let d = tempfile::tempdir().unwrap();
        for p in ["a", "b/c"] {
            fs::create_dir_all(d.path().join(p)).unwrap();
        }
        fs::write(d.path().join("b/c/deep.txt"), "").unwrap();
        for p in ["a", "b/c", "b", ""] {
            old(&d.path().join(p));
        }
        let r = Rules::new(Scope::Mine, d.path(), &[]);
        let (one, _) = read(&r, None);
        assert!(one.folders.iter().all(|f| f.changed != 0));
        assert!(!read(&r, Some(&one)).1);
        fs::write(d.path().join("a/new.txt"), "").unwrap();
        fs::rename(d.path().join("b/c/deep.txt"), d.path().join("b/c/renamed.txt")).unwrap();
        let (two, different) = read(&r, Some(&one));
        assert!(different);
        assert_eq!((names(&two, "new").len(), names(&two, "deep").len(), names(&two, "renamed").len()), (1, 0, 1));
        fs::remove_dir_all(d.path().join("b")).unwrap();
        let (three, _) = read(&r, Some(&two));
        assert_eq!((names(&three, "renamed").len(), names(&three, "new").len()), (0, 1));
    }

    #[test]
    fn a_damaged_or_foreign_list_is_not_used() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("하나.txt"), "").unwrap();
        let r = Rules::new(Scope::Mine, d.path(), &[]);
        let (i, _) = read(&r, None);
        let kept = tempfile::tempdir().unwrap();
        let file = kept.path().join("files.idx");
        i.save(&file).unwrap();
        assert_eq!(names(&Index::load(&file, &r).unwrap(), "하나"), ["하나.txt"]);
        assert!(Index::load(&file, &Rules::new(Scope::Mine, kept.path(), &[])).is_none());
        let good = fs::read(&file).unwrap();
        for at in 0..good.len() {
            fs::write(&file, &good[..at]).unwrap();
            assert!(Index::load(&file, &r).is_none());
            let mut bad = good.clone();
            bad[at] ^= 0xff;
            fs::write(&file, &bad).unwrap();
            if let Some(i) = Index::load(&file, &r) {
                i.search("하나", 5);
                let _ = Index::read(&r, Some(&i), &AtomicBool::new(false));
            }
        }
    }
}
