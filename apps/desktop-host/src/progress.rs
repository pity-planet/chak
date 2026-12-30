//! Things that go on by themselves: the timer and what coding agents are doing.

use crate::alarm::{self, About};
use crate::app::App;
use crate::commands::{read, write, NoArgs, ANYWHERE, UI_AND_REMOTE};
use crate::slide;
use ol_agent::{hooks, Board};
#[cfg(any(windows, unix))]
use ol_agent::{Signal, Status};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_timer::{Clock, Phase, Plan, SystemClock, Timer, View};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const NOTIFY: &str = "agent_notify";
/// Whether folder name and kind of tool may be shown. Off unless the user turned it on.
const DETAIL: &str = "agent_detail";
/// Games at any time, not only while the timer says to rest.
const ANYTIME: &str = "games_anytime";
fn break_only(app: &AppHandle) -> AppResult<bool> {
    Ok(app.state::<Arc<App>>().store().setting(ANYTIME)?.as_deref() != Some("on"))
}

pub struct Progress {
    pub timer: Timer,
    board: Mutex<Board>,
    /// Raised to stop the listener of an older start.
    listening: AtomicU64,
}

impl Progress {
    pub fn new(app: &AppHandle) -> Self {
        let handle = app.clone();
        let last = Mutex::new((Phase::Idle, false, 1));
        let timer = Timer::new(Arc::new(SystemClock), move |v| {
            let before = std::mem::replace(
                &mut *last.lock().unwrap_or_else(PoisonError::into_inner),
                (v.phase, v.resting, v.round),
            );
            timer_changed(&handle, v, before);
        });
        Self { timer, board: Mutex::default(), listening: AtomicU64::new(0) }
    }
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn now() -> f64 {
    SystemClock.seconds()
}

// ---- timer ----------------------------------------------------------------------------------------------------------

fn timer_changed(app: &AppHandle, v: &View, before: (Phase, bool, u32)) {
    let state = app.state::<Arc<App>>();
    state.bus.publish("timer.changed", None, json!(v));
    keep(&state, v);
    let next_part = before.0 == Phase::Running && v.phase == Phase::Running && before.1 != v.resting;
    if v.phase == Phase::Complete || next_part {
        alarm::chime(&state);
        // Told without taking the keyboard from whatever the user is doing. Not from this thread: it holds the timer.
        let (app, v) = (app.clone(), v.clone());
        std::thread::spawn(move || {
            let played = slide::is_visible(&app) && app.state::<slide::Slide>().page() == "games";
            alarm::say(&app, ended(&v, played));
        });
    } else if v.phase != before.0 {
        // Another plan began, or the end was answered somewhere else.
        let app = app.clone();
        std::thread::spawn(move || {
            if !alarm::is_ringing(&app) {
                alarm::quiet(&app);
            }
        });
    }
    if v.phase == Phase::Running {
        tick(app);
    } else {
        title(app, v);
    }
}

const KEPT: &str = "timer_kept";
/// A timer that ended longer ago than this while the app was away is not news any more.
const STALE: f64 = 600.0;

/// A timer that goes on, so that it survives an end of the app.
#[derive(serde::Serialize, Deserialize)]
struct Kept {
    plan: Plan,
    elapsed: f64,
    running: bool,
    at: i64,
}

fn keep(app: &App, v: &View) {
    let kept = v.plan.filter(|_| matches!(v.phase, Phase::Running | Phase::Paused)).map(|plan| Kept {
        plan,
        elapsed: v.elapsed,
        running: v.phase == Phase::Running,
        at: crate::focus::unix(),
    });
    let text = kept.and_then(|k| serde_json::to_string(&k).ok()).unwrap_or_default();
    if let Err(e) = app.store().set_setting(KEPT, &text) {
        eprintln!("timer: {}", e.code.as_str());
    }
}

/// How far a kept timer is by now. `None` when it is over for long.
fn caught_up(k: &Kept, now: i64) -> Option<f64> {
    let elapsed = k.elapsed + if k.running { (now - k.at).max(0) as f64 } else { 0.0 };
    let whole = match k.plan {
        Plan::Countdown { seconds } | Plan::Break { seconds } => seconds,
        Plan::Pomodoro { work_seconds, rest_seconds, rounds } => {
            f64::from(rounds) * (work_seconds + rest_seconds) - rest_seconds
        }
        Plan::Stopwatch => 86_400.0,
    };
    (elapsed <= whole + STALE).then_some(elapsed)
}

/// The timer that ran when the app ended goes on.
pub fn take_up(app: &AppHandle) {
    let state = app.state::<Arc<App>>();
    let Some(kept) = state.store().setting(KEPT).ok().flatten() else { return };
    let Ok(k) = serde_json::from_str::<Kept>(&kept) else { return };
    let timer = &app.state::<Arc<Progress>>().timer;
    match caught_up(&k, crate::focus::unix()) {
        Some(elapsed) => drop(timer.take_up(k.plan, elapsed, k.running)),
        None => drop(state.store().set_setting(KEPT, "")),
    }
}

fn length(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match (s / 60, s % 60) {
        (0, s) => format!("{s}초"),
        (m, 0) => format!("{m}분"),
        (m, s) => format!("{m}분 {s}초"),
    }
}

/// What is said when a part of the timer is over.
fn ended(v: &View, played: bool) -> alarm::Note {
    let close = ("확인", "", Value::Null);
    let more = |plan: Value| vec![close.clone(), ("5분 더", "timer.start", json!({ "plan": plan }))];
    let note = |about, title: &str, text: String, buttons| alarm::Note {
        about,
        title: title.into(),
        text,
        buttons,
        hold: Some(15.0),
        page: "progress",
        #[cfg(windows)]
        open: None,
    };
    let saved = if played { "하던 게임은 저장했습니다." } else { "다시 집중할 시간입니다." };
    match v.plan {
        Some(Plan::Pomodoro { rest_seconds, rounds, .. }) if v.phase == Phase::Running && v.resting => note(
            About::Rest,
            "쉬는 시간입니다.",
            format!("{} 동안 쉬세요. ({}/{rounds})", length(rest_seconds), v.round),
            vec![close],
        ),
        Some(Plan::Pomodoro { work_seconds, .. }) if v.phase == Phase::Running => {
            note(About::Timer, "휴식 시간이 끝났습니다.", format!("{saved} {} 동안 집중하세요.", length(work_seconds)), vec![close])
        }
        Some(Plan::Break { .. }) => {
            note(About::Rest, "휴식 시간이 끝났습니다.", saved.into(), more(json!({ "kind": "break", "seconds": 300 })))
        }
        Some(Plan::Countdown { seconds }) => note(
            About::Timer,
            "타이머가 끝났습니다.",
            format!("{}이 지났습니다.", length(seconds)),
            more(json!({ "kind": "countdown", "seconds": 300 })),
        ),
        _ => note(About::Timer, "모두 끝났습니다.", "수고했습니다.".into(), vec![close]),
    }
}

pub fn clock_text(v: &View) -> Option<String> {
    let s = match v.phase {
        Phase::Idle | Phase::Complete => return None,
        // A countdown shows the second it is in, a stopwatch the ones that have passed.
        _ => v.remaining.map_or(v.elapsed.floor(), f64::ceil) as u64,
    };
    Some(if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    })
}

