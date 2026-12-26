//! Carries out the user's workflows: through the ordinary commands, one step after the other, with a record of each.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::window::Preset;
use ol_core::{now_rfc3339, parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_flow::watch::Watcher;
use ol_operator::words::{self, Names};
use ol_operator::{
    check, check_script, choices, habit, in_hours, reach, sandbox_profile, until_due, Node, Script, Trigger, Work,
    Workflow, ACTIONS, SCHEMA,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
impl Operator {
    pub fn ignore_outputs(&self, steps: &[ol_flow::Step]) {
        let paths: Vec<_> = steps.iter().flat_map(|s| [s.from.clone(), s.to.clone()]).collect();
        for w in &self.state().watchers {
            w.ignore(&paths)
        }
    }
}
fn check_stop(stop: &AtomicBool) -> AppResult<()> {
    if stop.load(Ordering::SeqCst) {
        return Err(AppError::new(ErrorCode::Cancelled, "실행을 중지했습니다."));
    }
    Ok(())
}
fn local_get(url: &str, approve: &dyn Fn(&[String]) -> AppResult<()>) -> AppResult<String> {
    use std::io::{BufRead, Write};
    let (port, path) = ol_operator::endpoint(url)
        .ok_or_else(|| AppError::invalid("이 컴퓨터의 주소(127.0.0.1)만 사용할 수 있습니다."))?;
    approve(&[url.to_owned(), "이 컴퓨터 안으로만 보내며, 로그인 정보는 보내지 않습니다.".into()])?;
    let fail = |_: std::io::Error| AppError::internal("이 주소에서 응답이 없습니다.");
    let timeout = Duration::from_secs(3);
    let mut stream = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), timeout).map_err(fail)?;
    stream.set_read_timeout(Some(timeout)).map_err(fail)?;
    stream.set_write_timeout(Some(timeout)).map_err(fail)?;
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").map_err(fail)?;
    let mut line = String::new();
    std::io::BufReader::new(stream.take(512)).read_line(&mut line).map_err(fail)?;
    let mut words = line.split_whitespace();
    let code = words
        .next()
        .filter(|s| matches!(*s, "HTTP/1.0" | "HTTP/1.1"))
        .and_then(|_| words.next()?.parse::<u16>().ok())
        .ok_or_else(|| AppError::invalid("이 주소의 응답을 읽을 수 없습니다."))?;
    if !(200..300).contains(&code) {
        return Err(AppError::internal(format!("요청이 거부되었습니다({code}).")));
    }
    Ok("응답을 받았습니다.".into())
}
/// Things a person does that a workflow could do as well, in words. Everything else the app does on its own, such as
/// saving a note, is no habit and never shown.
const DEEDS: &[(&str, &str)] = &[
    ("apps.launch", "앱 열기"),
    ("window.snap", "창 배치"),
    ("window.restore", "창을 원래 위치로"),
    ("layout.restore", "창 배치 열기"),
    ("projects.restore", "프로젝트 열기"),
    ("timer.start", "타이머 시작"),
    ("ambient.toggle", "음악 배경화면 켜기/끄기"),
    ("media.control", "음악 재생 조절"),
    ("files.enqueue", "파일 변환"),
    ("flow.run", "폴더 자동 정리"),
    ("over.toggle", "Slide Over 보기/가리기"),
];

/// Pairs that were done one right after the other at least four times, the most frequent first.
fn patterns(commands: &[String]) -> Vec<(String, String, usize)> {
    let word = |c: &String| DEEDS.iter().find(|(id, _)| id == c).map(|(_, w)| *w);
    let done: Vec<&str> = commands.iter().filter_map(word).collect();
    let mut counts: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for pair in done.windows(2).filter(|p| p[0] != p[1]) {
        *counts.entry((pair[0], pair[1])).or_insert(0) += 1;
    }
    let mut hits: Vec<_> = counts.into_iter().filter(|(_, n)| *n >= 4).collect();
    hits.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    hits.into_iter().take(2).map(|((a, b), n)| (a.to_owned(), b.to_owned(), n)).collect()
}
#[test]
fn only_what_people_do_becomes_a_suggestion() {
    let day = ["apps.launch", "items.put", "shelf.icon", "timer.start", "window.snap", "window.snap"];
    let all: Vec<String> = std::iter::repeat_n(day, 4).flatten().map(String::from).collect();
    let v = patterns(&all);
    // Noise between two deeds does not hide them, and doing the same thing twice is no pair.
    assert_eq!(v[0], ("앱 열기".into(), "타이머 시작".into(), 4));
    assert!(v.iter().all(|(a, b, _)| a != b));
    assert!(patterns(&all[..12]).is_empty());
}
const KIND: &str = "workflow";
const SCRIPTS: &str = "operator_scripts";
const REFUSED: &str = "operator_refused";
/// The same workflow does not start again by itself within this time.
const REST: Duration = Duration::from_secs(30);
const OUTPUT: u64 = 64 * 1024;
const KEPT_RUNS: usize = 30;

#[derive(Default)]
struct State {
    /// Switch that stops a run, by workflow.
    running: BTreeMap<String, Arc<AtomicBool>>,
    last: BTreeMap<String, Instant>,
    watchers: Vec<Watcher>,
    keys: Vec<Shortcut>,
    preview: Option<(u64, Workflow, BTreeMap<String, Value>)>,
    runs: Vec<Value>,
}

pub struct Operator {
    app: Arc<App>,
    handle: AppHandle,
    state: Mutex<State>,
    turn: AtomicU64,
    next: AtomicU64,
}

/// Local day number, weekday from Monday and second of the day.
fn local_now(app: &App) -> (i64, usize, u32) {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let local = at + i64::from(app.platform.local_offset(at)) * 60;
    let day = local.div_euclid(86_400);
    (day, (day + 3).rem_euclid(7) as usize, local.rem_euclid(86_400) as u32)
}

fn sha256(path: &Path) -> AppResult<String> {
    ol_flow::digest(path)
}

#[cfg(unix)]
fn end_group(id: u32) {
    if let Ok(id) = i32::try_from(id) {
        // SAFETY: plain call; the group was made for this program and has its number.
        unsafe { libc::killpg(id, libc::SIGKILL) };
    }
}
#[cfg(not(unix))]
fn end_group(_: u32) {}

