//! Sorting files by the user's rules. Every batch is planned first, written down before it happens, never overwrites
//! anything and can be taken back. A rule acts by itself only after the user has switched it on.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_WORKFLOW};
use ol_core::{now_rfc3339, parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_flow::watch::Watcher;
use ol_flow::{check, duplicates, plan, suggest_name, undo, Action, Condition, Entry, Problem, Rule, Step, Undo};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

fn scan(rule: &Rule) -> AppResult<Vec<ol_flow::Candidate>> {
    ol_flow::scan_with(rule, |p| {
        let os = crate::file_commands::native();
        os.letters(&os.decode_image(p)?)
    })
}
const KIND: &str = "flow_rule";
/// More than this at once is never done without asking: it is more likely a mistake in the rule.
const MOST_AT_ONCE: usize = 50;
/// Rules about age need a look now and then even when nothing changes.
const LOOK_AGAIN: Duration = Duration::from_secs(3600);

#[derive(Default)]
struct State {
    watchers: BTreeMap<String, Arc<Watcher>>,
    pending: BTreeSet<PathBuf>,
    folders: BTreeMap<PathBuf, Vec<String>>,
    waking: bool,
    native_wake: bool,
    jobs: BTreeMap<String, u64>,
    errors: BTreeMap<String, String>,
    activity: u64,
    /// Groups last shown to the user; only these files may be sent to the trash, and never all of a group.
    groups: Vec<Vec<PathBuf>>,
    turn: u64,
}

impl State {
    fn queue_scan(&mut self, path: &Path, turn: u64) -> Option<Duration> {
        if self.turn != turn || !self.pending.insert(path.to_owned()) {
            return None;
        }
        Some(if self.waking { Duration::from_secs(3) } else { Duration::from_millis(400) })
    }
}
#[test]
fn wake_merges_folder_changes() {
    let mut s = State { waking: true, ..State::default() };
    let path = Path::new("same");
    assert_eq!(s.queue_scan(path, 0), Some(Duration::from_secs(3)));
    assert!(s.queue_scan(path, 0).is_none());
    assert!(s.queue_scan(Path::new("other"), 0).is_some());
    assert!(s.queue_scan(Path::new("old"), 1).is_none());
}
pub struct Flow {
    app: Arc<App>,
    state: Mutex<State>,
    /// One batch at a time, so that two rules never plan for the same place.
    working: Mutex<()>,
    operator: Mutex<std::sync::Weak<crate::operator::Operator>>,
}

impl Flow {
    pub fn new(app: &Arc<App>) -> Self {
        Self { app: app.clone(), state: Mutex::default(), working: Mutex::new(()), operator: Default::default() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn active(&self) -> bool {
        self.app.is_enabled(ModuleId::Flow) && !self.app.is_paused()
    }
    fn rules(&self) -> AppResult<Vec<Rule>> {
        Ok(self.app.store().items(KIND, false)?.iter().filter_map(|r| serde_json::from_str(&r.body).ok()).collect())
    }
    fn rule(&self, id: &str) -> AppResult<Rule> {
        self.rules()?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "규칙을 찾을 수 없습니다."))
    }
    fn keep(&self, r: &Rule) -> AppResult<()> {
        let body = serde_json::to_string(r).map_err(|_| AppError::internal("규칙을 저장하지 못했습니다."))?;
        self.app.store().put_item(&r.id, KIND, &body)
    }

    /// Carries out steps that were planned from `rule`. Each file is written into the journal before it is touched.
    fn carry_out(&self, rule: &Rule, steps: &[Step]) -> AppResult<Value> {
        self.execute(rule, steps, &|| false)
    }
    fn execute(&self, rule: &Rule, steps: &[Step], cancel: &dyn Fn() -> bool) -> AppResult<Value> {
        let batch = self.app.store().new_flow_batch()?;
        if let Some(o) = self.operator.lock().unwrap_or_else(PoisonError::into_inner).upgrade() {
            o.ignore_outputs(steps)
        }
        let at = now_rfc3339();
        {
            // What we do ourselves must not wake the rules again.
            let s = self.state();
            let paths: Vec<PathBuf> = steps.iter().flat_map(|s| [s.from.clone(), s.to.clone()]).collect();
            s.watchers.values().for_each(|w| w.ignore(&paths));
        }
        let mut written = BTreeMap::new();
        let results = {
            let mut journal = |e: &Entry| -> AppResult<()> {
                let text = serde_json::to_string(e).map_err(|_| AppError::internal("기록을 저장하지 못했습니다."))?;
                written.insert(e.from.clone(), self.app.store().add_flow_entry(batch, &rule.name, &at, &text)?);
                Ok(())
            };
            ol_flow::run(steps, &rule.action, &mut journal, &*crate::file_commands::native(), &|| {
                !self.active() || cancel()
            })
        };
        let (mut done, mut failed) = (0, Vec::new());
        for (step, r) in steps.iter().zip(&results) {
            // Files that failed early never got into the journal.
            let row = written.get(&step.from).copied();
            match r {
                Ok(_) => done += 1,
                Err(e) => {
                    let id = match row {
                        Some(id) => id,
                        None => self.app.store().add_flow_entry(
                            batch,
                            &rule.name,
                            &at,
                            &json!({"from":step.from}).to_string(),
                        )?,
                    };
                    self.app.store().fail_flow(
                        id,
                        &format!("{} · {}", file_name(&step.from), e.message),
                        &json!([rule.id, step.from]).to_string(),
                    )?;
                    failed.push(json!([file_name(&step.from), e.message]));
                    continue;
                }
            }
            if let Some(row) = row {
                self.app.store().set_flow_state(row, if r.is_ok() { "done" } else { "failed" })?;
            }
        }
        self.app.bus.publish("flow.changed", None, Value::Null);
        Ok(json!({ "batch": batch, "done": done, "failed": failed, "skipped": steps.len() - results.len() }))
    }

    fn rescan(self: &Arc<Self>, path: &Path, ids: &[String], turn: u64) {
        let Some(delay) = self.state().queue_scan(path, turn) else { return };
        let x = self.clone();
        let path = path.to_owned();
        let ids = ids.to_owned();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            {
                let mut s = x.state();
                if s.turn != turn {
                    return;
                }
                s.pending.remove(&path);
                s.waking = false;
            }
            for id in ids {
                let live = {
                    let s = x.state();
                    s.turn == turn && s.watchers.get(&id).is_some_and(|w| w.running())
                };
                if live {
                    x.act_alone(&id)
                }
            }
        });
    }
    fn act_alone(&self, id: &str) {
        let _one = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        let work = || -> AppResult<Option<(String, usize, usize)>> {
            let rule = self.rule(id)?;
            if !rule.on || !self.active() {
                return Ok(None);
            }
            let steps: Vec<Step> = plan(&rule, &scan(&rule)?).into_iter().filter(|s| s.problem.is_none()).collect();
            // A rename that changes nothing would otherwise run for ever.
            let steps: Vec<Step> = steps.into_iter().filter(|s| s.from != s.to && !settled(&rule, &s.from)).collect();
            if steps.is_empty() {
                return Ok(None);
            }
            if steps.len() > MOST_AT_ONCE {
                return Ok(Some((rule.name, 0, steps.len())));
            }
            let r = self.carry_out(&rule, &steps)?;
            Ok(Some((rule.name, r["done"].as_u64().unwrap_or(0) as usize, 0)))
        };
        match work() {
            Ok(Some((name, done, waiting))) => {
                self.app.bus.publish("flow.ran", None, json!({ "rule": name, "done": done, "waiting": waiting }));
            }
            Ok(None) => {}
            Err(e) => eprintln!("flow rule failed: {}", e.code.as_str()),
        }
    }
}