fn title(app: &AppHandle, v: &View) {
    let text = clock_text(v);
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(t) = h.tray_by_id("tray") {
            let _ = t.set_title(text);
        }
    });
}

/// Counts in the menu bar once a second, only while a timer runs.
fn tick(app: &AppHandle) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        while TURN.load(Ordering::SeqCst) == turn {
            let v = app.state::<Arc<Progress>>().timer.view();
            if v.phase != Phase::Running {
                break;
            }
            title(&app, &v);
            // Wake just after the shown second changes.
            let part = v.remaining.map_or(1.0 - v.elapsed.fract(), f64::fract);
            std::thread::sleep(Duration::from_secs_f64(part.clamp(0.0, 1.0) + 0.02));
        }
    });
}

// ---- agents ---------------------------------------------------------------------------------------------------------

/// Body of the short-lived process Claude Code starts for an event or for its status line. It passes on the state, or
/// how much of the plan is used, and nothing else, says nothing, and always succeeds, so it can neither delay nor
/// answer the agent. Returns false when not asked for.
pub fn emit() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let [_, flag, socket] = args.as_slice() else { return false };
    if flag != hooks::MARK && flag != hooks::LINE {
        return false;
    }
    let mut text = String::new();
    let whole = std::io::stdin().take(4 << 20).read_to_string(&mut text).is_ok();
    let message: Value = if whole { serde_json::from_str(&text).unwrap_or_default() } else { Value::Null };
    if flag == hooks::LINE {
        let limits = ol_spend::Limits::from_status_line(&message, crate::focus::unix());
        if !limits.is_empty() {
            let _ = send(Path::new(socket), json!({ "limits": limits }).to_string().as_bytes());
        }
    } else if let Some(mut signal) = ol_agent::from_claude(&message) {
        signal.parents = parents();
        if let Ok(line) = serde_json::to_vec(&signal) {
            let _ = send(Path::new(socket), &line);
        }
    }
    true
}

