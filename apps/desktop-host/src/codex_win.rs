#![cfg(windows)]

use ol_spend::{limits::Window, Limits};
use serde::Deserialize;
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Failure {
    Missing,
    Login,
    Retry,
}

#[derive(Deserialize)]
struct Reply<T> {
    id: Option<u32>,
    result: Option<T>,
    error: Option<Error>,
}
#[derive(Deserialize)]
struct Error {
    code: i64,
    #[serde(default)]
    message: String,
}
#[derive(Deserialize)]
struct Usage {
    #[serde(rename = "rateLimits")]
    limits: Pair,
}
#[derive(Deserialize)]
struct Pair {
    primary: Option<Slot>,
    secondary: Option<Slot>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    used_percent: f64,
    window_duration_mins: u32,
    resets_at: i64,
}

fn parse(line: &str, now: i64) -> Result<Limits, Failure> {
    let reply: Reply<Usage> = serde_json::from_str(line).map_err(|_| Failure::Retry)?;
    if reply.id != Some(2) {
        return Err(Failure::Retry);
    }
    if let Some(error) = reply.error {
        let message = error.message.to_ascii_lowercase();
        let login = matches!(error.code, 401 | -32001)
            || [
                "not logged in",
                "requires authentication",
                "authentication required",
                "must be logged in",
                "please login",
                "requires chatgpt",
                "login required",
                "not authenticated",
                "please log in",
                "unauthorized",
                "only available for chatgpt",
                "require chatgpt",
                "sign in",
                "not signed in",
                "no active account",
            ]
            .iter()
            .any(|s| message.contains(s));
        return Err(if login { Failure::Login } else { Failure::Retry });
    }
    let pair = reply.result.ok_or(Failure::Retry)?.limits;
    let mut limits = Limits::default();
    for slot in [pair.primary, pair.secondary].into_iter().flatten() {
        let target = match slot.window_duration_mins {
            300 => &mut limits.five,
            10080 => &mut limits.week,
            _ => return Err(Failure::Retry),
        };
        if target.is_some()
            || !(0.0..=100.0).contains(&slot.used_percent)
            || !(now..=now.saturating_add(7 * 86400 + 60)).contains(&slot.resets_at)
        {
            return Err(Failure::Retry);
        }
        *target = Some(Window { used: slot.used_percent, resets_at: Some(slot.resets_at), at: now });
    }
    if limits.is_empty() {
        Err(Failure::Retry)
    } else {
        Ok(limits)
    }
}