enum Undo {
    Command(&'static str, Value),
}

impl Operator {
    pub fn new(handle: &AppHandle, app: &Arc<App>) -> Self {
        Self {
            app: app.clone(),
            handle: handle.clone(),
            state: Mutex::default(),
            turn: AtomicU64::new(0),
            next: AtomicU64::new(1),
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn active(&self) -> bool {
        self.app.is_enabled(ModuleId::Operator) && !self.app.is_paused()
    }
    fn all(&self) -> AppResult<Vec<Workflow>> {
        Ok(self.app.store().items(KIND, false)?.iter().filter_map(|r| serde_json::from_str(&r.body).ok()).collect())
    }
    fn one(&self, id: &str) -> AppResult<Workflow> {
        self.all()?
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "자동 실행을 찾을 수 없습니다."))
    }
    fn keep(&self, w: &Workflow) -> AppResult<()> {
        let body = serde_json::to_string(w).map_err(|_| AppError::internal("자동 실행을 저장하지 못했습니다."))?;
        self.app.store().put_item(&w.id, KIND, &body)
    }
    fn scripts(&self) -> Vec<Script> {
        self.app.store().setting(SCRIPTS).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn keep_scripts(&self, all: &[Script]) -> AppResult<()> {
        let text =
            serde_json::to_string(all).map_err(|_| AppError::internal("프로그램 목록을 저장하지 못했습니다."))?;
        self.app.store().set_setting(SCRIPTS, &text)
    }

    /// Names for what the steps know by identifier only.
    fn names<'a>(&self, apps: impl IntoIterator<Item = &'a str>) -> Names {
        let apps: BTreeSet<&str> = apps.into_iter().collect();
        // Looking for the installed apps takes a moment, so it is left out when no step is about one.
        let installed = if apps.is_empty() { Vec::new() } else { self.app.platform.list_apps().unwrap_or_default() };
        let bodies = |kind: &str| -> Vec<String> {
            self.app.store().items(kind, false).unwrap_or_default().into_iter().map(|r| r.body).collect()
        };
        let projects = bodies("project");
        let rules = bodies("flow_rule");
        Names {
            apps: installed.into_iter().filter(|a| apps.contains(a.id.as_str())).map(|a| (a.id, a.name)).collect(),
            projects: projects
                .iter()
                .filter_map(|b| serde_json::from_str::<ol_context::Project>(b).ok())
                .map(|p| (p.id, p.name))
                .collect(),
            rules: rules
                .iter()
                .filter_map(|b| serde_json::from_str::<ol_flow::Rule>(b).ok())
                .map(|r| (r.id, (r.name, does(&r.action).to_owned())))
                .collect(),
            programs: self.scripts().into_iter().map(|s| (s.id, s.name)).collect(),
            mac: self.app.platform.os_name() == "macOS",
        }
    }
    fn words(&self, w: &Work) -> String {
        words::step(w, &self.names(words::app_of(w)))
    }