#[cfg(unix)]
fn send(socket: &Path, line: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut s = std::os::unix::net::UnixStream::connect(socket)?;
    s.set_write_timeout(Some(Duration::from_millis(300)))?;
    s.write_all(line)
}
#[cfg(windows)]
fn send(pipe: &Path, line: &[u8]) -> std::io::Result<()> {
    ol_platform_windows::pipe::tell(&pipe.to_string_lossy(), line)
}
#[cfg(not(any(windows, unix)))]
fn send(_: &Path, _: &[u8]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "macos")]
fn parents() -> Vec<i32> {
    ol_platform_macos::parents(12)
}
#[cfg(windows)]
fn parents() -> Vec<i32> {
    ol_platform_windows::pipe::parents(12)
}
#[cfg(not(any(windows, target_os = "macos")))]
fn parents() -> Vec<i32> {
    Vec::new()
}

/// Where the helper finds the running app. On Windows the name of a pipe, another one for every user and for a demo.
fn socket(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = data_dir(app)?;
    #[cfg(windows)]
    {
        // Written into the settings of another program, so it has to be the same after every start.
        let bytes = dir.to_string_lossy().to_lowercase();
        let n = bytes.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        Ok(PathBuf::from(format!("operating-layer-agent-{n:016x}")))
    }
    #[cfg(not(windows))]
    Ok(dir.join("agent.sock"))
}
fn data_dir(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|_| AppError::internal("데이터 폴더를 찾지 못했습니다."))?;
    Ok(if app.state::<Arc<App>>().demo { dir.join("demo") } else { dir })
}
/// Claude Code's own settings file; a demo run gets a pretend one.
fn settings_file(app: &AppHandle) -> AppResult<PathBuf> {
    if app.state::<Arc<App>>().demo {
        return Ok(data_dir(app)?.join("claude-settings.json"));
    }
    let home = app.path().home_dir().map_err(|_| AppError::internal("홈 폴더를 찾지 못했습니다."))?;
    Ok(home.join(".claude").join("settings.json"))
}

/// What Claude Code runs for us: this program with a mark that says for what.
fn command(app: &AppHandle, mark: &str) -> AppResult<String> {
    let me = std::env::current_exe().map_err(|_| AppError::internal("앱의 위치를 찾지 못했습니다."))?;
    Ok(format!("{} {mark} {}", quoted(&me), quoted(&socket(app)?)))
}

