//! What takes up the disk: every folder with the sum of what is in it, every large file, and small ones added up.
//! Measured when somebody asks and kept only while they look.

use crate::list::{list, seconds, Entry};
use crate::rules::{package, remade};
use ol_core::{AppError, AppResult, ErrorCode};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

/// Files from here on are shown one by one.
const LARGE: u64 = 1_000_000;
const DAY: u32 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    File,
    /// All the small files of a folder together.
    Small,
    /// One thing to the user, though it is a folder: an app, a photo library.
    Package,
    /// Belongs to another app. Only its size is known, if that.
    Closed,
}

#[derive(Debug)]
struct Node {
    parent: u32,
    name: Box<str>,
    kind: Kind,
    size: u64,
    files: u32,
    /// The last time anything in it changed or arrived, in seconds.
    last: u32,
    /// The system did not let us look.
    denied: bool,
    gone: bool,
}

#[derive(Debug, Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub files: AtomicU64,
    pub stop: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub struct Area {
    pub start: PathBuf,
    /// Of these only the size is taken, and only if `measure`.
    pub closed: HashSet<PathBuf>,
    pub measure: bool,
    /// Not looked at at all: other disks.
    pub skipped: HashSet<PathBuf>,
}
impl Area {
    pub fn new(start: &Path, home: &Path, measure: bool) -> Self {
        let mut closed: HashSet<PathBuf> = crate::rules::others(home).into_iter().collect();
        closed.retain(|c| !start.starts_with(c));
        let skipped =
            ["/System", "/dev", "/Volumes", "/.vol", "/.Spotlight-V100", "/.fseventsd"].iter().map(PathBuf::from);
        Self { start: start.to_owned(), closed, measure, skipped: skipped.filter(|s| !start.starts_with(s)).collect() }
    }
}

pub struct Map {
    start: PathBuf,
    nodes: Vec<Node>,
    /// Where the children of a node begin; they lie next to each other.
    first: Vec<u32>,
    count: Vec<u32>,
}

/// A part of the picture, with what is in it down to some depth.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub files: u32,
    pub kind: Kind,
    pub denied: bool,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Tools and apps make it again when they need it.
    Remade,
    Installer,
    /// In Downloads and untouched for a month.
    Download,
    /// Large, and nothing has happened to it for half a year.
    Large,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spare {
    pub id: u32,
    pub why: Why,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub days: u32,
}

#[derive(Default)]
struct Sum {
    size: u64,
    files: u32,
    last: u32,
    denied: bool,
}
impl Sum {
    fn add(&mut self, size: u64, last: u32) {
        self.size += size;
        self.files += 1;
        self.last = self.last.max(last);
    }
}
#[derive(Default)]
struct Level {
    small: Sum,
    children: Vec<(Box<str>, Kind, Sum)>,
    denied: bool,
}

/// Albums and songs, wherever they are kept. The system asks about these too.
fn library(name: &str) -> bool {
    [".photoslibrary", ".musiclibrary", ".tvlibrary"].iter().any(|e| name.ends_with(e))
}