    fn command(&self, name: &str, args: Value) -> AppResult<Value> {
        let id = format!("workflow-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let raw = json!({ "schemaVersion": 1, "requestId": id, "command": name, "args": args, "source": "workflow" });
        self.handle.state::<Router>().dispatch(raw).result
    }

    /// Every action ends in a command the user could have given; there is no other way out of a workflow. What it says
    /// afterwards is only what the words of the step do not tell already.
    fn act(&self, w: &Work, expected: Option<&Value>, stop: &AtomicBool) -> AppResult<(String, Option<Undo>)> {
        let unlisted = || AppError::new(ErrorCode::SecurityDenied, "허용되지 않은 작업입니다.");
        let Work::Do { action, args } = w else { return Err(unlisted()) };
        let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let number = |k: &str| args.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let plain = |r: AppResult<Value>| r.map(|_| (String::new(), None));
        match action.as_str() {
            "app.open" => {
                let r = self.command("apps.launch", json!({ "id": text("app") }))?;
                // Some apps are opened only after a question of their own.
                let said = if r["asked"] == true { "확인 화면에 답하면 열립니다." } else { "" };
                Ok((said.into(), None))
            }
            "app.float" => plain(self.command("over.open_app", json!({ "id": text("app") }))),
            "window.restore" => plain(self.command("window.restore", json!({"id":null}))),
            "os.shortcut" => match text("key").as_str() {
                "play_pause" => plain(self.command("media.control", json!({"action":"play_pause"}))),
                k @ ("previous" | "next") => plain(self.command("desktop.step", json!({"direction":k}))),
                _ => Err(AppError::invalid("허용하지 않은 단축키입니다.")),
            },
            "window.place" => {
                let preset: Preset = parse_args(json!(text("place")))?;
                self.command("window.snap", json!({ "id": null, "preset": preset }))?;
                Ok((String::new(), Some(Undo::Command("window.restore", json!({ "id": null })))))
            }
            "desktop.step" => plain(self.command("desktop.step", json!({ "direction": text("direction") }))),
            "volume.set" => {
                let before = self.app.platform.audio()?.level;
                self.command("control.set", json!({ "target": "volume", "level": number("percent") / 100.0 }))?;
                let back = before.map(|l| Undo::Command("control.set", json!({ "target": "volume", "level": l })));
                Ok((String::new(), back))
            }
            "timer.start" => {
                let plan = json!({ "kind": "countdown", "seconds": number("minutes") * 60.0 });
                plain(self.command("timer.start", json!({ "plan": plan })))
            }
            "media.control" => plain(self.command("media.control", json!({ "action": text("player") }))),
            "note.add" => plain(
                self.command("items.put", json!({ "kind": "note", "id": null, "body": { "text": text("text") } })),
            ),
            "check.add" => {
                let body = json!({ "title": text("text"), "done": false });
                plain(self.command("items.put", json!({ "kind": "check", "id": null, "body": body })))
            }
            "project.open" => {
                let steps = self.command("projects.plan", json!({ "id": text("project") }))?;
                let ready = |s: &&Value| matches!(s["state"].as_str(), Some("ready" | "open"));
                let chosen: Vec<&Value> =
                    steps["steps"].as_array().into_iter().flatten().filter(ready).map(|s| &s["index"]).collect();
                let args = json!({ "id": text("project"), "chosen": chosen, "windows": true });
                self.command("projects.restore", args)?;
                Ok((String::new(), Some(Undo::Command("projects.undo_places", json!({})))))
            }
            "files.tidy" => {
                let id = text("rule");
                let steps = self.command("flow.preview", json!({ "id": id }))?;
                if expected.is_some_and(|v| *v != steps) {
                    return Err(AppError::new(ErrorCode::Conflict, "확인한 뒤 파일이 바뀌었습니다. 다시 확인하세요."));
                }
                let good = || steps.as_array().into_iter().flatten().filter(|s| s["problem"].is_null());
                let files: Vec<&Value> = good().map(|s| &s["from"]).collect();
                if files.is_empty() {
                    return Ok((NO_FILES.into(), None));
                }
                if files.len() > 50 {
                    return Err(AppError::new(
                        ErrorCode::Conflict,
                        "파일이 50개가 넘어 중지했습니다. 폴더 자동 정리에서 확인하세요.",
                    ));
                }
                // The button says what the rule does, be it 옮기기 or 바꾸기.
                let what = self.words(w);
                let yes = what.rsplit(' ').next().unwrap_or(&what);
                self.approve(&what, &moves(good()), yes, stop)?;
                let r = self.command("flow.run", json!({"id":id,"files":files,"expected":steps}))?;
                tidy_result(r)
            }
            "http.get" => {
                let ask = |lines: &[String]| self.approve(&self.words(w), lines, "이번만 보내기", stop);
                local_get(&text("url"), &ask).map(|said| (said, None))
            }
            "link.open" => {
                self.approve(&self.words(w), &[text("link")], "열기", stop)?;
                self.app.platform.open_url(&text("link"))?;
                Ok((String::new(), None))
            }
            _ => Err(unlisted()),
        }
    }

    /// Asks in the app's window, with the words of the step as the question. Nothing happens without a yes to this very
    /// list.
    fn approve(&self, what: &str, lines: &[String], yes: &str, stop: &AtomicBool) -> AppResult<()> {
        check_stop(stop)?;
        crate::ask::confirm(&self.handle, &words::question(what), lines, yes, &|| stop.load(Ordering::SeqCst))?;
        check_stop(stop)
    }

    /// Runs an approved program in the system's sandbox: empty environment, no shell, one writable folder at most.
    fn run_script(&self, w: &Work, id: &str, stop: &AtomicBool) -> AppResult<String> {
        let s = self.scripts().into_iter().find(|s| s.id == id);
        let s = s.ok_or_else(|| AppError::new(ErrorCode::NotFound, "허용한 프로그램 목록에 없습니다."))?;
        check_script(&s)?;
        let mut lines = vec![s.path.display().to_string()];
        if !s.args.is_empty() {
            lines.push(format!("실행 옵션: {}", s.args.join(" ")));
        }
        lines.push(match &s.folder {
            Some(f) => format!("읽고 쓸 수 있는 폴더: {}", f.display()),
            None => "파일을 읽거나 쓸 수 없습니다.".into(),
        });
        lines.push(
            if s.network {
                "인터넷을 사용할 수 있습니다."
            } else {
                "인터넷을 사용할 수 없습니다."
            }
            .into(),
        );
        self.approve(&self.words(w), &lines, "이번만 실행", stop)?;
        let changed =
            || AppError::new(ErrorCode::SecurityDenied, "허용한 뒤 프로그램이 바뀌었습니다. 다시 확인하고 허용하세요.");
        if !cfg!(target_os = "macos") {
            return Err(AppError::unsupported("이 컴퓨터에서는 아직 프로그램을 안전하게 실행할 수 없습니다."));
        }
        // What runs is a copy in a folder only this user can open, checked after it was made. The original may change at
        // any moment; the copy is what the user agreed to.
        let failed = |_| AppError::internal("프로그램을 준비하지 못했습니다.");
        let room = tempfile::Builder::new().prefix("operating-layer-run-").tempdir().map_err(failed)?;
        let copy = room.path().canonicalize().map_err(failed)?.join("program");
        std::fs::copy(&s.path, &copy).map_err(failed)?;
        if sha256(&copy)? != s.sha256 {
            return Err(changed());
        }
        // The folder must still be the very place that was shown, not a link put there since.
        if let Some(f) = &s.folder {
            if !f.is_dir() || f.canonicalize().ok().as_ref() != Some(f) {
                return Err(AppError::new(
                    ErrorCode::SecurityDenied,
                    "허용한 폴더를 찾을 수 없습니다. 프로그램을 다시 허용하세요.",
                ));
            }
        }
        let profile = sandbox_profile(&Script { path: copy.clone(), ..s.clone() })?;
        let place = s.folder.clone().unwrap_or_else(|| PathBuf::from("/"));
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .arg("-p")
            .arg(profile)
            .arg(&copy)
            .args(&s.args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LANG", "ko_KR.UTF-8")
            .current_dir(place)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // A group of its own, so that whatever it starts ends with it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|_| AppError::internal("프로그램을 시작하지 못했습니다."))?;
        let group = child.id();
        let (tell, heard) = std::sync::mpsc::channel();
        if let Some(mut o) = child.stdout.take() {
            std::thread::spawn(move || {
                let mut text = Vec::new();
                let _ = o.by_ref().take(OUTPUT).read_to_end(&mut text);
                let _ = tell.send(text);
                // Drained, or the program would wait for ever with a full pipe.
                let _ = std::io::copy(&mut o, &mut std::io::sink());
            });
        }
        let until = Instant::now() + Duration::from_secs(u64::from(s.seconds));
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Ok(None) if Instant::now() < until && !stop.load(Ordering::SeqCst) => {
                    std::thread::sleep(Duration::from_millis(40))
                }
                _ => {
                    let why = if stop.load(Ordering::SeqCst) { ErrorCode::Cancelled } else { ErrorCode::Timeout };
                    break Err(AppError::new(why, "프로그램이 끝나기 전에 중지했습니다."));
                }
            }
        };
        end_group(group);
        let _ = child.kill();
        let _ = child.wait();
        let status = status?;
        // Something that left the group may still hold the pipe; it is not waited for.
        let text = heard.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
        if !status.success() {
            return Err(AppError::internal(format!("프로그램이 오류로 끝났습니다({}).", status.code().unwrap_or(-1))));
        }
        let first: String =
            String::from_utf8_lossy(&text).lines().next().unwrap_or_default().chars().take(200).collect();
        // The record of runs is no place for personal data.
        let rules = ol_bureau::pii::Rules { kinds: crate::ai::everything(), words: Vec::new() };
        Ok(ol_bureau::pii::mask(&first, &rules.find(&first)))
    }

    /// Everything recognisable as personal data is taken out first, and the answer only becomes a note.
    fn ask_ai(&self, w: &Work, instruction: &str, file: &Path, outside: bool, stop: &AtomicBool) -> AppResult<()> {
        let ai = self.handle.state::<Arc<crate::ai::Ai>>();
        if ai.provider() == crate::ai::Provider::Claude && !outside {
            return Err(AppError::new(ErrorCode::SecurityDenied, "인터넷으로 보내기가 허용되지 않은 단계입니다."));
        }
        let ready = ai.prepare(instruction, &crate::ai::Ai::text_of(file)?, &[])?;
        if let Some(lines) = ai_preview(&ready, outside)? {
            self.approve(&self.words(w), &lines, "보내기", stop)?;
        }
        check_stop(stop)?;
        let answer = ai.send(ready["ticket"].as_u64().unwrap_or(0))?;
        let name = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let text: String = format!("AI가 쓴 글 · {name}\n{}", answer.text).chars().take(5000).collect();
        self.command("items.put", json!({ "kind": "note", "id": null, "body": { "text": text } })).map(drop)
    }

