//! Finding files by name, and showing what takes up the disk. Both read only when asked, on a thread of their own, and
//! let go of what they have read soon after the last look.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_find::space::{may_move, Area};
use ol_find::{twins, Index, Map, Progress, Rules, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

const SETTING: &str = "find";
/// How long the names stay in memory after the last search, and the picture of the disk after the last look.
const KEPT: Duration = Duration::from_secs(20);
const MAP_KEPT: Duration = Duration::from_secs(600);
const MOST: usize = 200;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn home() -> AppResult<PathBuf> {
    // Tests bring a home of their own, so that no picture of theirs shows a name of the user's.
    #[cfg(feature = "selftest")]
    if let Some(h) = std::env::var_os("OL_FIND_HOME") {
        return Ok(PathBuf::from(h));
    }
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
        .ok_or_else(|| AppError::internal("사용자 폴더를 찾지 못했습니다."))
}
/// The folder as somebody would say it: from the home on, not from the start of the disk.
fn place(path: &Path, home: &Path) -> String {
    let up = path.parent().unwrap_or(path);
    let cloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if let Ok(rest) = up.strip_prefix(&cloud) {
        return Path::new("iCloud Drive").join(rest).to_string_lossy().into_owned();
    }
    match up.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "홈".into(),
        Ok(rest) => rest.to_string_lossy().into_owned(),
        Err(_) => up.to_string_lossy().into_owned(),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    on: bool,
    scope: Scope,
    more: Vec<PathBuf>,
}

#[derive(Default)]
struct Names {
    index: Option<Arc<Index>>,
    reading: bool,
    used: Option<Instant>,
    /// When the list was last brought up to date, and how long that took.
    checked: Option<(Instant, Duration)>,
    /// Why there is no list.
    failed: Option<String>,
    /// What the latest answers were. Only these can be opened.
    told: VecDeque<(u32, Vec<PathBuf>)>,
    turn: u32,
}

pub struct Find {
    app: Arc<App>,
    file: Option<PathBuf>,
    names: Mutex<Names>,
    stop: Mutex<Arc<AtomicBool>>,
}

impl Find {
    pub fn new(handle: &AppHandle, app: &Arc<App>) -> Self {
        let file = crate::data::folder(handle, app).ok().map(|d| d.join("file-names.idx"));
        Self { app: app.clone(), file, names: Mutex::default(), stop: Mutex::default() }
    }
    fn prefs(&self) -> AppResult<Prefs> {
        Ok(self.app.store().setting(SETTING)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }
    fn keep(&self, p: &Prefs) -> AppResult<()> {
        let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        self.app.store().set_setting(SETTING, &text)?;
        // What was read by the old rules is of no use any more, and nothing stays behind when it is turned off.
        lock(&self.stop).store(true, Ordering::Relaxed);
        *lock(&self.stop) = Arc::default();
        *lock(&self.names) = Names::default();
        if let (false, Some(f)) = (p.on, &self.file) {
            let _ = std::fs::remove_file(f);
        }
        Ok(())
    }
    fn view(&self) -> AppResult<Value> {
        let p = self.prefs()?;
        let n = lock(&self.names);
        Ok(json!({ "on": p.on, "scope": p.scope, "more": p.more, "reading": n.reading, "failed": n.failed }))
    }

    /// Makes sure there is a list, if need be an old one, and has it brought up to date behind it.
    fn wake(self: &Arc<Self>, p: &Prefs) -> AppResult<Option<Arc<Index>>> {
        let rules = Rules::new(p.scope, &home()?, &p.more);
        let mut n = lock(&self.names);
        n.used = Some(Instant::now());
        if n.index.is_none() && !n.reading {
            n.index = self.file.as_ref().and_then(|f| Index::load(f, &rules)).map(Arc::new);
            if n.index.is_some() {
                self.let_go_later();
            }
        }
        // While somebody types, looking again takes at most a twentieth of the time.
        let due = n.checked.is_none_or(|(at, took)| at.elapsed() > (took * 20).max(Duration::from_secs(2)));
        if due && !n.reading {
            n.reading = true;
            let (me, old, stop) = (self.clone(), n.index.clone(), lock(&self.stop).clone());
            std::thread::spawn(move || me.refresh(&rules, old, &stop));
        }
        Ok(n.index.clone())
    }
    fn refresh(self: &Arc<Self>, rules: &Rules, old: Option<Arc<Index>>, stop: &AtomicBool) {
        let start = Instant::now();
        let read = Index::read(rules, old.as_deref(), stop);
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let mut n = lock(&self.names);
        n.reading = false;
        n.checked = Some((Instant::now(), start.elapsed()));
        n.failed = None;
        let fresh = match read {
            Ok((new, true)) => {
                let new = Arc::new(new);
                if n.index.replace(new.clone()).is_none() {
                    self.let_go_later();
                }
                Some(new)
            }
            Ok(_) => None,
            Err(e) => {
                n.failed = Some(e.message);
                None
            }
        };
        let failed = n.failed.is_some();
        drop(n);
        if let (Some(new), Some(f)) = (&fresh, &self.file) {
            // Without the file it is only read anew next time.
            let _ = new.save(f);
            if stop.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(f);
            }
        }
        if fresh.is_some() || failed {
            self.app.bus.publish("find.changed", None, Value::Null);
        }
    }
    fn let_go_later(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            std::thread::sleep(KEPT / 4);
            let Some(me) = me.upgrade() else { return };
            let mut n = lock(&me.names);
            if n.index.is_none() {
                return;
            }
            if !n.reading && n.used.is_none_or(|u| u.elapsed() > KEPT) {
                n.index = None;
                n.checked = None;
                return;
            }
        });
    }

    #[cfg(feature = "selftest")]
    pub fn awake(&self) -> bool {
        lock(&self.names).index.is_some()
    }
    pub fn search(self: &Arc<Self>, text: &str, most: usize) -> AppResult<Value> {
        let p = self.prefs()?;
        if !p.on {
            return Ok(json!({ "on": false, "reading": false, "total": 0, "hits": [] }));
        }
        let index = self.wake(&p)?;
        let (hits, total) = index.as_ref().map(|i| i.search(text, most.min(MOST))).unwrap_or_default();
        let home = home()?;
        // Dates and sizes are asked now, and what has gone since is left out.
        let mut paths = Vec::with_capacity(hits.len());
        let mut out = Vec::with_capacity(hits.len());
        for h in hits {
            let Ok(m) = h.path.symlink_metadata() else { continue };
            let changed = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
            out.push(json!({
                "name": h.path.file_name().map(|n| n.to_string_lossy()), "place": place(&h.path, &home),
                "folder": m.is_dir(), "size": (!m.is_dir()).then_some(m.len()), "changed": changed,
            }));
            paths.push(h.path);
        }
        let mut n = lock(&self.names);
        n.turn = n.turn.wrapping_add(1);
        let turn = n.turn;
        n.told.push_back((turn, paths));
        if n.told.len() > 6 {
            n.told.pop_front();
        }
        Ok(
            json!({ "on": true, "reading": n.reading && index.is_none(), "failed": n.failed, "turn": turn, "total": total, "hits": out }),
        )
    }
    pub(crate) fn told(&self, turn: u32, at: usize) -> AppResult<PathBuf> {
        let n = lock(&self.names);
        let found = n.told.iter().find(|(t, _)| *t == turn).and_then(|(_, p)| p.get(at));
        found.cloned().ok_or_else(|| AppError::new(ErrorCode::NotFound, "파일을 다시 찾아 주세요."))
    }
}