struct Reader<'a> {
    area: &'a Area,
    progress: &'a Progress,
    /// Files with several names take their place once.
    linked: Mutex<HashSet<u64>>,
}
impl Reader<'_> {
    fn size(&self, e: &Entry) -> u64 {
        let first = |id| self.linked.lock().unwrap_or_else(PoisonError::into_inner).insert(id);
        if e.same.is_none_or(first) {
            e.size
        } else {
            0
        }
    }
    fn stopped(&self) -> bool {
        self.progress.stop.load(Ordering::Relaxed)
    }
    fn tell(&self, s: &Sum) {
        self.progress.bytes.fetch_add(s.size, Ordering::Relaxed);
        self.progress.files.fetch_add(u64::from(s.files), Ordering::Relaxed);
    }
    /// The start of the disk is made of two parts; what the user can change all lies in one of them.
    fn place(&self, p: &Path) -> PathBuf {
        if cfg!(target_os = "macos") && p == Path::new("/") {
            return PathBuf::from("/System/Volumes/Data");
        }
        p.to_owned()
    }
    fn whole(&self, p: &Path) -> Sum {
        let mut all = Sum::default();
        let mut todo = vec![p.to_owned()];
        while let Some(p) = todo.pop() {
            if self.stopped() {
                break;
            }
            let Some(list) = list(&p) else {
                all.denied = true;
                continue;
            };
            let mut here = Sum::default();
            for e in list {
                if e.folder {
                    todo.push(p.join(&e.name));
                } else {
                    here.add(self.size(&e), e.last);
                }
            }
            self.tell(&here);
            all.size += here.size;
            all.files += here.files;
            all.last = all.last.max(here.last);
        }
        all
    }
    fn level(&self, path: &Path) -> Level {
        let mut out = Level::default();
        if self.stopped() {
            return out;
        }
        let Some(list) = list(&self.place(path)) else {
            out.denied = true;
            return out;
        };
        let mut told = Sum::default();
        for e in list {
            let size = self.size(&e);
            let Entry { name, last, .. } = e;
            if e.folder {
                let full = path.join(&name);
                if self.area.skipped.contains(&full) {
                    continue;
                }
                let (kind, sum) = if self.area.closed.contains(&full) || library(&name) {
                    let sum =
                        if self.area.measure { self.whole(&full) } else { Sum { denied: true, ..Sum::default() } };
                    (Kind::Closed, sum)
                } else if package(&name) {
                    (Kind::Package, self.whole(&full))
                } else {
                    (Kind::Folder, Sum::default())
                };
                out.children.push((name.into(), kind, sum));
            } else {
                told.add(size, last);
                if size >= LARGE {
                    out.children.push((name.into(), Kind::File, Sum { size, files: 1, last, denied: false }));
                } else {
                    out.small.add(size, last);
                }
            }
        }
        self.tell(&told);
        out
    }
}