    fn holds(&self, w: &Work) -> bool {
        let (_, weekday, second) = local_now(&self.app);
        match w {
            Work::IfTime { from, to } => in_hours(*from, *to, (second / 60) as u16),
            Work::IfWeekday { weekdays } => weekdays.get(weekday).copied().unwrap_or(false),
            Work::IfApp { id, running } => {
                let there = self.app.platform.list_apps().is_ok_and(|l| l.iter().any(|a| a.id == *id && a.running));
                there == *running
            }
            _ => true,
        }
    }

    /// Runs all steps. A step whose forerunner failed or did not apply is left out; the others go on.
    pub fn run(&self, id: &str, by: &str) -> AppResult<Value> {
        self.run_plan(id, by, None)
    }
    fn run_plan(&self, id: &str, by: &str, ticket: Option<u64>) -> AppResult<Value> {
        let w = self.one(id)?;
        let pinned = if let Some(ticket) = ticket {
            let (_, _, files) =
                self.state().preview.take_if(|(key, plan, _)| *key == ticket && *plan == w).ok_or_else(|| {
                    AppError::new(ErrorCode::Conflict, "시간이 지나 실행할 수 없습니다. 다시 확인하세요.")
                })?;
            files
        } else {
            BTreeMap::new()
        };
        let order = check(&w)?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.state();
            if s.running.contains_key(id) {
                return Err(AppError::new(ErrorCode::Conflict, "이미 실행 중입니다."));
            }
            s.running.insert(id.to_owned(), stop.clone());
            s.last.insert(id.to_owned(), Instant::now());
        }
        self.app.bus.publish("workflow.changed", None, json!({ "id": id, "running": true }));
        let mut good: BTreeSet<&str> = BTreeSet::new();
        let mut done = Vec::new();
        let mut undo = Vec::new();
        for i in order {
            let Some(n) = w.nodes.get(i) else { continue };
            let t = Instant::now();
            let (outcome, said) = if stop.load(Ordering::SeqCst) || !self.active() {
                ("cancelled", String::new())
            } else if !n.after.iter().all(|a| good.contains(a.as_str())) {
                ("skipped", String::new())
            } else {
                match self.step(n, &stop, pinned.get(&n.id)) {
                    Ok(Some((said, back))) => {
                        undo.extend(back);
                        good.insert(&n.id);
                        ("done", said)
                    }
                    Ok(None) => ("not_now", String::new()),
                    Err(e) if e.code == ErrorCode::Cancelled => ("cancelled", String::new()),
                    Err(e) => {
                        if let Some(p) =
                            e.partial.filter(|p| p["batch"].is_i64() && p["done"].as_u64().unwrap_or_default() > 0)
                        {
                            undo.push(Undo::Command("flow.undo", json!({"batch":p["batch"]})));
                        }
                        ("failed", e.message)
                    }
                }
            };
            done.push((n, outcome, said, t.elapsed().as_millis()));
        }
        // Names are looked up when everything is done, so that nobody waits for them.
        let names = self.names(words::apps(&w));
        let steps: Vec<Value> = done
            .into_iter()
            .map(|(n, outcome, said, ms)| {
                json!({ "id": n.id, "words": words::step(&n.work, &names), "outcome": outcome, "said": said, "ms": ms })
            })
            .collect();
        let failed = steps.iter().filter(|s| s["outcome"] == "failed").count();
        let run = json!({ "workflow": id, "name": w.name, "at": now_rfc3339(), "by": by, "steps": steps, "failed": failed,
                          "undo": undo.len(), "run": self.next.fetch_add(1, Ordering::Relaxed) });
        {
            let mut s = self.state();
            s.running.remove(id);
            // How to take it back is kept in memory only, next to the record.
            let mut kept = run.clone();
            kept["back"] = json!(undo.iter().rev().map(|Undo::Command(c, a)| json!([c, a])).collect::<Vec<_>>());
            s.runs.insert(0, kept);
            s.runs.truncate(KEPT_RUNS);
        }
        if by == "user" {
            self.remember_start(id);
        }
        self.app.bus.publish("workflow.ran", None, json!({ "id": id, "name": w.name, "failed": failed, "by": by }));
        Ok(run)
    }

    fn step(&self, n: &Node, stop: &AtomicBool, expected: Option<&Value>) -> AppResult<Option<(String, Option<Undo>)>> {
        match &n.work {
            w @ Work::Do { .. } => self.act(w, expected, stop).map(Some),
            w @ Work::Script { id } => self.run_script(w, id, stop).map(|s| Some((s, None))),
            w @ Work::Ai { instruction, file, outside } => {
                self.ask_ai(w, instruction, file, *outside, stop).map(|()| Some((String::new(), None)))
            }
            Work::Wait { seconds } => {
                let until = Instant::now() + Duration::from_secs(u64::from(*seconds));
                while Instant::now() < until && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if stop.load(Ordering::SeqCst) {
                    return Err(AppError::new(ErrorCode::Cancelled, "중지했습니다."));
                }
                Ok(Some((String::new(), None)))
            }
            w => Ok(self.holds(w).then(|| (String::new(), None))),
        }
    }

    /// Started by an event or the clock. Quiet when it has just run or is still at it.
    fn start_alone(&self, id: &str, by: &str) {
        if !self.active() {
            return;
        }
        let rested = self.state().last.get(id).is_none_or(|t| t.elapsed() > REST);
        if rested {
            if let Err(e) = self.run(id, by) {
                eprintln!("workflow failed: {}", e.code.as_str());
            }
        }
    }