fn difference(pixels: &[u8]) -> u64 {
    pixels.as_chunks::<9>().0.iter().flat_map(|r| r.windows(2)).fold(0, |hash, p| (hash << 1) | u64::from(p[0] > p[1]))
}
#[test]
fn gradient_hash() {
    let p: Vec<u8> = (0..72).collect();
    assert_eq!(difference(&p), 0);
    assert_eq!(difference(&p.into_iter().rev().collect::<Vec<_>>()), u64::MAX);
}
fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether a rule that acts by itself has already dealt with a file. A renaming rule matches its own results as well,
/// and a copying one finds the original again every time.
fn settled(rule: &Rule, file: &Path) -> bool {
    let template = match &rule.action {
        Action::Rename { template } => template,
        Action::Archive => return file.with_file_name(format!("{}.tar", file_name(file))).exists(),
        Action::Tag { .. } => return file.with_file_name(format!("{}.flow-tag.json", file_name(file))).exists(),
        Action::MoveTo { .. } => return false,
        Action::CopyTo { folder } => {
            let size = |p: &Path| std::fs::metadata(p).ok().map(|m| m.len());
            return size(file).is_some() && size(file) == size(&folder.join(file_name(file)));
        }
        Action::ConvertTo { format } => return file.with_extension(format.ext()).symlink_metadata().is_ok(),
    };
    let name = file_name(file);
    let mut rest = name.as_str();
    let mut fixed = 0;
    for part in template.split(['{', '}']).step_by(2).filter(|p| !p.is_empty() && *p != ".") {
        let Some(at) = rest.find(part) else { return false };
        rest = rest.get(at + part.len()..).unwrap_or_default();
        fixed += 1;
    }
    let dated = !template.contains("{date}")
        || name.split(|c: char| !c.is_ascii_digit() && c != '-').any(|w| {
            w.len() == 10
                && w.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
        });
    dated && (fixed > 0 || template.contains("{date}"))
}