/// Whose status line Claude Code has, which is what tells how much of its plan is used.
pub(crate) fn connect(app: &AppHandle, wanted: bool) -> AppResult<()> {
    let file = settings_file(app)?;
    let before = hooks::read(&file)?;
    let after = if wanted {
        hooks::with(before.clone(), &command(app, hooks::MARK)?, &command(app, hooks::LINE)?)?
    } else {
        hooks::without(before.clone())
    };
    if after != before {
        hooks::write(&file, &after)?;
    }
    // The page says what is missing for the figures of Claude.
    app.state::<Arc<App>>().bus.publish("spend.changed", None, json!({}));

    Ok(())
}

#[cfg(windows)]
pub(crate) fn usage_line(app: &AppHandle) -> AppResult<String> {
    command(app, hooks::LINE)
}

pub fn status_line(app: &AppHandle) -> hooks::StatusLine {
    let settings = settings_file(app).and_then(|f| hooks::read(&f)).unwrap_or_default();
    working_line(&settings, &command(app, hooks::LINE).unwrap_or_default())
}
/// One of ours that names a copy of the app that stood somewhere else tells nobody anything: it has to be made anew.
fn working_line(settings: &Value, mine: &str) -> hooks::StatusLine {
    match hooks::status_line(settings) {
        hooks::StatusLine::Ours if settings["statusLine"]["command"] != mine => hooks::StatusLine::None,
        line => line,
    }
}

#[cfg(any(windows, unix))]
fn waiting(status: Status) -> bool {
    matches!(status, Status::WaitingForApproval | Status::WaitingForInput)
}
#[cfg(any(windows, unix))]
fn alert(status: Status, wanted: bool, occupied: bool) -> (bool, bool) {
    let sound = wanted && waiting(status);
    (sound, sound && !occupied)
}
#[cfg(any(windows, unix))]
#[test]
fn waiting_does_not_replace_a_panel() {
    for status in [Status::WaitingForApproval, Status::WaitingForInput] {
        assert_eq!(alert(status, true, true), (true, false));
        assert_eq!(alert(status, true, false), (true, true));
        assert_eq!(alert(status, false, false), (false, false));
    }
    assert_eq!(alert(Status::Working, true, false), (false, false));
}
#[cfg(any(windows, unix))]
fn on_signal(app: &AppHandle, mut s: Signal) {
    let state = app.state::<Arc<App>>();
    if state.store().setting(DETAIL).ok().flatten().as_deref() != Some("on") {
        (s.folder, s.tool) = (None, None);
    }
    let host = state.platform.app_of(&s.parents);
    let status = s.status;
    let changed = app.state::<Arc<Progress>>().board().hear(s, host, now());
    if !changed {
        return;
    }
    let sessions = app.state::<Arc<Progress>>().board().list(now());
    state.bus.publish("agent.changed", None, json!(sessions));
    let wanted = state.store().setting(NOTIFY).ok().flatten().is_none_or(|v| v == "on");
    let (sound, show) = alert(status, wanted, slide::is_visible(app));
    if sound {
        let _ = state.platform.chime();
    }
    if show {
        let _ = slide::notice(app);
    } else if !sessions.iter().any(|s| waiting(s.status)) {
        slide::answered(app);
    }
}

/// What the helper passed on: the state of an agent, or how much of the plan is used.
#[cfg(any(windows, unix))]
fn told(app: &AppHandle, text: &str) {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Told {
        limits: ol_spend::Limits,
    }
    if let Ok(signal) = serde_json::from_str::<Signal>(text) {
        on_signal(app, signal);
    } else if let Ok(t) = serde_json::from_str::<Told>(text) {
        crate::spend::hear(app, t.limits);
    }
}