    fn remember_start(&self, id: &str) {
        let (day, _, second) = local_now(&self.app);
        let mut all = self.starts();
        let list = all.entry(id.to_owned()).or_default();
        list.push((day, (second / 60) as u16));
        let extra = list.len().saturating_sub(20);
        list.drain(..extra);
        let _ = self.app.store().set_setting("operator_starts", &json!(all).to_string());
    }
    fn starts(&self) -> BTreeMap<String, Vec<(i64, u16)>> {
        self.app
            .store()
            .setting("operator_starts")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Workflows waiting for something that has just happened.
    fn happened(self: &Arc<Self>, matches: impl Fn(&Trigger) -> bool, by: &'static str) {
        if !self.active() {
            return;
        }
        for w in self.all().unwrap_or_default().into_iter().filter(|w| w.on && matches(&w.trigger)) {
            let me = self.clone();
            std::thread::spawn(move || me.start_alone(&w.id, by));
        }
    }
}

fn me(app: &AppHandle) -> Arc<Operator> {
    app.state::<Arc<Operator>>().inner().clone()
}

pub fn front_changed(app: &AppHandle, pid: i32) {
    let o = me(app);
    if o.active() {
        if let Some(id) = o.app.platform.app_of(&[pid]) {
            o.happened(|t| matches!(t, Trigger::App { id: x } if *x == id), "app");
        }
    }
}

pub fn listen(handle: &AppHandle, app: &Arc<App>) {
    let h = handle.clone();
    app.bus.subscribe(move |e| {
        let timer = e.kind == "timer.changed" && e.payload["phase"] == "complete";
        let waits = |s: &Value| s["status"].as_str().is_some_and(|x| x.starts_with("waiting")) && s["stale"] == false;
        let agent = e.kind == "agent.changed" && e.payload.as_array().is_some_and(|l| l.iter().any(waits));
        if timer || agent {
            let h = h.clone();
            // Events are delivered under a lock; a workflow must not run inside it.
            std::thread::spawn(move || {
                me(&h).happened(
                    |t| if timer { *t == Trigger::TimerDone } else { *t == Trigger::AgentWaiting },
                    if timer { "timer" } else { "agent" },
                );
            });
        }
    });
}

/// Sets up the clock and the folders for the workflows that are on.
pub fn refresh(app: &AppHandle) {
    let o = me(app);
    let turn = o.turn.fetch_add(1, Ordering::SeqCst) + 1;
    let keys = std::mem::take(&mut o.state().keys);
    for key in keys {
        let _ = app.global_shortcut().unregister(key);
    }
    let old = std::mem::take(&mut o.state().watchers);
    drop(old);
    if !o.active() {
        o.state().running.values().for_each(|s| s.store(true, Ordering::SeqCst));
        return;
    }
    let on: Vec<Workflow> = o.all().unwrap_or_default().into_iter().filter(|w| w.on).collect();
    let mut watchers = Vec::new();
    for w in &on {
        if let Trigger::Hotkey { keys } = &w.trigger {
            let Ok(key) = crate::hotkeys::parse(keys) else { continue };
            let id = w.id.clone();
            if !app.global_shortcut().is_registered(key)
                && app
                    .global_shortcut()
                    .on_shortcut(key, move |h, _, event| {
                        if event.state == ShortcutState::Pressed {
                            let x = me(h);
                            let id = id.clone();
                            std::thread::spawn(move || {
                                if x.turn.load(Ordering::SeqCst) == turn && x.active() {
                                    let _ = x.run(&id, "hotkey");
                                }
                            });
                        }
                    })
                    .is_ok()
            {
                o.state().keys.push(key);
            }
        }
        if let Trigger::Folder { folder } = &w.trigger {
            let (x, id) = (o.clone(), w.id.clone());
            let started = Watcher::start(folder, move || {
                let (x, id) = (x.clone(), id.clone());
                std::thread::spawn(move || x.start_alone(&id, "folder"));
            });
            watchers.extend(started.ok());
        }
    }
    o.state().watchers = watchers;
    let daily: Vec<(String, u8, u8, [bool; 7])> = on
        .into_iter()
        .filter_map(|w| {
            if let Trigger::Daily { hour, minute, weekdays } = w.trigger {
                Some((w.id, hour, minute, weekdays))
            } else {
                None
            }
        })
        .collect();
    if daily.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        while o.turn.load(Ordering::SeqCst) == turn {
            let (_, weekday, second) = local_now(&o.app);
            let due: Vec<(String, u32)> = daily
                .iter()
                .filter_map(|(id, h, m, w)| Some((id.clone(), until_due(*h, *m, w, weekday, second)?)))
                .collect();
            let Some(soonest) = due.iter().map(|d| d.1).min() else { return };
            // Looks again every minute at most, so that sleep and a changed clock do not carry it past the moment.
            if soonest > 60 {
                std::thread::sleep(Duration::from_secs(u64::from((soonest - 30).min(60))));
                continue;
            }
            std::thread::sleep(Duration::from_secs(u64::from(soonest)));
            if o.turn.load(Ordering::SeqCst) != turn {
                return;
            }
            for (id, _) in due.into_iter().filter(|d| d.1 == soonest) {
                let x = o.clone();
                std::thread::spawn(move || x.start_alone(&id, "clock"));
            }
            std::thread::sleep(Duration::from_millis(1200));
        }
    });
}