impl Map {
    pub fn read(area: &Area, progress: &Progress) -> AppResult<Map> {
        let reader = Reader { area, progress, linked: Mutex::default() };
        let mut map = Map { start: area.start.clone(), nodes: Vec::new(), first: Vec::new(), count: Vec::new() };
        let name = area.start.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        map.push(u32::MAX, name.into(), Kind::Folder, Sum::default());
        let mut level = vec![(0u32, area.start.clone())];
        while !level.is_empty() {
            let seen = crate::each(level.len(), |i| reader.level(&level[i].1));
            if reader.stopped() {
                return Err(AppError::new(ErrorCode::Cancelled, "멈췄습니다."));
            }
            let mut next = Vec::new();
            for ((id, path), l) in level.into_iter().zip(seen) {
                map.nodes[id as usize].denied = l.denied;
                map.first[id as usize] = map.nodes.len() as u32;
                let small = (l.small.files > 0).then_some(("".into(), Kind::Small, l.small));
                for (name, kind, sum) in l.children.into_iter().chain(small) {
                    if kind == Kind::Folder {
                        next.push((map.nodes.len() as u32, path.join(&*name)));
                    }
                    map.push(id, name, kind, sum);
                }
                map.count[id as usize] = map.nodes.len() as u32 - map.first[id as usize];
            }
            level = next;
        }
        if map.nodes[0].denied {
            return Err(AppError::new(ErrorCode::PermissionDenied, "이 폴더를 볼 수 없습니다."));
        }
        // Children always come after their folder, so one walk from the end adds everything up.
        for i in (1..map.nodes.len()).rev() {
            let Node { size, files, last, parent, .. } = map.nodes[i];
            let p = &mut map.nodes[parent as usize];
            p.size += size;
            p.files += files;
            p.last = p.last.max(last);
        }
        Ok(map)
    }
    fn push(&mut self, parent: u32, name: Box<str>, kind: Kind, s: Sum) {
        self.nodes.push(Node {
            parent,
            name,
            kind,
            size: s.size,
            files: s.files,
            last: s.last,
            denied: s.denied,
            gone: false,
        });
        self.first.push(0);
        self.count.push(0);
    }
    fn node(&self, id: u32) -> AppResult<&Node> {
        self.nodes
            .get(id as usize)
            .filter(|n| !n.gone)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "이미 없어진 항목입니다."))
    }
    fn children(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let (f, c) = (self.first[id as usize], self.count[id as usize]);
        (f..f + c).filter(|c| !self.nodes[*c as usize].gone)
    }
    pub(crate) fn of(&self, kind: Kind) -> impl Iterator<Item = u32> + '_ {
        (0..self.nodes.len() as u32)
            .filter(move |i| self.nodes[*i as usize].kind == kind && !self.nodes[*i as usize].gone)
    }
    pub fn start(&self) -> &Path {
        &self.start
    }
    pub fn total(&self) -> (u64, u32) {
        (self.nodes[0].size, self.nodes[0].files)
    }
    /// Closed or refused places, whose size is not in the sum.
    pub fn unseen(&self) -> usize {
        self.nodes.iter().filter(|n| n.denied).count()
    }
    pub fn kind(&self, id: u32) -> AppResult<Kind> {
        self.node(id).map(|n| n.kind)
    }
    pub fn size(&self, id: u32) -> AppResult<u64> {
        self.node(id).map(|n| n.size)
    }
    pub fn path(&self, id: u32) -> AppResult<PathBuf> {
        self.node(id)?;
        let mut parts = Vec::new();
        let mut i = id;
        while i != 0 {
            let n = &self.nodes[i as usize];
            parts.push(&*n.name);
            i = n.parent;
        }
        let mut p = self.start.clone();
        p.extend(parts.iter().rev());
        Ok(p)
    }
    /// The folders from the start down to this one.
    pub fn trail(&self, id: u32) -> AppResult<Vec<(u32, String)>> {
        self.node(id)?;
        let mut out = vec![(id, self.nodes[id as usize].name.to_string())];
        while out[out.len() - 1].0 != 0 {
            let up = self.nodes[out[out.len() - 1].0 as usize].parent;
            out.push((up, self.nodes[up as usize].name.to_string()));
        }
        out.reverse();
        Ok(out)
    }

    /// What is in it, largest first. What would be too thin to see is put together under the id 0.
    pub fn look(&self, id: u32, depth: u32) -> AppResult<Part> {
        let least = self.node(id)?.size / 240;
        Ok(self.part(id, depth, least.max(1)))
    }
    fn part(&self, id: u32, depth: u32, least: u64) -> Part {
        let n = &self.nodes[id as usize];
        let mut parts = Vec::new();
        if depth > 0 {
            let mut rest = Part {
                id: 0,
                name: String::new(),
                size: 0,
                files: 0,
                kind: Kind::Small,
                denied: false,
                parts: Vec::new(),
            };
            for c in self.children(id) {
                let k = &self.nodes[c as usize];
                if k.kind != Kind::Small && k.size >= least {
                    parts.push(self.part(c, depth - 1, least));
                } else {
                    rest.size += k.size;
                    rest.files += k.files;
                }
            }
            parts.sort_by_key(|p| std::cmp::Reverse(p.size));
            if rest.size > 0 {
                parts.push(rest);
            }
        }
        Part { id, name: n.name.to_string(), size: n.size, files: n.files, kind: n.kind, denied: n.denied, parts }
    }

    /// Things that can probably go. Only a proposal: nothing is ever chosen or moved by itself.
    pub fn spare(&self, home: &Path, now: SystemTime) -> Vec<Spare> {
        let now = seconds(Ok(now));
        let downloads = home.join("Downloads");
        let caches = home.join("Library/Caches");
        let mut out: Vec<Spare> = Vec::new();
        let mut inside = vec![false; self.nodes.len()];
        for i in 1..self.nodes.len() {
            let n = &self.nodes[i];
            if n.gone || n.kind == Kind::Small || n.kind == Kind::Closed || inside[n.parent as usize] {
                inside[i] = inside[n.parent as usize];
                continue;
            }
            // Cheap questions first: paths are only put together for what could matter.
            let days = now.saturating_sub(n.last) / DAY;
            let ext = n.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
            let installer = matches!(ext.as_str(), "dmg" | "pkg" | "xip" | "iso" | "msi" | "ipsw");
            let old = days >= 30 && n.size >= LARGE;
            let huge = n.kind == Kind::File && n.size >= 500_000_000 && days >= 180;
            let folder = n.kind == Kind::Folder && n.size >= 20 * LARGE;
            if !(installer || old || huge || folder) || n.size < LARGE {
                continue;
            }
            let Ok(path) = self.path(i as u32) else { continue };
            let parent = path.parent().unwrap_or(&path);
            let built = || &*n.name == "target" && parent.join("Cargo.toml").is_file();
            let tool = || {
                [
                    ".npm",
                    ".cache",
                    ".gradle/caches",
                    ".cargo/registry",
                    ".m2/repository",
                    "Library/Developer/CoreSimulator/Caches",
                    "Library/Developer/Xcode/DerivedData",
                    "Library/Developer/Xcode/iOS DeviceSupport",
                ]
                .iter()
                .any(|t| path == home.join(t))
            };
            let why = if folder && (remade(&n.name) || parent == caches || built() || tool()) {
                Why::Remade
            } else if installer && n.kind != Kind::Folder {
                Why::Installer
            } else if old && parent == downloads {
                Why::Download
            } else if huge {
                Why::Large
            } else {
                continue;
            };
            if !may_move(&path, home) {
                continue;
            }
            inside[i] = true;
            let folder = parent.strip_prefix(home).unwrap_or(parent).to_string_lossy().into_owned();
            out.push(Spare { id: i as u32, why, name: n.name.to_string(), folder, size: n.size, days });
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.size));
        out
    }

    /// After it has been moved away: its size leaves all the folders it was in.
    pub fn forget(&mut self, id: u32) {
        let Ok(n) = self.node(id) else { return };
        let (size, files, mut up) = (n.size, n.files, n.parent);
        // Everything below it is gone too, and lies behind it.
        self.nodes[id as usize].gone = true;
        for i in id as usize + 1..self.nodes.len() {
            if self.nodes[self.nodes[i].parent as usize].gone {
                self.nodes[i].gone = true;
            }
        }
        while up != u32::MAX {
            let p = &mut self.nodes[up as usize];
            p.size = p.size.saturating_sub(size);
            p.files = p.files.saturating_sub(files);
            up = p.parent;
        }
    }
}