#[derive(Default)]
struct Look {
    map: Option<Map>,
    used: Option<Instant>,
    turn: u32,
    /// The groups of equal files shown last.
    twins: Option<Vec<twins::Group>>,
}
pub struct Space {
    app: Arc<App>,
    look: Mutex<Look>,
    progress: Mutex<Option<Arc<Progress>>>,
}

impl Space {
    pub fn new(app: &Arc<App>) -> Self {
        Self { app: app.clone(), look: Mutex::default(), progress: Mutex::default() }
    }
    fn stop(&self) {
        if let Some(p) = lock(&self.progress).take() {
            p.stop.store(true, Ordering::Relaxed);
        }
    }
    fn close(&self) {
        self.stop();
        let mut l = lock(&self.look);
        l.turn += 1;
        l.map = None;
        l.twins = None;
    }
    fn read(self: &Arc<Self>, start: &Path) -> AppResult<()> {
        self.close();
        let area = Area::new(start, &home()?, self.app.platform.sees_whole_disk());
        let progress = Arc::new(Progress::default());
        *lock(&self.progress) = Some(progress.clone());
        let turn = lock(&self.look).turn;
        let (me, p) = (self.clone(), progress.clone());
        std::thread::spawn(move || {
            let read = Map::read(&area, &p);
            // Another one has begun, or the page was left.
            if p.stop.swap(true, Ordering::Relaxed) {
                return;
            }
            lock(&me.progress).take();
            let failed = read.as_ref().err().map(|e| e.message.clone());
            {
                let mut l = lock(&me.look);
                if l.turn != turn {
                    return;
                }
                l.map = read.ok();
                l.used = Some(Instant::now());
            }
            me.app.bus.publish("space.ready", None, json!({ "failed": failed }));
            me.let_go_later(turn);
        });
        self.tell(progress);
        Ok(())
    }
    fn let_go_later(self: &Arc<Self>, turn: u32) {
        let me = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            std::thread::sleep(MAP_KEPT / 4);
            let Some(me) = me.upgrade() else { return };
            let mut l = lock(&me.look);
            if l.turn != turn || l.map.is_none() {
                return;
            }
            if l.used.is_none_or(|u| u.elapsed() > MAP_KEPT) {
                l.map = None;
                l.twins = None;
                return;
            }
        });
    }
    /// Compares the large files with each other. This reads them, so it only happens when it is asked for.
    fn compare(self: &Arc<Self>) -> AppResult<()> {
        self.stop();
        let home = home()?;
        let files = self.with(|m| Ok(twins::candidates(m, &home)))?;
        let progress = Arc::new(Progress::default());
        *lock(&self.progress) = Some(progress.clone());
        let turn = lock(&self.look).turn;
        let (me, p) = (self.clone(), progress.clone());
        std::thread::spawn(move || {
            let found = twins::find(files, &p);
            if p.stop.swap(true, Ordering::Relaxed) {
                return;
            }
            lock(&me.progress).take();
            let failed = found.as_ref().err().map(|e| e.message.clone());
            {
                let mut l = lock(&me.look);
                if l.turn != turn {
                    return;
                }
                l.used = Some(Instant::now());
                l.twins = found.ok();
            }
            me.app.bus.publish("space.twins", None, json!({ "failed": failed }));
        });
        self.tell(progress);
        Ok(())
    }
    fn tell(self: &Arc<Self>, progress: Arc<Progress>) {
        let me = self.clone();
        std::thread::spawn(move || {
            while !progress.stop.load(Ordering::Relaxed) {
                let (bytes, files) = (progress.bytes.load(Ordering::Relaxed), progress.files.load(Ordering::Relaxed));
                me.app.bus.publish("space.progress", None, json!({ "bytes": bytes, "files": files }));
                std::thread::sleep(Duration::from_millis(150));
            }
        });
    }
    /// What is still there of the groups; one that is left alone has no twin any more.
    fn doubles(&self) -> AppResult<Value> {
        let home = home()?;
        let l = lock(&self.look);
        let (Some(map), Some(groups)) = (&l.map, &l.twins) else { return Ok(Value::Null) };
        let here: Vec<_> = groups
            .iter()
            .map(|(size, files)| (size, files.iter().filter(|(id, _)| map.path(*id).is_ok()).collect::<Vec<_>>()))
            .filter(|(_, files)| files.len() > 1)
            .take(200)
            .map(|(size, files)| {
                let files: Vec<_> = files.iter().map(|(id, p)| json!({ "id": id, "name": p.file_name().map(|n| n.to_string_lossy()), "folder": place(p, &home) })).collect();
                json!({ "size": size, "files": files })
            })
            .collect();
        Ok(json!(here))
    }
    /// One of each group always stays, and what goes is read against it once more right before.
    pub fn away_doubles(&self, ids: &[u32]) -> AppResult<Value> {
        let groups = lock(&self.look).twins.clone().unwrap_or_default();
        let (mut go, mut failed) = (Vec::new(), Vec::new());
        for id in ids {
            let group = groups.iter().map(|(_, g)| g).find(|g| g.iter().any(|(i, _)| i == id));
            let group = group.ok_or_else(|| AppError::new(ErrorCode::Conflict, "중복 파일을 다시 찾아 주세요."))?;
            let stays: Vec<_> = group.iter().filter(|(i, _)| !ids.contains(i)).collect();
            if stays.is_empty() {
                return Err(AppError::invalid("같은 파일 중 하나는 남겨 두어야 합니다."));
            }
            go.push((*id, group.iter().find(|(i, _)| i == id).map(|(_, p)| p.clone()).unwrap_or_default(), stays));
        }
        let mut sum = (0, 0);
        for (id, path, stays) in go {
            if !stays.iter().any(|(_, s)| twins::same(s, &path)) {
                failed.push(json!([path.file_name().map(|n| n.to_string_lossy()), "그사이 바뀌어 그대로 두었습니다."]));
                continue;
            }
            let r = self.away(&[id])?;
            sum = (sum.0 + r["moved"].as_u64().unwrap_or(0), sum.1 + r["size"].as_u64().unwrap_or(0));
            failed.extend(r["failed"].as_array().cloned().unwrap_or_default());
        }
        Ok(json!({ "moved": sum.0, "size": sum.1, "failed": failed }))
    }
    fn with<T>(&self, f: impl FnOnce(&mut Map) -> AppResult<T>) -> AppResult<T> {
        let mut l = lock(&self.look);
        l.used = Some(Instant::now());
        f(l.map.as_mut().ok_or_else(|| AppError::new(ErrorCode::NotFound, "저장 공간을 다시 확인하세요."))?)
    }

    fn trash(&self, path: &Path) -> AppResult<()> {
        #[cfg(feature = "selftest")]
        if let Some(t) = std::env::var_os("OL_TEST_TRASH") {
            let to = PathBuf::from(t).join(path.file_name().unwrap_or_default());
            return std::fs::rename(path, to).map_err(|_| AppError::internal("시험용 휴지통으로 옮기지 못했습니다."));
        }
        self.app.platform.trash(path)
    }
    /// To the trash, one by one, each checked again right before. Nothing is ever deleted here.
    pub fn away(&self, ids: &[u32]) -> AppResult<Value> {
        let home = home()?;
        let (mut moved, mut size, mut failed) = (0, 0, Vec::new());
        for id in ids {
            // What lay in a folder that has just gone went with it.
            let Ok((path, bytes)) = self.with(|m| Ok((m.path(*id)?, m.size(*id)?))) else { continue };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match movable(&path, &home).and_then(|()| self.trash(&path)) {
                Ok(()) => {
                    self.with(|m| {
                        m.forget(*id);
                        Ok(())
                    })?;
                    moved += 1;
                    size += bytes;
                }
                Err(e) => failed.push(json!([name, e.message])),
            }
        }
        Ok(json!({ "moved": moved, "size": size, "failed": failed }))
    }
}