fn retry_id(runs: &[Value], run: u64) -> AppResult<String> {
    let row = runs.iter().find(|r| r["run"].as_u64() == Some(run) && r["failed"].as_u64().is_some_and(|n| n > 0));
    row.and_then(|r| r["workflow"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| AppError::invalid("다시 실행할 기록이 없습니다."))
}
#[test]
fn only_retry_failure() {
    let rows = [json!({"run":4,"workflow":"first","failed":0}), json!({"run":5,"workflow":"other","failed":1})];
    assert!(retry_id(&rows, 4).is_err());
    assert!(retry_id(&rows, 6).is_err());
    assert_eq!(retry_id(&rows, 5).ok().as_deref(), Some("other"));
}
fn tidy_result(r: Value) -> AppResult<(String, Option<Undo>)> {
    let failed = r["failed"].as_array().map_or(0, Vec::len);
    if failed > 0 || r["skipped"] != 0 {
        let mut e = AppError::new(
            ErrorCode::Conflict,
            format!("{}개 완료 · {failed}개 실패 · {}개 건너뜀", r["done"], r["skipped"]),
        );
        e.partial = Some(r);
        return Err(e);
    }
    let undo = Undo::Command("flow.undo", json!({ "batch": r["batch"] }));
    Ok((format!("파일 {}개", r["done"]), Some(undo)))
}
/// Lines a question has for a text; `ask` shows two hundred in all.
const ROOM: usize = 190;
/// All there is to know before a text leaves this computer: where it goes, the most it costs, what was taken out, the
/// order, and the text itself to its last line. `None` when it stays here.
fn ai_preview(ready: &Value, allowed: bool) -> AppResult<Option<Vec<String>>> {
    if ready["outside"] == false {
        return Ok(None);
    }
    if !allowed || ready["outside"] != true {
        return Err(AppError::invalid("인터넷으로 보내기가 허용되지 않은 단계입니다."));
    }
    let Some(cost) = ready["mostDollars"].as_f64() else {
        return Err(AppError::invalid("예상 비용을 확인할 수 없습니다."));
    };
    let (Some(to), Some(order), Some(text), Some(masked)) =
        (ready["to"].as_str(), ready["instruction"].as_str(), ready["text"].as_str(), ready["masked"].as_object())
    else {
        return Err(AppError::invalid("보낼 내용을 확인할 수 없습니다."));
    };
    let masked: Vec<String> = masked.iter().map(|(kind, n)| format!("{kind} {n}")).collect();
    let mut out = vec![
        // Rounded up, so that it never costs more than it says.
        format!("{to}에 인터넷으로 보냅니다. 요금은 최대 ${:.2}입니다.", (cost * 100.0).ceil() / 100.0),
        format!(
            "가린 개인정보: {}. 이름처럼 자동으로 찾지 못한 개인정보가 있는지 확인하세요.",
            if masked.is_empty() { "없음".into() } else { masked.join(", ") }
        ),
        format!("시킬 일: {order}"),
    ];
    // A long text gets several of its lines into one of the question, so that none of it goes unseen.
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    out.extend(lines.chunks(lines.len().div_ceil(ROOM).max(1)).map(|c| c.join("\n")));
    Ok(Some(out))
}
#[test]
fn external_preview() {
    let data = |text: &str, cost: f64| json!({"outside":true,"mostDollars":cost,"text":text,"to":"Claude","instruction":"요약 \"짧게\"","masked":{"전화번호":2,"이메일":1}});
    assert!(ai_preview(&data("x", 0.05), false).is_err());
    let lines = ai_preview(&data("첫 줄\n\n[전화번호]\t끝", 0.0312), true).unwrap().unwrap();
    assert_eq!(
        lines,
        [
            "Claude에 인터넷으로 보냅니다. 요금은 최대 $0.04입니다.",
            "가린 개인정보: 전화번호 2, 이메일 1. 이름처럼 자동으로 찾지 못한 개인정보가 있는지 확인하세요.",
            "시킬 일: 요약 \"짧게\"",
            "첫 줄",
            "[전화번호]\t끝"
        ]
    );
    // Nothing of a long text is left out.
    let long: Vec<String> = (0..1234).map(|n| format!("{n}번째 줄")).collect();
    let lines = ai_preview(&data(&long.join("\n"), 0.05), true).unwrap().unwrap();
    assert!(lines.len() <= 200 && lines[0].contains("$0.05"));
    assert_eq!(lines[3..].join("\n"), long.join("\n"));
    // What cannot be shown is not sent.
    assert!(ai_preview(&json!({"outside":true}), true).is_err());
    assert!(ai_preview(
        &json!({"outside":true,"mostDollars":0.05,"to":"Claude","instruction":"요약","masked":{}}),
        true
    )
    .is_err());
    assert!(matches!(ai_preview(&json!({"outside":false}), false), Ok(None)));
    assert!(check_stop(&AtomicBool::new(true)).is_err());
}
#[test]
fn partial_tidy_keeps_batch() {
    let failed = tidy_result(json!({"batch":12,"done":1,"failed":[["a","읽기 실패"]],"skipped":0}));
    assert!(matches!(failed,Err(e) if e.partial.as_ref().is_some_and(|v|v["batch"]==12)));
    assert!(tidy_result(json!({"batch":13,"done":0,"failed":[],"skipped":1})).is_err());
    assert!(tidy_result(json!({"batch":14,"done":1,"failed":[],"skipped":0})).is_ok());
}
const NO_FILES: &str = "조건에 맞는 파일이 없습니다.";
/// What a rule does to files, called what it was called when the rule was made.
fn does(a: &ol_flow::Action) -> &'static str {
    use ol_flow::Action::*;
    match a {
        MoveTo { .. } => "파일 옮기기",
        CopyTo { .. } => "파일 복사하기",
        Rename { .. } => "파일 이름 바꾸기",
        ConvertTo { .. } => "다른 형식의 사본 만들기",
        Archive => "TAR 파일로 보관하기",
        Tag { .. } => "태그 파일 만들기",
    }
}
/// A folder as seen from the user's own, or in full when it is not in there.
fn place(dir: &Path) -> String {
    let home = std::env::home_dir().and_then(|h| dir.strip_prefix(h).ok().map(Path::to_owned));
    home.filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| dir.to_owned()).display().to_string()
}
/// File by file what a rule would do: first from where to where, then every name and what becomes of it.
fn moves<'a>(steps: impl Iterator<Item = &'a Value>) -> Vec<String> {
    let dir = |s: &Value, k: &str| s[k].as_str().and_then(|p| Path::new(p).parent()).map(place).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut before = String::new();
    for s in steps {
        let (name, new) = (s["name"].as_str().unwrap_or_default(), s["to"].as_str().unwrap_or_default());
        if let Some(why) = s["problem"].as_str() {
            out.push(format!("{name}: {why}"));
            continue;
        }
        let (from, to) = (dir(s, "from"), dir(s, "destination"));
        let way = if from == to { from } else { format!("{from} → {to}") };
        if way != before {
            out.push(way.clone());
            before = way;
        }
        out.push(if name == new { name.to_owned() } else { format!("{name} → {new}") });
    }
    out
}
#[test]
fn files_by_name() {
    let step = |from: &str, to: &str, problem: Value| {
        let name = |p: &str| p.rsplit('/').next().map(str::to_owned);
        json!({"state":"[{\"size\":1}]","from":from,"destination":to,"name":name(from),"to":name(to),"folder":"x","problem":problem})
    };
    let moved = [
        step("/a/받은 것/영수증.pdf", "/b/영수증/영수증.pdf", Value::Null),
        step("/a/받은 것/둘.pdf", "/b/영수증/둘 (2).pdf", Value::Null),
        // Without a name that can be used, the plan ends at the folder.
        step("/a/받은 것/셋.pdf", "/b/영수증", json!("사용할 수 없는 이름입니다")),
        step("/a/받은 것/넷.pdf", "/b/영수증/넷.pdf", Value::Null),
    ];
    let want =
        ["/a/받은 것 → /b/영수증", "영수증.pdf", "둘.pdf → 둘 (2).pdf", "셋.pdf: 사용할 수 없는 이름입니다", "넷.pdf"];
    assert_eq!(moves(moved.iter()), want);
    let renamed = [step("/a/하나.pdf", "/a/2026 하나.pdf", Value::Null)];
    assert_eq!(moves(renamed.iter()), ["/a", "하나.pdf → 2026 하나.pdf"]);
    assert!(moves([].iter()).is_empty());
    if let Some(home) = std::env::home_dir() {
        assert_eq!(place(&home.join("받은 것")), "받은 것");
        assert_eq!(place(&home), home.display().to_string());
    }
}
/// What opens with a project, and what of it does not.
fn opens(plan: &Value) -> Vec<String> {
    let one = |s: &Value| {
        let name = s["label"].as_str().unwrap_or_default();
        match s["state"].as_str() {
            Some("ready") => name.to_owned(),
            Some("open") => format!("{name}: 이미 열림"),
            Some("needs_mapping") => format!("{name}: 위치 지정 필요"),
            _ => format!("{name}: 이 컴퓨터에 없음"),
        }
    };
    let mut out: Vec<String> = plan["steps"].as_array().into_iter().flatten().map(one).collect();
    if let Some(n) = plan["windows"].as_u64().filter(|n| *n > 0) {
        out.push(format!("창 {n}개를 저장한 위치로 옮기기"));
    }
    out
}
#[test]
fn projects_by_name() {
    let step = |label: &str, state: &str| json!({"index":0,"kind":"app","label":label,"state":state});
    let plan = json!({"steps":[step("메모","ready"),step("달력","open"),step("옛 앱","missing")],"windows":2});
    assert_eq!(opens(&plan), ["메모", "달력: 이미 열림", "옛 앱: 이 컴퓨터에 없음", "창 2개를 저장한 위치로 옮기기"]);
}
/// What a program may touch.
fn bounds(s: &Script) -> String {
    let folder = s.folder.as_deref().map_or("파일 접근 차단".into(), |f| format!("{} 폴더 사용", place(f)));
    format!("{folder} · 인터넷 {}", if s.network { "허용" } else { "차단" })
}
/// Whether a document leaves this computer when an AI reads it.
fn reader(p: crate::ai::Provider, outside: bool) -> &'static str {
    use crate::ai::Provider;
    match p {
        Provider::None => "연결된 AI가 없습니다. 설정의 AI에서 연결하세요.",
        Provider::Local => "이 컴퓨터 안에서만 처리합니다.",
        Provider::Claude if outside => "개인정보를 가리고 인터넷으로 보냅니다. 요금이 나옵니다.",
        Provider::Claude => "인터넷으로 보내기가 허용되지 않아 실행하지 않습니다.",
    }
}

