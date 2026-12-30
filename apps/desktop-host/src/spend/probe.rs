use super::*;
use std::{
    env, fs,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static BUSY: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

pub(super) fn executable(home: PathBuf) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = env::split_paths(&path).filter(|p| p.is_absolute()).collect();
    dirs.push(home.join(".local/bin"));
    if let Some(prefix) = env::var_os("NPM_CONFIG_PREFIX") {
        dirs.push(prefix.into());
    }
    if let Some(base) = env::var_os("APPDATA") {
        let base = PathBuf::from(base);
        dirs.push(base.join("npm"));
        let mut versions: Vec<_> =
            fs::read_dir(base.join("Claude/claude-code")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        versions.sort_by_cached_key(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .split('.')
                .filter_map(|s| s.parse::<u32>().ok())
                .collect::<Vec<_>>()
        });
        for version in versions.into_iter().rev() {
            dirs.extend(fs::read_dir(version).into_iter().flatten().flatten().map(|e| e.path()));
        }
    }
    dirs.into_iter()
        .filter(|p| p.is_absolute())
        .flat_map(|p| {
            [
                p.join("claude.exe"),
                p.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"),
                p.join("node_modules/@anthropic-ai/claude-code-win32-x64/claude.exe"),
            ]
        })
        .find(|p| p.is_file())
}

fn login_required(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["not logged in", "authentication_failed", "authentication_error", "please run /login"]
        .iter()
        .any(|s| lower.contains(s))
}
fn limits(line: &str) -> Limits {
    let event = serde_json::from_str::<serde_json::Value>(line).unwrap_or_default();
    let now = crate::focus::unix();
    let direct = Limits::from_status_line(&event, now);
    if !direct.is_empty() || event["type"] != "rate_limit_event" {
        return direct;
    }
    let info = &event["rate_limit_info"];
    let key = match info["rateLimitType"].as_str() {
        Some("five_hour") => "five_hour",
        Some("seven_day") => "seven_day",
        _ => return direct,
    };
    let Some(fraction) = info["utilization"].as_f64().filter(|n| (0.0..=1.0).contains(n)) else { return direct };
    let value = json!({"rate_limits":{(key):{"used_percentage":fraction*100.0,"resets_at":info["resetsAt"].as_i64()}}});
    Limits::from_status_line(&value, now)
}

pub(super) fn start(app: &AppHandle) -> AppResult<&'static str> {
    let state = app.state::<Arc<App>>();
    if state.demo || state.is_paused() || !load(&state).on {
        return Ok("지금은 사용량을 확인할 수 없습니다.");
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return Ok("확인 중입니다.");
    }
    let _guard = Guard;
    let fail = |_| AppError::internal("Claude Code를 실행하지 못했습니다.");
    let Some(exe) = executable(app.path().home_dir().map_err(|_| AppError::internal("홈 폴더를 찾지 못했습니다."))?)
    else {
        state.platform.open_url("https://code.claude.com/docs/en/setup")?;
        return Ok("Claude Code 설치 안내를 열었습니다.");
    };
    if crate::progress::status_line(app) == StatusLine::None {
        crate::progress::connect(app, true)?;
    }
    let dir = tempfile::Builder::new().prefix("chak-usage-").tempdir().map_err(fail)?;
    let line = crate::progress::usage_line(app)?;
    let settings = json!({"hooks":{},"statusLine":{"type":"command","command":line}}).to_string();
    let deadline = Instant::now() + Duration::from_secs(45);
    let before = told(&state);
    // A successful print response already spent the one prompt. An interactive
    // fallback can still draw the status line without submitting another one.
    let mut answered = false;
    let mut print = true;
    let mut login_opened = false;
    loop {
        if Instant::now() >= deadline || state.is_paused() || !load(&state).on {
            break;
        }
        let mut cmd = Command::new(&exe);
        // Ignore project/user hooks. Only our fixed status-line command is supplied.
        cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        cmd.current_dir(dir.path()).args([
            "--model",
            "haiku",
            "--tools",
            "",
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
            "--setting-sources",
            "",
            "--settings",
            &settings,
        ]);
        if print {
            cmd.creation_flags(0x08000000)
                .args([
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--max-turns",
                    "1",
                    "--no-session-persistence",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
        } else {
            cmd.creation_flags(0x10);
        }
        if !answered {
            cmd.arg(".");
        }
        let mut child = cmd.spawn().map_err(fail)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let received = Arc::new(AtomicBool::new(false));
        let response = Arc::clone(&received);
        if let Some(pipe) = child.stdout.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    if login_required(&line) {
                        let _ = tx.send(None);
                        break;
                    }
                    // Never retry a prompt once a model response appeared, including
                    // when the CLI subsequently exits with a non-zero status.
                    if line.contains("\"assistant\"") || line.contains("\"result\"") {
                        response.store(true, Ordering::Release);
                    }
                    let news = limits(&line);
                    if !news.is_empty() {
                        let _ = tx.send(Some(news));
                        break;
                    }
                }
            });
        }
        let mut answer = None;
        loop {
            if let Ok(result) = rx.try_recv() {
                answer = Some(result);
                break;
            }
            if told(&state) != before || !load(&state).on || state.is_paused() || Instant::now() >= deadline {
                break;
            }
            if let Some(status) = child.try_wait().ok().flatten() {
                answered |= status.success();
                answer = rx.recv_timeout(Duration::from_millis(200)).ok();
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.kill();
        let _ = child.wait();
        answered |= received.load(Ordering::Acquire);
        match answer {
            Some(Some(news)) => {
                hear(app, news);
                return Ok("사용량을 받았습니다.");
            }
            Some(None) => {
                if login_opened || Instant::now() >= deadline {
                    return Ok("터미널에서 로그인하면 이어서 보여 줍니다");
                }
                login_opened = true;
                let mut logged_in = false;
                let mut login = Command::new(&exe)
                    .current_dir(dir.path())
                    .args(["auth", "login"])
                    .creation_flags(0x10)
                    .spawn()
                    .map_err(fail)?;
                state.bus.publish("spend.login", None, json!({}));
                while Instant::now() < deadline && load(&state).on && !state.is_paused() {
                    if let Some(exit) = login.try_wait().map_err(fail)? {
                        logged_in = exit.success();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                let _ = login.kill();
                let _ = login.wait();
                if !logged_in {
                    return Ok("터미널 로그인을 마친 뒤 다시 눌러 주세요.");
                }
                print = true;
                continue;
            }
            None if told(&state) != before => return Ok("사용량을 받았습니다."),
            None if print => print = false,
            None => break,
        }
    }
    Ok("한도 숫자를 받지 못했습니다.")
}

#[test]
fn only_numeric_limits_count() {
    let live =
        limits(r#"{"type":"rate_limit_event","rate_limit_info":{"rateLimitType":"seven_day","utilization":0.25}}"#);
    assert_eq!(live.week.unwrap().used, 25.0);
    assert!(login_required(r#"{"error":"Not logged in"}"#));
    assert!(!login_required(r#"{"type":"result","result":"."}"#));
    assert!(limits(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#).is_empty());
    assert_eq!(limits(r#"{"rate_limits":{"five_hour":{"used_percentage":7}}}"#).five.unwrap().used, 7.0);
}