/// Judged by where it really lies: a link on the way could lead out of the user's folder.
fn movable(path: &Path, home: &Path) -> AppResult<()> {
    let gone = || AppError::new(ErrorCode::NotFound, "이미 없어진 항목입니다.");
    path.symlink_metadata().map_err(|_| gone())?;
    let up = path.parent().and_then(|p| p.canonicalize().ok()).ok_or_else(gone)?;
    let real = up.join(path.file_name().ok_or_else(gone)?);
    let home_real = home.canonicalize().map_err(|_| gone())?;
    if may_move(path, home) && may_move(&real, &home_real) {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::PermissionDenied, "시스템이나 다른 앱이 쓰는 항목이라 옮기지 않습니다."))
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::System), allowed_when_paused: false, ..spec };
    let me = handle.state::<Arc<Find>>().inner().clone();

    let x = me.clone();
    r.register(on(read("find.status")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.view()
    });
    let x = me.clone();
    r.register(on(write("find.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: Option<bool>,
            scope: Option<Scope>,
            /// A folder that is no longer searched.
            without: Option<PathBuf>,
        }
        let a: Args = parse_args(args)?;
        let mut p = x.prefs()?;
        p.on = a.on.unwrap_or(p.on);
        p.scope = a.scope.unwrap_or(p.scope);
        p.more.retain(|m| Some(m) != a.without.as_ref());
        x.keep(&p)?;
        if p.on {
            x.wake(&p)?;
        }
        x.view()
    });
    let x = me.clone();
    r.register(on(write("find.folder")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if let Some(dir) = rfd::FileDialog::new().set_title("함께 찾을 폴더 선택").pick_folder() {
            let mut p = x.prefs()?;
            if !p.more.contains(&dir) {
                p.more.push(dir);
                x.keep(&p)?;
                x.wake(&p)?;
            }
        }
        x.view()
    });
    let x = me.clone();
    r.register(on(read("find.search")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            text: String,
            limit: usize,
        }
        let a: Args = parse_args(args)?;
        x.search(&a.text.chars().take(200).collect::<String>(), a.limit)
    });
    let x = me;
    r.register(on(write("find.open")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u32,
            at: usize,
            reveal: bool,
        }
        let a: Args = parse_args(args)?;
        let path = x.told(a.turn, a.at)?;
        path.symlink_metadata().map_err(|_| AppError::new(ErrorCode::NotFound, "파일이 없어졌습니다."))?;
        if !a.reveal {
            match x.app.platform.open_path(&path) {
                // Where files cannot be opened from here, they are at least shown.
                Err(e) if e.code == ErrorCode::Unsupported => {}
                done => return done.map(|()| Value::Null),
            }
        }
        x.app.platform.reveal(&path)?;
        Ok(Value::Null)
    });

    let me = handle.state::<Arc<Space>>().inner().clone();
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: u32,
    }
    let x = me.clone();
    r.register(on(read("space.disk")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let (total, free) = x.app.platform.disk(&home()?)?;
        Ok(json!({
            "total": total, "free": free, "whole": x.app.platform.sees_whole_disk(),
            "reading": lock(&x.progress).is_some(), "ready": lock(&x.look).map.is_some(),
        }))
    });
    let x = me.clone();
    r.register(on(write("space.read")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum What {
            Disk,
            Home,
            Folder,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            what: What,
        }
        let home = home()?;
        let start = match parse_args::<Args>(args)?.what {
            What::Home => home,
            What::Disk => home.ancestors().last().unwrap_or(&home).to_owned(),
            What::Folder => match rfd::FileDialog::new().set_title("크기를 볼 폴더나 디스크 선택").pick_folder()
            {
                Some(p) => p,
                None => return Ok(json!({ "started": false })),
            },
        };
        x.read(&start)?;
        Ok(json!({ "started": true }))
    });
    let x = me.clone();
    r.register(on(write("space.close")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.close();
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(read("space.look")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let home = home()?;
        x.with(|m| {
            let part = m.look(id, 5)?;
            // Only for what is shown in the list, which is what can be chosen.
            let movable: Vec<u32> = part.parts.iter().filter(|p| p.id != 0 && may_move(&m.path(p.id).unwrap_or_default(), &home)).map(|p| p.id).collect();
            let start = m.start().to_owned();
            Ok(json!({ "part": part, "trail": m.trail(id)?, "movable": movable, "unseen": m.unseen(), "all": m.total().0, "disk": start.parent().is_none(), "home": start == home }))
        })
    });
    let x = me.clone();
    r.register(on(read("space.spare")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let home = home()?;
        x.with(|m| Ok(json!(m.spare(&home, SystemTime::now()).into_iter().take(300).collect::<Vec<_>>())))
    });
    let x = me.clone();
    r.register(on(write("space.reveal")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let path = x.with(|m| m.path(id))?;
        x.app.platform.reveal(&path)?;
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("space.move")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<u32>,
            /// Chosen among equal files, of which one has to stay.
            #[serde(default)]
            twins: bool,
        }
        let a: Args = parse_args(args)?;
        if a.twins {
            x.away_doubles(&a.ids)
        } else {
            x.away(&a.ids)
        }
    });
    let x = me.clone();
    r.register(on(write("space.compare")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.compare()?;
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("space.stop")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.stop();
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(read("space.twins")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.doubles()
    });
    let x = me;
    r.register(on(write("space.trash")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.app.platform.open_trash()?;
        Ok(Value::Null)
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn places_are_told_from_the_home_on() {
        let h = Path::new("/Users/someone");
        // Windows shows its own separators.
        let place = |path: &Path, home: &Path| super::place(path, home).replace('\\', "/");
        assert_eq!(place(&h.join("a.pdf"), h), "홈");
        assert_eq!(place(&h.join("Documents/일/a.pdf"), h), "Documents/일");
        assert_eq!(place(&h.join("Library/Mobile Documents/com~apple~CloudDocs/일/a.pdf"), h), "iCloud Drive/일");
        assert_eq!(place(Path::new("/opt/x/a"), h), "/opt/x");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_lead_out_of_the_home() {
        let (h, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let h = h.path();
        std::fs::write(out.path().join("중요.txt"), "").unwrap();
        std::fs::create_dir(h.join("일")).unwrap();
        std::fs::write(h.join("일/a.txt"), "").unwrap();
        std::os::unix::fs::symlink(out.path(), h.join("일/밖")).unwrap();
        assert!(movable(&h.join("일/a.txt"), h).is_ok());
        // The link itself may go; what it leads to may not.
        assert!(movable(&h.join("일/밖"), h).is_ok());
        assert!(movable(&h.join("일/밖/중요.txt"), h).is_err());
        assert!(movable(&h.join("일/없음"), h).is_err());
        std::fs::create_dir(h.join("Documents")).unwrap();
        assert!(movable(&h.join("Documents"), h).is_err());
    }
}