/// A step for the page: its words, what there is to know about it right now, and whether a condition holds.
fn describe(o: &Operator, n: &Node, names: &Names, files: Option<&Value>) -> Value {
    let label = words::step(&n.work, names);
    let os = &o.app.platform;
    let lines = match &n.work {
        Work::Do { action, args } => {
            let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            match action.as_str() {
                "files.tidy" => {
                    let list = moves(files.and_then(Value::as_array).into_iter().flatten());
                    if list.is_empty() {
                        vec![NO_FILES.into()]
                    } else {
                        list
                    }
                }
                "volume.set" => match os.audio().ok().and_then(|a| a.level) {
                    Some(level) => vec![format!("현재 {:.0}%", level * 100.0)],
                    None => vec!["현재 음량을 알 수 없습니다".into()],
                },
                "window.place" | "window.restore" => vec![match os.foreground_window() {
                    Ok(Some(w)) => format!("현재 창: {}", w.app_name),
                    Ok(None) => "현재 열려 있는 창이 없습니다".into(),
                    Err(e) => e.message,
                }],
                "app.open" | "app.float" if o.holds(&Work::IfApp { id: text("app"), running: true }) => {
                    vec!["이미 열려 있습니다".into()]
                }
                "project.open" => match o.command("projects.plan", json!({ "id": text("project") })) {
                    Ok(plan) => opens(&plan),
                    Err(e) => vec![e.message],
                },
                "http.get" => vec![text("url")],
                "link.open" => vec![text("link")],
                // Something long is cut in the words, so the whole of it stands below.
                "note.add" | "check.add" if !label.contains(text("text").trim()) => vec![text("text")],
                _ => Vec::new(),
            }
        }
        Work::Script { id } => o.scripts().iter().find(|s| s.id == *id).map(bounds).into_iter().collect(),
        Work::Ai { instruction, outside, .. } => {
            let ai = o.handle.state::<Arc<crate::ai::Ai>>();
            vec![instruction.clone(), reader(ai.provider(), *outside).into()]
        }
        _ => Vec::new(),
    };
    let now = match &n.work {
        w @ (Work::IfTime { .. } | Work::IfWeekday { .. } | Work::IfApp { .. }) => Some(o.holds(w)),
        _ => None,
    };
    json!({ "id": n.id, "label": label, "lines": lines, "holdsNow": now })
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Operator), ..spec };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }
    let h = handle.clone();
    r.register(on(read("workflow.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let o = me(&h);
        let refused: BTreeSet<String> = o.app.store().setting(REFUSED)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let (starts, scripts) = (o.starts(), o.scripts());
        let running: Vec<String> = o.state().running.keys().cloned().collect();
        let all = o.all()?;
        let names = o.names(all.iter().flat_map(words::apps));
        let list: Vec<Value> = all
            .iter()
            .map(|w| {
                let usual = starts.get(&w.id).and_then(|s| habit(s)).filter(|_| w.trigger == Trigger::Manual && !refused.contains(&w.id));
                let steps: Vec<String> = w.nodes.iter().map(|n| words::step(&n.work, &names)).collect();
                json!({ "workflow": w, "when": words::when(&w.trigger, &names), "steps": steps, "reach": reach(w),
                        "running": running.contains(&w.id), "usualMinute": usual })
            })
            .collect();
        let runs: Vec<Value> = o
            .state()
            .runs
            .iter()
            .map(|r| {
                let mut r = r.clone();
                r.as_object_mut().map(|m| m.remove("back"));
                r
            })
            .collect();
        let scripts: Vec<Value> = scripts
            .iter()
            .map(|s| json!({ "id": s.id, "name": s.name, "args": s.args, "folder": s.folder, "network": s.network, "seconds": s.seconds,
                             "bounds": bounds(s), "valid": sha256(&s.path).is_ok_and(|x| x == s.sha256) }))
            .collect();
        // The lists behind the inputs that are picked from one, by the kind of the input.
        let mut lists = json!({});
        for (_, _, kind) in ACTIONS.iter().flat_map(|a| a.inputs).filter(|i| !choices(i.2).is_empty()) {
            if let Some(k) = json!(kind).as_str() {
                lists[k] = json!(choices(*kind));
            }
        }
        let events=o.app.store().ledger(500)?.into_iter().rev().map(|r|r.command).filter(|c|!c.ends_with(".list")&&!c.ends_with(".status")&&!c.ends_with(".search")).collect::<Vec<_>>();
        Ok(json!({"patterns":patterns(&events), "workflows": list, "runs": runs, "scripts": scripts, "actions": ACTIONS,
                  "choices": lists, "os": o.app.platform.os_name(), "schema": SCHEMA }))
    });
    // A changed workflow is off until the user has looked at it again.
    let h = handle.clone();
    r.register(on(write("workflow.save")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: Option<String>,
            name: String,
            trigger: Trigger,
            nodes: Vec<Node>,
        }
        let a: Args = parse_args(args).map_err(|_| AppError::invalid("입력하지 않은 항목이 있습니다."))?;
        let id = a.id.unwrap_or_else(|| format!("workflow-{}", ctx.request_id));
        let w = Workflow {
            schema: SCHEMA,
            id,
            name: a.name.trim().to_owned(),
            on: false,
            trigger: a.trigger,
            nodes: a.nodes,
        };
        check(&w)?;
        if let Trigger::Hotkey { keys } = &w.trigger {
            crate::hotkeys::parse(keys)?;
        }
        me(&h).keep(&w)?;
        refresh(&h);
        Ok(json!(w.id))
    });
    let h = handle.clone();
    r.register(on(write("workflow.delete")), move |_, args| {
        me(&h).app.store().set_item_deleted(&parse_args::<ById>(args)?.id, true)?;
        refresh(&h);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("workflow.enable")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            on: bool,
        }
        let a: Args = parse_args(args)?;
        let o = me(&h);
        let mut w = o.one(&a.id)?;
        check(&w)?;
        if let Trigger::Hotkey { keys } = &w.trigger {
            let key = crate::hotkeys::parse(keys)?;
            if a.on
                && o.all()?.iter().any(|other| {
                    other.on
                        && other.id != w.id
                        && matches!(&other.trigger,Trigger::Hotkey{keys} if crate::hotkeys::parse(keys).ok()==Some(key))
                })
            {
                return Err(AppError::invalid("다른 자동 실행에서 사용 중인 단축키입니다."));
            }
        }
        w.on = a.on;
        o.keep(&w)?;
        refresh(&h);
        if let Trigger::Hotkey { keys } = &w.trigger {
            if w.on && !o.state().keys.contains(&crate::hotkeys::parse(keys)?) {
                w.on = false;
                o.keep(&w)?;
                return Err(AppError::new(ErrorCode::Conflict, "사용할 수 없는 단축키입니다. 다른 키를 누르세요."));
            }
        }
        Ok(Value::Null)
    });
    // What would happen, without doing any of it.
    let h = handle.clone();
    r.register(on(read("workflow.preview")), move |_, args| {
        let o = me(&h);
        let w = o.one(&parse_args::<ById>(args)?.id)?;
        let order = check(&w)?;
        let mut files = BTreeMap::new();
        for n in &w.nodes {
            if let Work::Do { action, args } = &n.work {
                if action == "files.tidy" {
                    let list = o.command("flow.preview", json!({"id":args.get("rule")}))?;
                    if list.as_array().is_some_and(|v| v.len() > 50) {
                        return Err(AppError::invalid("파일이 50개를 넘습니다. 폴더 자동 정리에서 확인하세요."));
                    }
                    files.insert(n.id.clone(), list);
                }
            }
        }
        let names = o.names(words::apps(&w));
        let steps: Vec<_> =
            order.iter().filter_map(|i| w.nodes.get(*i)).map(|n| describe(&o, n, &names, files.get(&n.id))).collect();
        let ticket = o.next.fetch_add(1, Ordering::Relaxed);
        let result = json!({"ticket":ticket,"steps":steps,"reach":reach(&w)});
        o.state().preview = Some((ticket, w, files));
        Ok(result)
    });
    let h = handle.clone();
    r.register(CommandSpec { allowed_when_paused: false, ..on(write("workflow.run")) }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            ticket: Option<u64>,
        }
        let a: Args = parse_args(args)?;
        me(&h).run_plan(&a.id, "user", a.ticket)
    });
    let h = handle.clone();
    r.register(CommandSpec { allowed_when_paused: false, ..on(write("workflow.retry")) }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            run: u64,
        }
        let a: Args = parse_args(args)?;
        let o = me(&h);
        let id = retry_id(&o.state().runs, a.run)?;
        o.run(&id, "retry")
    });
    let h = handle.clone();
    r.register(on(write("workflow.stop")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let found = me(&h).state().running.get(&id).map(|s| s.store(true, Ordering::SeqCst));
        found.map(|()| Value::Null).ok_or_else(|| AppError::new(ErrorCode::NotFound, "실행 중이 아닙니다."))
    });
    let h = handle.clone();
    r.register(on(write("workflow.undo")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            run: u64,
        }
        let id = parse_args::<Args>(args)?.run;
        let o = me(&h);
        let back = {
            let mut s = o.state();
            let r = s.runs.iter_mut().find(|r| r["run"] == json!(id));
            let r = r.ok_or_else(|| AppError::new(ErrorCode::NotFound, "실행 기록을 찾을 수 없습니다."))?;
            r["undo"] = json!(0);
            std::mem::replace(&mut r["back"], json!([]))
        };
        let (mut done, mut failed) = (0, 0);
        for b in back.as_array().into_iter().flatten() {
            match o.command(b[0].as_str().unwrap_or_default(), b[1].clone()) {
                Ok(_) => done += 1,
                Err(_) => failed += 1,
            }
        }
        Ok(json!({ "restored": done, "failed": failed }))
    });
    let h = handle.clone();
    r.register(on(write("workflow.refuse_habit")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let o = me(&h);
        let mut refused: BTreeSet<String> =
            o.app.store().setting(REFUSED)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        refused.insert(id);
        o.app.store().set_setting(REFUSED, &json!(refused).to_string())?;
        Ok(Value::Null)
    });

    let h = handle.clone();
    r.register(on(read("script.pick")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let _ = &h;
        let Some(path) = rfd::FileDialog::new().set_title("실행할 프로그램 선택").pick_file() else {
            return Ok(Value::Null);
        };
        look_at(&path)
    });
    let h = handle.clone();
    r.register(on(write("script.allow")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            name: String,
            path: PathBuf,
            /// Of the file the user was shown.
            sha256: String,
            args: Vec<String>,
            folder: Option<PathBuf>,
            network: bool,
            seconds: u32,
        }
        let mut a: Args = parse_args(args)?;
        // Links are followed now, once; what is allowed is the place itself.
        if let Some(f) = &mut a.folder {
            let real = f.canonicalize().ok().filter(|p| p.is_dir());
            *f = real.ok_or_else(|| AppError::invalid("쓸 수 있게 할 폴더를 찾지 못했습니다."))?;
        }
        if sha256(&a.path)? != a.sha256 {
            return Err(AppError::new(ErrorCode::Conflict, "확인하는 동안 파일이 바뀌었습니다. 다시 선택하세요."));
        }
        let s = Script {
            id: format!("script-{}", ctx.request_id),
            name: a.name,
            path: a.path,
            sha256: a.sha256,
            args: a.args,
            folder: a.folder,
            network: a.network,
            seconds: a.seconds,
        };
        check_script(&s)?;
        sandbox_profile(&s)?;
        let o = me(&h);
        let mut all = o.scripts();
        all.push(s);
        o.keep_scripts(&all)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("script.forbid")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let o = me(&h);
        let mut all = o.scripts();
        all.retain(|s| s.id != id);
        o.keep_scripts(&all)?;
        Ok(Value::Null)
    });
}

/// The beginning of a program, so that the user sees what they are about to allow.
pub fn look_at(path: &Path) -> AppResult<Value> {
    let mut head = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| AppError::internal("파일을 읽지 못했습니다."))?;
    file.take(20_000).read_to_end(&mut head).map_err(|_| AppError::internal("파일을 읽지 못했습니다."))?;
    let text = std::str::from_utf8(&head).ok().filter(|t| t.starts_with("#!"));
    #[cfg(unix)]
    let runs = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let runs = false;
    Ok(
        json!({ "path": path, "name": path.file_name().map(|n| n.to_string_lossy()), "sha256": sha256(path)?, "text": text, "executable": runs }),
    )
}