/// Whether this app would ever put it in the trash: only things of the user, never a folder the system or an app counts
/// on, and never what is behind a link.
pub fn may_move(path: &Path, home: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(home) else { return false };
    let parts: Vec<_> =
        rest.components().map(|c| if let Component::Normal(n) = c { n.to_str() } else { None }).collect();
    let Some(parts) = parts.into_iter().collect::<Option<Vec<_>>>() else { return false };
    if crate::rules::others(home).iter().any(|o| path.starts_with(o) || o.starts_with(path)) || parts.contains(&".git")
    {
        return false;
    }
    match parts.as_slice() {
        [] => false,
        // The folders every home has.
        [one] => {
            !one.starts_with('.')
                && ![
                    "Applications",
                    "Desktop",
                    "Documents",
                    "Downloads",
                    "Library",
                    "Movies",
                    "Music",
                    "Pictures",
                    "Public",
                    "AppData",
                    "Videos",
                    "OneDrive",
                ]
                .contains(one)
                || matches!(*one, ".npm" | ".cache")
        }
        ["Library", "Caches", _, ..] | ["Library", "Logs", _, ..] => true,
        ["Library", "Developer", "Xcode", "DerivedData" | "iOS DeviceSupport" | "Archives", ..]
        | ["Library", "Developer", "CoreSimulator", "Caches", ..] => true,
        ["Library" | "AppData", ..] => false,
        [".npm" | ".cache", ..]
        | [".gradle", "caches", ..]
        | [".cargo", "registry", ..]
        | [".m2", "repository", ..] => true,
        [first, ..] => !first.starts_with('.'),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn read(p: &Path) -> Map {
        Map::read(&Area::new(p, p, false), &Progress::default()).unwrap()
    }
    fn file(p: &Path, size: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![7u8; size]).unwrap();
    }
    fn find<'a>(p: &'a Part, name: &str) -> &'a Part {
        p.parts.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn sums_go_up_and_leave_again() {
        let d = tempfile::tempdir().unwrap();
        file(&d.path().join("a/b/large.bin"), 3_000_000);
        file(&d.path().join("a/small.txt"), 100_000);
        file(&d.path().join("c.bin"), 2_000_000);
        file(&d.path().join("그림.app/x/y"), 1_500_000);
        #[cfg(unix)]
        fs::hard_link(d.path().join("c.bin"), d.path().join("same.bin")).unwrap();
        let mut m = read(d.path());
        let (all, files) = m.total();
        assert!((6_600_000..6_790_000).contains(&all), "{all}");
        let top = m.look(0, 3).unwrap();
        assert_eq!(top.parts[0].name, "a");
        assert_eq!(find(&top, "그림.app").kind, Kind::Package);
        assert!(find(&top, "그림.app").parts.is_empty());
        let large = find(find(find(&top, "a"), "b"), "large.bin");
        assert_eq!(m.path(large.id).unwrap(), d.path().join("a/b/large.bin"));
        assert_eq!(m.trail(large.id).unwrap().len(), 4);
        let (b, id) = (find(find(&top, "a"), "b"), large.id);
        m.forget(b.id);
        assert!(m.path(id).is_err());
        assert_eq!(m.total(), (all - b.size, files - 1));
        assert!(find(&m.look(0, 3).unwrap(), "a").parts.iter().all(|p| p.name != "b"));
    }

    #[test]
    fn closed_places_stay_closed() {
        let d = tempfile::tempdir().unwrap();
        file(&d.path().join("Library/Messages/chat.db"), 2_000_000);
        file(&d.path().join("Library/Fonts/a.ttf"), 1_200_000);
        let top = read(d.path()).look(0, 4).unwrap();
        let library = find(&top, "Library");
        assert!(library.parts.iter().all(|p| p.name != "Messages"));
        let m = Map::read(&Area::new(d.path(), d.path(), true), &Progress::default()).unwrap();
        let top = m.look(0, 4).unwrap();
        let kept = find(find(&top, "Library"), "Messages");
        assert!(kept.kind == Kind::Closed && kept.size >= 2_000_000 && kept.parts.is_empty());
    }

    #[test]
    fn proposes_only_what_can_go() {
        let d = tempfile::tempdir().unwrap();
        let h = d.path();
        file(&h.join("일/node_modules/x/big.js"), 21_000_000);
        file(&h.join("Downloads/old.mov"), 1_100_000);
        file(&h.join("Downloads/setup.dmg"), 1_100_000);
        file(&h.join("Documents/논문.pdf"), 1_100_000);
        file(&h.join("Library/Application Support/x/node_modules/y"), 21_000_000);
        let m = read(h);
        let today: Vec<_> = m.spare(h, SystemTime::now()).iter().map(|s| (s.why, s.name.clone())).collect();
        assert_eq!(today, [(Why::Remade, "node_modules".into()), (Why::Installer, "setup.dmg".into())]);
        let later = m.spare(h, SystemTime::now() + Duration::from_secs(40 * 86_400));
        assert!(later.iter().any(|s| s.why == Why::Download && s.name == "old.mov" && s.days == 40 || s.days == 39));
        assert!(later.iter().all(|s| s.name != "논문.pdf"));
    }

    #[test]
    fn some_places_are_never_moved() {
        let h = Path::new("/Users/someone");
        for no in [
            "",
            "Documents",
            "Library",
            "Library/Preferences/a",
            "Library/Caches",
            ".ssh",
            ".ssh/id",
            ".git",
            "일/.git",
            "Library/Messages/a",
            "Library/Containers",
            "Pictures/Photos Library.photoslibrary",
            "../other/a",
            "Music/Music/Media",
        ] {
            assert!(!may_move(&h.join(no), h), "{no}");
        }
        for yes in
            ["일/node_modules", "Documents/a.pdf", "Library/Caches/x", ".npm", ".cargo/registry", "Movies/영상.mov"]
        {
            assert!(may_move(&h.join(yes), h), "{yes}");
        }
        assert!(!may_move(Path::new("/Applications/a.app"), h) && !may_move(Path::new("/"), h));
    }

    #[test]
    fn can_be_stopped() {
        let d = tempfile::tempdir().unwrap();
        let p = Progress::default();
        p.stop.store(true, Ordering::Relaxed);
        assert_eq!(Map::read(&Area::new(d.path(), d.path(), false), &p).err().unwrap().code, ErrorCode::Cancelled);
    }
}