/// Listens while the module is on; the socket is only reachable for this user.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<Arc<App>>();
    let p = app.state::<Arc<Progress>>();
    let turn = p.listening.fetch_add(1, Ordering::SeqCst) + 1;
    let path = socket(app)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::{UnixListener, UnixStream};
        // Wakes the older listener, which then sees that its turn is over.
        let _ = UnixStream::connect(&path);
        let _ = std::fs::remove_file(&path);
        if !state.is_enabled(ModuleId::Agent) || state.is_paused() {
            slide::answered(app);
            return Ok(());
        }
        let failed = |_| AppError::internal("AI 작업 알림을 시작하지 못했습니다.");
        let listener = UnixListener::bind(&path).map_err(failed)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(failed)?;
        let app = app.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if app.state::<Arc<Progress>>().listening.load(Ordering::SeqCst) != turn {
                    break;
                }
                let Ok(s) = stream else { continue };
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let mut text = String::new();
                if s.take(4096).read_to_string(&mut text).is_ok() {
                    told(&app, &text);
                }
            }
        });
        Ok(())
    }
    #[cfg(windows)]
    {
        use ol_platform_windows::pipe;
        let name = path.to_string_lossy().into_owned();
        // Wakes the older listener, which then sees that its turn is over.
        let _ = pipe::tell(&name, b"");
        if !state.is_enabled(ModuleId::Agent) || state.is_paused() {
            slide::answered(app);
            return Ok(());
        }
        let h = app.clone();
        let on = move || h.state::<Arc<Progress>>().listening.load(Ordering::SeqCst) == turn;
        let h = app.clone();
        pipe::listen(&name, on, move |text| told(&h, text))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (state, turn, path);
        Ok(())
    }
}