// The owner keeps the child handle even when a pipe stalls. Only typed results cross the channel.
fn run<T: Send + 'static>(
    command: &mut Command,
    deadline: Instant,
    read: impl FnOnce(ChildStdin, ChildStdout) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    if Instant::now() >= deadline {
        return Err(Failure::Retry);
    }
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::Retry)?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Retry);
    };
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::Builder::new().spawn(move || {
        let _ = tx.send(read(input, output));
    });
    let result = if worker.is_ok() {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or(Err(Failure::Retry))
    } else {
        Err(Failure::Retry)
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn executable(deadline: Instant) -> Result<PathBuf, Failure> {
    let mut dirs: Vec<_> =
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute()).collect();
    if let Some(path) = dirs.iter().map(|p| p.join("codex.exe")).find(|p| p.is_file()) {
        return Ok(path);
    }
    if let Some(prefix) = env::var_os("NPM_CONFIG_PREFIX") {
        dirs.push(prefix.into());
    }
    if let Some(base) = env::var_os("APPDATA") {
        dirs.push(PathBuf::from(base).join("npm"));
    }
    let target = format!("{}-pc-windows-msvc", env::consts::ARCH);
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    let vendor = format!("vendor/{target}/codex/codex.exe");
    for dir in dirs.iter().filter(|p| p.is_absolute()) {
        let npm = dir.join("node_modules/@openai/codex");
        let package = format!("@openai/codex-win32-{arch}");
        for root in [npm.join("node_modules").join(&package), dir.join("node_modules").join(&package), npm] {
            let path = root.join(&vendor);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    // App execution aliases may be disabled. Ask for the current package's location only.
    let system = PathBuf::from(env::var_os("SystemRoot").ok_or(Failure::Retry)?);
    let mut ps = Command::new(system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    ps.args(["-NoProfile", "-NonInteractive", "-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ErrorActionPreference='Stop'; $p=Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1; if($p){$p.InstallLocation}else{'missing'}"]);
    run(&mut ps, deadline, |_, output| {
        let mut path = String::new();
        output.take(32768).read_to_string(&mut path).map_err(|_| Failure::Retry)?;
        let root = Path::new(path.trim().trim_start_matches('\u{feff}'));
        if root == Path::new("missing") {
            return Err(Failure::Missing);
        }
        let exe = root.join("app/resources/codex.exe");
        if root.is_absolute() && exe.is_file() {
            Ok(exe)
        } else {
            Err(Failure::Retry)
        }
    })
}

fn exchange(mut input: ChildStdin, output: ChildStdout) -> Result<Limits, Failure> {
    writeln!(
        input,
        "{}",
        serde_json::json!({"id":1,"method":"initialize","params":{
            "clientInfo":{"name":"chak","title":"Chak","version":env!("CARGO_PKG_VERSION")}
        }})
    )
    .map_err(|_| Failure::Retry)?;
    let mut output = BufReader::new(output.take(1024 * 1024));
    let mut line = String::new();
    let mut ready = false;
    loop {
        line.clear();
        output.read_line(&mut line).map_err(|_| Failure::Retry)?;
        if !line.ends_with('\n') {
            return Err(Failure::Retry);
        }
        let header: Reply<serde::de::IgnoredAny> = serde_json::from_str(&line).map_err(|_| Failure::Retry)?;
        match header.id {
            Some(1) if !ready && header.result.is_some() && header.error.is_none() => {
                input
                    .write_all(b"{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"account/rateLimits/read\"}\n")
                    .map_err(|_| Failure::Retry)?;
                ready = true;
            }
            Some(2) if ready => return parse(&line, crate::focus::unix()),
            None => continue,
            _ => return Err(Failure::Retry),
        }
    }
}

pub fn login() -> ol_core::AppResult<()> {
    let path = executable(Instant::now() + Duration::from_secs(5))
        .map_err(|_| ol_core::AppError::internal("Codex 설치 위치를 확인하세요."))?;
    Command::new(path)
        .arg("login")
        .creation_flags(0x10)
        .spawn()
        .map_err(|_| ol_core::AppError::internal("Codex 로그인 창을 열지 못했습니다."))?;
    Ok(())
}

pub fn read() -> Result<Limits, Failure> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut command = Command::new(executable(deadline)?);
    // Avoid inheriting a project directory from the launcher.
    if let Some(root) = env::var_os("SystemRoot") {
        command.current_dir(root);
    }
    run(command.arg("app-server"), deadline, exchange)
}

#[cfg(test)]
mod spend_tests {
    use super::*;
    const LINE: &str = r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":10080,"resetsAt":5000},"secondary":{"usedPercent":0,"windowDurationMins":300,"resetsAt":3000}}}}"#;
    #[test]
    fn order_and_bounds() {
        let limits = parse(LINE, 1000).unwrap();
        assert_eq!(limits.five.unwrap(), Window { used: 0.0, resets_at: Some(3000), at: 1000 });
        assert_eq!(limits.week.unwrap().used, 100.0);
    }
    #[test]
    fn incomplete_or_invalid() {
        for bad in [
            LINE.replace("100,", "101,"),
            LINE.replace("100,", "-1,"),
            LINE.replace("100,", "null,"),
            LINE.replace("\"resetsAt\":5000", "\"other\":5000"),
            LINE.replace("10080", "300"),
            LINE[..LINE.len() - 1].to_owned(),
            "{}".into(),
        ] {
            assert_eq!(parse(&bad, 1000), Err(Failure::Retry));
        }
        assert_eq!(parse(r#"{"id":2,"error":{"code":401}}"#, 1000), Err(Failure::Login));
    }
}