fn me(app: &AppHandle) -> Arc<Flow> {
    app.state::<Arc<Flow>>().inner().clone()
}

/// Watches the folders of the rules that are on, and nothing else.
pub fn refresh(app: &AppHandle) {
    let f = me(app);
    let rules = if f.active() { f.rules().unwrap_or_default() } else { Vec::new() };
    let (old, turn) = {
        let mut s = f.state();
        s.turn += 1;
        s.pending.clear();
        s.folders.clear();
        s.waking = false;
        (std::mem::take(&mut s.watchers), s.turn)
    };
    // Waits for its threads, so not while holding the lock they may want.
    drop(old);
    let mut errors = BTreeMap::new();
    let mut watchers = BTreeMap::new();
    let mut folders = BTreeMap::<PathBuf, Vec<String>>::new();
    for r in rules.into_iter().filter(|r| r.on) {
        folders.entry(r.folder).or_default().push(r.id);
    }
    for (path, ids) in &folders {
        let (x, folder, group) = (f.clone(), path.clone(), ids.clone());
        match Watcher::start(path, move || {
            x.state().activity += 1;
            x.rescan(&folder, &group, turn)
        }) {
            Ok(w) => {
                let w = Arc::new(w);
                for id in ids {
                    watchers.insert(id.clone(), w.clone());
                }
            }
            Err(e) => {
                for id in ids {
                    errors.insert(id.clone(), e.message.clone());
                }
            }
        }
    }
    {
        let mut s = f.state();
        if s.turn != turn {
            return;
        }
        s.folders = folders.clone();
        s.errors = errors;
        s.watchers = watchers;
    }
    if !folders.is_empty() {
        std::thread::spawn(move || {
            let mut delay = Duration::from_secs(300);
            loop {
                if f.state().turn != turn {
                    break;
                }
                for (path, ids) in &folders {
                    f.rescan(path, ids, turn)
                }
                let activity = f.state().activity;
                let until = std::time::Instant::now() + delay;
                let mut last = std::time::SystemTime::now();
                while std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_secs(15));
                    if f.state().turn != turn {
                        return;
                    }
                    if !f.state().native_wake && resumed(last.elapsed().unwrap_or_default()) {
                        break;
                    }
                    last = std::time::SystemTime::now();
                }
                let active = f.state().activity != activity
                    || f.app.platform.idle_seconds().is_some_and(|seconds| seconds < 60.);
                delay = next_delay(delay, active);
            }
        });
    }
}