/// For whichever shell Claude Code uses on Windows: with strokes that all of them know, and in quotes only where a space
/// asks for them, because PowerShell would take a quoted program for a text.
#[cfg(windows)]
fn quoted(p: &Path) -> String {
    let p = p.to_string_lossy().replace('\\', "/");
    if p.contains(|c: char| c.is_whitespace() || "()&;'$".contains(c)) {
        format!("\"{p}\"")
    } else {
        p
    }
}
#[cfg(not(windows))]
fn quoted(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

fn agent_view(app: &AppHandle) -> AppResult<Value> {
    let state = app.state::<Arc<App>>();
    let connected = hooks::read(&settings_file(app)?).is_ok_and(|s| hooks::installed(&s));
    let notify = state.store().setting(NOTIFY)?.is_none_or(|v| v == "on");
    let sessions = app.state::<Arc<Progress>>().board().list(now());
    Ok(
        json!({ "connected": connected, "notify": notify, "sessions": sessions, "detail": state.store().setting(DETAIL)?.as_deref() == Some("on") }),
    )
}

/// Takes our entries out of Claude Code's settings.
pub fn forget(app: &AppHandle) -> AppResult<()> {
    let file = settings_file(app)?;
    if !file.exists() {
        return Ok(());
    }
    let before = hooks::read(&file)?;
    let after = hooks::without(before.clone());
    if after != before {
        hooks::write(&file, &after)?;
    }
    Ok(())
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let timer = |name: &'static str| CommandSpec { sources: ANYWHERE, ..write(name) };
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_REMOTE, ..read("timer.view") }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Arc<Progress>>().timer.view()))
    });
    let games = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Games), ..s };
    let h = handle.clone();
    r.register(games(read("games.rule")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "breakOnly": break_only(&h)? }))
    });
    let h = handle.clone();
    r.register(games(write("games.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            break_only: bool,
        }
        let on = parse_args::<Args>(args)?.break_only;
        h.state::<Arc<App>>().store().set_setting(ANYTIME, if on { "off" } else { "on" })?;
        Ok(json!({ "breakOnly": on }))
    });
    let h = handle.clone();
    r.register(timer("timer.start"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            plan: Plan,
        }
        Ok(json!(h.state::<Arc<Progress>>().timer.start(parse_args::<Args>(args)?.plan)?))
    });
    type Step = fn(&Timer) -> AppResult<View>;
    let steps: [(&'static str, Step); 3] =
        [("timer.pause", Timer::pause), ("timer.resume", Timer::resume), ("timer.reset", Timer::reset)];
    for (name, step) in steps {
        let h = handle.clone();
        r.register(timer(name), move |_, args| {
            parse_args::<NoArgs>(args)?;
            Ok(json!(step(&h.state::<Arc<Progress>>().timer)?))
        });
    }

    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Agent), ..spec };
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_REMOTE, ..on(read("agent.status")) }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        agent_view(&h)
    });
    let h = handle.clone();
    r.register(on(write("agent.connect")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            connected: bool,
        }
        let wanted = parse_args::<Args>(args)?.connected;
        connect(&h, wanted)?;
        agent_view(&h)
    });
    let h = handle.clone();
    r.register(on(write("agent.notify")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let value = if parse_args::<Args>(args)?.on { "on" } else { "off" };
        h.state::<Arc<App>>().store().set_setting(NOTIFY, value)?;
        agent_view(&h)
    });
    let h = handle.clone();
    r.register(on(write("agent.detail")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let state = h.state::<Arc<App>>();
        if parse_args::<Args>(args)?.on {
            state.store().set_setting(DETAIL, "on")?;
        } else {
            state.store().set_setting(DETAIL, "off")?;
        }
        agent_view(&h)
    });
    let h = handle.clone();
    r.register(on(write("agent.open")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
        }
        let id = parse_args::<Args>(args)?.id;
        let list = h.state::<Arc<Progress>>().board().list(now());
        let app = list.into_iter().find(|s| s.id == id).and_then(|s| s.app_id);
        let app = app.ok_or_else(|| AppError::new(ErrorCode::NotFound, "이 작업을 실행한 앱을 찾을 수 없습니다."))?;
        h.state::<Arc<App>>().platform.launch_app(&app)?;
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(phase: Phase, elapsed: f64, remaining: Option<f64>) -> View {
        View { plan: None, phase, elapsed, remaining, resting: false, round: 1, revision: 0 }
    }
    #[test]
    fn a_timer_goes_on_where_the_app_ended() {
        let kept = |plan, running| Kept { plan, elapsed: 60.0, running, at: 1000 };
        let ten = Plan::Countdown { seconds: 600.0 };
        assert_eq!(caught_up(&kept(ten, true), 1100), Some(160.0));
        assert_eq!(caught_up(&kept(ten, false), 9000), Some(60.0));
        // Over a moment ago is told, over since this morning is not. A clock set back takes nothing away.
        assert_eq!(caught_up(&kept(ten, true), 1700), Some(760.0));
        assert_eq!(caught_up(&kept(ten, true), 9000), None);
        assert_eq!(caught_up(&kept(ten, true), 500), Some(60.0));
        let rounds = Plan::Pomodoro { work_seconds: 1500.0, rest_seconds: 300.0, rounds: 4 };
        assert!(caught_up(&kept(rounds, true), 7000).is_some() && caught_up(&kept(rounds, true), 20_000).is_none());
    }
    #[test]
    fn a_status_line_of_a_copy_that_is_gone_counts_as_none() {
        let line = |c: &str| json!({ "statusLine": { "type": "command", "command": c } });
        let mine = "'/Applications/A.app/a' --agent-limits '/s'";
        assert_eq!(working_line(&line(mine), mine), hooks::StatusLine::Ours);
        assert_eq!(working_line(&line("'/old/a' --agent-limits '/s'"), mine), hooks::StatusLine::None);
        assert_eq!(working_line(&line("my-own-line"), mine), hooks::StatusLine::Theirs);
        assert_eq!(working_line(&json!({}), mine), hooks::StatusLine::None);
    }
    #[test]
    fn menu_bar_text() {
        assert_eq!(clock_text(&view(Phase::Running, 0.4, Some(299.6))).as_deref(), Some("5:00"));
        assert_eq!(clock_text(&view(Phase::Paused, 1.0, Some(3661.0))).as_deref(), Some("1:01:01"));
        assert_eq!(clock_text(&view(Phase::Running, 65.9, None)).as_deref(), Some("1:05"));
        assert_eq!(clock_text(&view(Phase::Complete, 5.0, Some(0.0))), None);
    }
}