fn resumed(elapsed: Duration) -> bool {
    elapsed > Duration::from_secs(30)
}
fn next_delay(delay: Duration, active: bool) -> Duration {
    if active {
        Duration::from_secs(300)
    } else {
        (delay * 2).min(LOOK_AGAIN)
    }
}
#[test]
fn backoff() {
    assert!(resumed(Duration::from_secs(40)));
    assert!(!resumed(Duration::from_secs(15)));
    assert_eq!(next_delay(LOOK_AGAIN, false), LOOK_AGAIN);
    assert!(next_delay(LOOK_AGAIN, true) < LOOK_AGAIN)
}
fn step_view(s: &Step) -> Value {
    let problem = s.problem.as_ref().map(|p| match p {
        Problem::InvalidName => "사용할 수 없는 이름입니다",
        Problem::Conflict => "같은 이름의 파일이 너무 많습니다",
        Problem::InvalidRule => "규칙이나 파일이 바뀌었습니다",
    });
    json!({"state":json!(s.state()).to_string(),"destination":s.to, "from": s.from, "name": file_name(&s.from), "to": file_name(&s.to),
            "folder": s.to.parent().map(file_name), "problem": problem })
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let f = me(handle);
        let weak = Arc::downgrade(&f);
        let watching = f
            .app
            .platform
            .watch_presence(Arc::new(move |event| {
                if event != ol_core::platform::Presence::Awake {
                    return;
                }
                let Some(x) = weak.upgrade() else { return };
                let (folders, turn) = {
                    let mut state = x.state();
                    if state.folders.is_empty() {
                        return;
                    }
                    state.waking = true;
                    state.activity += 1;
                    (state.folders.clone(), state.turn)
                };
                for (folder, ids) in folders {
                    x.rescan(&folder, &ids, turn)
                }
            }))
            .is_ok();
        f.state().native_wake = watching;
    }
    *me(handle).operator.lock().unwrap_or_else(PoisonError::into_inner) =
        Arc::downgrade(handle.state::<Arc<crate::operator::Operator>>().inner());
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Flow), ..spec };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }

    let h = handle.clone();
    r.register(on(read("flow.rules")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        let (watched, errors) = {
            let state = f.state();
            let mut errors = state.errors.clone();
            let mut watched = BTreeSet::new();
            for (id, watcher) in &state.watchers {
                if let Some(why) = watcher.reason() {
                    errors.insert(id.clone(), why.to_owned());
                } else if watcher.running() {
                    watched.insert(id.clone());
                }
            }
            (watched, errors)
        };
        let list: Vec<Value> = f
            .rules()?
            .iter()
            .map(|r| {
                let target = match &r.action {
                    Action::MoveTo { folder } | Action::CopyTo { folder } => Some(file_name(folder)),
                    _ => None,
                };
                json!({ "rule": r, "folderName": file_name(&r.folder), "targetName": target, "watching": watched.contains(&r.id),
                        "watchError":errors.get(&r.id),"folderExists": r.folder.is_dir() })
            })
            .collect();
        Ok(json!(list))
    });
    let h = handle.clone();
    r.register(on(read("flow.pick_folder")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let _ = &h;
        let picked = rfd::FileDialog::new().set_title("폴더 선택").pick_folder();
        Ok(json!(picked.map(|p| json!({ "path": p, "name": file_name(&p) }))))
    });
    r.register(on(read("flow.pick_file")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new().set_title("문서 선택").pick_file();
        Ok(json!(picked.map(|p| json!({ "path": p, "name": file_name(&p) }))))
    });
    // A saved rule is always off: switching it on is a step of its own.
    let h = handle.clone();
    r.register(on(write("flow.save")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: Option<String>,
            name: String,
            folder: PathBuf,
            conditions: Vec<Condition>,
            action: Action,
        }
        let a: Args = parse_args(args)?;
        let name = a.name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err(AppError::invalid("규칙 이름을 80자 이내로 입력하세요."));
        }
        let id = a.id.unwrap_or_else(|| format!("rule-{}", ctx.request_id));
        let rule =
            Rule { id, name: name.into(), folder: a.folder, on: false, conditions: a.conditions, action: a.action };
        check(&rule).map_err(|e| {
            if e.code == ErrorCode::InvalidInput {
                return e;
            }
            AppError::invalid("조건과 폴더를 확인하세요. 시스템 폴더와 홈 폴더는 사용할 수 없고, 옮길 폴더는 정리할 폴더 밖에 있어야 합니다.")
        })?;
        let f = me(&h);
        f.keep(&rule)?;
        refresh(&h);
        Ok(json!(rule.id))
    });
    let h = handle.clone();
    r.register(on(write("flow.delete")), move |_, args| {
        me(&h).app.store().set_item_deleted(&parse_args::<ById>(args)?.id, true)?;
        refresh(&h);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(read("flow.preview")) }, move |_, args| {
        let rule = me(&h).rule(&parse_args::<ById>(args)?.id)?;
        Ok(json!(plan(&rule, &scan(&rule)?).iter().map(step_view).collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(
        CommandSpec { allowed_when_paused: false, sources: UI_AND_WORKFLOW, ..on(write("flow.run")) },
        move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
                /// The files the user left ticked in the preview.
                files: BTreeSet<PathBuf>,
                expected: Option<Value>,
            }
            let a: Args = parse_args(args)?;
            let f = me(&h);
            let queue = &h.state::<Arc<crate::file_commands::Files>>().queue;
            let weak = Arc::downgrade(&f);
            let title = f.rule(&a.id)?.name;
            let once = std::sync::atomic::AtomicBool::new(false);
            let key = a.id.clone();
            let mut state = f.state();
            if state.jobs.contains_key(&key) {
                return Err(AppError::invalid("이 규칙이 이미 실행 중입니다."));
            }
            let job = queue.submit("flow", &title, move |progress| {
                if once.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    return Err(AppError::invalid("정리하지 못한 파일이 있습니다. ‘최근 작업’에서 확인하세요."));
                }
                let f = weak.upgrade().ok_or_else(|| AppError::internal("폴더 자동 정리가 꺼졌습니다."))?;
                let _one = f.working.lock().unwrap_or_else(PoisonError::into_inner);
                progress.check()?;
                let rule = f.rule(&a.id)?;
                let all = plan(&rule, &scan(&rule)?);
                if a.expected.as_ref().is_some_and(|v| *v != json!(all.iter().map(step_view).collect::<Vec<_>>())) {
                    return Err(AppError::new(ErrorCode::Conflict, "파일이나 규칙이 바뀌었습니다. 다시 확인하세요."));
                }
                let steps: Vec<_> = all.into_iter().filter(|s| a.files.contains(&s.from)).collect();
                if steps.len() != a.files.len() {
                    return Err(AppError::invalid("파일 목록이 바뀌었습니다. 다시 확인하세요."));
                }
                let result = f.execute(&rule, &steps, &|| progress.cancelled())?;
                Ok(if result["failed"] == json!([]) && result["skipped"] == 0 {
                    ol_jobs::Finish::Done(result)
                } else {
                    ol_jobs::Finish::Partial(result)
                })
            });
            state.jobs.insert(key.clone(), job);
            drop(state);
            loop {
                let Some(j) = queue.get(job) else {
                    f.state().jobs.remove(&key);
                    return Err(AppError::internal("작업 기록을 찾지 못했습니다."));
                };
                if j.status.is_over() {
                    f.state().jobs.remove(&key);
                    return j.result.ok_or_else(|| {
                        AppError::new(
                            j.error_code.unwrap_or(ErrorCode::Conflict),
                            j.error.unwrap_or_else(|| "작업이 중단되었습니다.".into()),
                        )
                    });
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        },
    );
    let h = handle.clone();
    r.register(on(write("flow.enable")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            on: bool,
        }
        let a: Args = parse_args(args)?;
        let f = me(&h);
        let mut rule = f.rule(&a.id)?;
        if a.on {
            check(&rule)?;
            let waiting = plan(&rule, &scan(&rule)?).iter().filter(|s| s.problem.is_none()).count();
            if waiting > MOST_AT_ONCE {
                return Err(AppError::new(
                    ErrorCode::Conflict,
                    format!("지금 맞는 파일이 {waiting}개로 너무 많습니다. 미리보기에서 먼저 정리한 뒤 켜세요."),
                ));
            }
        }
        rule.on = a.on;
        f.keep(&rule)?;
        refresh(&h);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("flow.cancel")), move |_, args| {
        let a: ById = parse_args(args)?;
        let job = me(&h).state().jobs.get(&a.id).copied().ok_or_else(|| AppError::invalid("이미 끝난 작업입니다."))?;
        h.state::<Arc<crate::file_commands::Files>>().queue.cancel(job)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(read("flow.retry")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            batch: i64,
        }
        let f = me(&h);
        let failed = f.app.store().failed_files(parse_args::<Args>(args)?.batch)?;
        let mut paths = BTreeSet::new();
        let mut id = String::new();
        for item in failed {
            let (rule, path): (String, PathBuf) =
                serde_json::from_str(&item).map_err(|_| AppError::invalid("지난 작업 기록을 읽지 못했습니다."))?;
            id = rule;
            paths.insert(path);
        }
        let rule = f.rule(&id)?;
        let steps = plan(&rule, &scan(&rule)?);
        let files: Vec<_> =
            steps.iter().filter(|s| paths.contains(&s.from) && s.problem.is_none()).map(|s| &s.from).collect();
        if files.is_empty() {
            return Err(AppError::invalid("다시 정리할 파일이 없습니다."));
        }
        Ok(json!({"id":id,"name":rule.name,"steps":steps.iter().map(step_view).collect::<Vec<_>>(),"files":files}))
    });
    let h = handle.clone();
    r.register(on(read("flow.history")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(me(&h).app.store().flow_batches(50)?))
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(write("flow.undo")) }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            batch: i64,
        }
        let f = me(&h);
        let _one = f.working.lock().unwrap_or_else(PoisonError::into_inner);
        f.take_back(parse_args::<Args>(args)?.batch)
    });
    r.register(on(read("flow.similar")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let Some(dir) = rfd::FileDialog::new().set_title("비슷한 사진을 찾을 폴더 선택 (최대 500장)").pick_folder()
        else {
            return Ok(json!([]));
        };
        let rule = Rule {
            id: String::new(),
            name: String::new(),
            folder: dir,
            on: false,
            conditions: vec![Condition::Kind("image".into())],
            action: Action::Archive,
        };
        let mut groups: Vec<(u64, Vec<PathBuf>)> = Vec::new();
        let native = crate::file_commands::native();
        let mut errors = 0;
        for c in scan(&rule)?.into_iter().take(500) {
            let kind = ol_file::sniff::of_file(&c.path)?.0;
            let Ok(pic) = ol_file::images::load(&c.path, kind, &*native) else {
                errors += 1;
                continue;
            };
            let small = pic.image.resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
            let hash = difference(small.as_raw());
            if let Some((_, v)) = groups.iter_mut().find(|(h, _)| (*h ^ hash).count_ones() <= 5) {
                v.push(c.path)
            } else {
                groups.push((hash, vec![c.path]))
            }
        }
        if errors > 0 {
            return Err(AppError::invalid(format!("사진 {errors}장을 읽을 수 없습니다.")));
        }
        Ok(json!(groups.into_iter().filter(|(_, v)| v.len() > 1).map(|(_, v)| v).collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(on(read("flow.duplicates")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new().set_title("중복 파일을 찾을 폴더 선택").pick_folders().unwrap_or_default();
        if picked.is_empty() {
            return Ok(Value::Null);
        }
        me(&h).find_duplicates(&picked)
    });
    let h = handle.clone();
    r.register(on(write("flow.trash")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            files: BTreeSet<PathBuf>,
        }
        me(&h).trash_duplicates(&parse_args::<Args>(args)?.files)
    });
    let h = handle.clone();
    r.register(on(read("flow.names")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let _ = &h;
        let picked = rfd::FileDialog::new().set_title("이름을 추천받을 파일 선택").pick_files().unwrap_or_default();
        Ok(json!(picked
            .iter()
            .take(100)
            .map(|p| json!({ "from": p, "name": file_name(p), "to": proposal(p) }))
            .collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(on(write("flow.rename")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            from: PathBuf,
            to: String,
            #[serde(default)]
            copy: bool,
        }
        let a: Args = parse_args(args)?;
        let f = me(&h);
        let _one = f.working.lock().unwrap_or_else(PoisonError::into_inner);
        if a.copy {
            f.named(&a.from, &a.to, true)
        } else {
            f.rename_one(&a.from, &a.to)
        }
    });
}

/// First line of a text as the name, with the day it was last changed.
pub fn proposal(p: &Path) -> Option<String> {
    use std::io::Read;
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
    if !["txt", "md", "csv", "srt", "log"].contains(&ext.to_lowercase().as_str()) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(p).ok()?.take(2000).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let title =
        text.lines().map(|l| l.trim_start_matches(['#', ' ', '\u{feff}'])).find(|l| !l.trim().is_empty())?.to_owned();
    // The braces would be read as places to fill in.
    let title: String = title.chars().filter(|c| !"{}\u{fffd}".contains(*c)).take(60).collect();
    let day = ol_flow::local_day(std::fs::metadata(p).ok()?.modified().ok()?);
    Some(suggest_name(&title, Some(&day), ext))
}

impl Flow {
    /// A renaming of one file, through the same planning, journal and undo as every rule.
    pub fn rename_one(&self, from: &Path, to: &str) -> AppResult<Value> {
        self.named(from, to, false)
    }
    fn named(&self, from: &Path, to: &str, copy: bool) -> AppResult<Value> {
        let odd = || AppError::invalid("사용할 수 없는 이름입니다. 다른 이름을 입력하세요.");
        if to.contains(['{', '}', '/', '\\']) {
            return Err(odd());
        }
        let rule = Rule {
            id: "one".into(),
            name: "이름 바꾸기".into(),
            folder: from.parent().ok_or_else(odd)?.to_owned(),
            on: false,
            conditions: vec![Condition::NameContains(file_name(from))],
            action: Action::Rename { template: to.to_owned() },
        };
        let found: Vec<_> = scan(&rule)?.into_iter().filter(|c| c.path == from).collect();
        if found.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "파일을 찾을 수 없거나 다른 앱이 파일을 바꾸는 중입니다."));
        }
        let mut steps = plan(&rule, &found);
        if copy {
            for step in &mut steps {
                step.keep_original()
            }
        }
        self.carry_out(&rule, &steps)
    }

    pub fn take_back(&self, batch: i64) -> AppResult<Value> {
        let rows = self.app.store().flow_entries(batch)?;
        let entries: Vec<(i64, Entry)> =
            rows.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect();
        {
            let s = self.state();
            let paths: Vec<PathBuf> = entries.iter().flat_map(|(_, e)| [e.from.clone(), e.to.clone()]).collect();
            s.watchers.values().for_each(|w| w.ignore(&paths));
        }
        let (mut back, mut failed) = (0, Vec::new());
        // Last first, as they were done.
        for (row, e) in entries.iter().rev() {
            let r =
                undo(std::slice::from_ref(e)).pop().unwrap_or_else(|| Err(AppError::internal("되돌리지 못했습니다.")));
            let r = match r {
                Ok(Undo::Restored(_)) => Ok(()),
                Ok(Undo::TrashCandidate(p)) => self.app.platform.trash(&p),
                Err(e) => Err(e),
            };
            match r {
                Ok(()) => {
                    self.app.store().set_flow_state(*row, "undone")?;
                    back += 1;
                }
                Err(why) => failed.push(json!([file_name(&e.to), why.message])),
            }
        }
        self.app.bus.publish("flow.changed", None, Value::Null);
        Ok(json!({ "restored": back, "failed": failed }))
    }

    pub fn find_duplicates(&self, folders: &[PathBuf]) -> AppResult<Value> {
        let groups = duplicates(folders, &|| !self.active())?;
        self.state().groups = groups.iter().map(|g| g.files.clone()).collect();
        Ok(json!(groups
            .iter()
            .map(|g| json!({ "size": g.size, "files": g.files.iter().map(|p| json!({ "path": p, "name": file_name(p),
                "folder": p.parent().map(file_name) })).collect::<Vec<_>>() }))
            .collect::<Vec<_>>()))
    }

    /// Only files just shown as equal, still equal now, and always leaving one of each.
    pub fn trash_duplicates(&self, files: &BTreeSet<PathBuf>) -> AppResult<Value> {
        let groups = self.state().groups.clone();
        if files.iter().any(|f| !groups.iter().any(|g| g.contains(f))) {
            return Err(AppError::new(
                ErrorCode::SecurityDenied,
                "파일 목록이 바뀌었습니다. 중복 파일을 다시 찾으세요.",
            ));
        }
        if groups.iter().any(|g| g.iter().all(|f| files.contains(f))) {
            return Err(AppError::invalid("중복 파일 중 하나는 남겨 두어야 합니다."));
        }
        let folders: BTreeSet<PathBuf> =
            groups.iter().flatten().filter_map(|f| f.parent().map(Path::to_owned)).collect();
        let folders: Vec<PathBuf> = folders.into_iter().collect();
        let now = duplicates(&folders, &|| false)?;
        let (mut done, mut failed) = (0, Vec::new());
        for f in files {
            // Its group must still hold another file that stays.
            // Looked at once more right before, as large files take a while to compare.
            let same = |p: &PathBuf, sha: &str| ol_flow::digest(p).is_ok_and(|d| d == sha);
            let safe = now.iter().any(|g| {
                g.files.contains(f)
                    && g.files.iter().any(|x| !files.contains(x) && same(x, &g.sha256))
                    && same(f, &g.sha256)
            });
            let r = if safe {
                self.app.platform.trash(f)
            } else {
                Err(AppError::new(ErrorCode::Conflict, "그사이 파일이 바뀌었습니다."))
            };
            match r {
                Ok(()) => done += 1,
                Err(e) => failed.push(json!([file_name(f), e.message])),
            }
        }
        self.state().groups.clear();
        Ok(json!({ "trashed": done, "failed": failed }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn renames(template: &str) -> Rule {
        Rule {
            id: "r".into(),
            name: "r".into(),
            folder: "/x".into(),
            on: true,
            conditions: vec![Condition::Extension(vec!["pdf".into()])],
            action: Action::Rename { template: template.into() },
        }
    }
    #[test]
    fn a_renaming_rule_stops_after_one_pass() {
        let r = renames("{date} {name}.{ext}");
        assert!(!settled(&r, Path::new("/x/보고서.pdf")));
        assert!(settled(&r, Path::new("/x/2026-12-25 보고서.pdf")));
        let r = renames("영수증-{name}.{ext}");
        assert!(settled(&r, Path::new("/x/영수증-1.pdf")) && !settled(&r, Path::new("/x/1.pdf")));
        assert!(settled(&renames("{date}_{n}.{ext}"), Path::new("/x/2026-01-02_3.pdf")));
    }
    #[test]
    fn a_copying_rule_does_not_copy_twice() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let file = a.join("x.txt");
        std::fs::write(&file, "one").unwrap();
        let r = Rule { action: Action::CopyTo { folder: b.clone() }, folder: a, ..renames("{name}") };
        assert!(!settled(&r, &file));
        std::fs::write(b.join("x.txt"), "one").unwrap();
        assert!(settled(&r, &file));
        std::fs::write(&file, "one, changed").unwrap();
        assert!(!settled(&r, &file));
    }
    #[test]
    fn names_from_the_first_line() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.md");
        std::fs::write(&p, "\n# 회의록: {초안}/2차\n본문").unwrap();
        assert!(proposal(&p).unwrap().ends_with(" 회의록 초안2차.md"));
        assert!(proposal(&d.path().join("b.png")).is_none());
    }
}
