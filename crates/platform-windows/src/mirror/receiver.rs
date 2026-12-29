//! The program that takes the picture from the phone. It is no part of this app: it lies in a folder beside it, is started
//! while the phone is waited for, and is started again when it ends by itself, as it does when the computer wakes up.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{GetCurrentProcess, CREATE_NO_WINDOW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CYSCREEN};

pub const TITLE: &str = "AirPlay Video Stream";

/// What is to be started and with which words.
pub fn program() -> Option<(PathBuf, Vec<String>)> {
    #[cfg(feature = "probe")]
    if std::env::var_os("OL_PHONE_STAND_IN").is_some() {
        // A player draws as the receiver does, also where nobody sees it.
        if let Some(player) = std::env::var_os("OL_PHONE_PLAYER") {
            let file = std::env::var("OL_PHONE_STAND_IN").ok()?;
            let words = ["-loglevel", "quiet", "-loop", "0", "-window_title", TITLE, &file];
            return Some((player.into(), words.map(String::from).into()));
        }
        return Some((std::env::current_exe().ok()?, vec![super::glass::STAND_IN.into()]));
    }
    let exe = std::env::current_exe().ok()?.with_file_name("mirror").join("uxplay-windows.exe");
    if exe.is_file() {
        return Some((exe, Vec::new()));
    }
    // A separate interactive installation may be in Program Files. Never search PATH or Downloads.
    ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|root| {
            ["uxplay-windows", "UxPlay", "UxPlay for Windows"]
                .map(|name| PathBuf::from(&root).join(name).join("uxplay-windows.exe"))
        })
        .find(|path| path.is_file())
        .map(|path| (path, Vec::new()))
}
/// The phone knows a receiver by this. The same for one computer every time, another one for each computer.
fn address() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    ("chak", std::env::var("COMPUTERNAME").unwrap_or_default()).hash(&mut h);
    let b = h.finish().to_le_bytes();
    format!("02:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", b[0], b[1], b[2], b[3], b[4])
}
/// It reads what it is to do from a file of its own.
fn tell() -> std::io::Result<()> {
    let Some(home) = std::env::var_os("APPDATA") else { return Ok(()) };
    let dir = PathBuf::from(home).join("leapbtw").join("uxplay-windows");
    std::fs::create_dir_all(&dir)?;
    // No more than can be seen: the window it draws in is as high as the screen. More only takes longer over the air.
    // SAFETY: a plain question.
    let side = unsafe { GetSystemMetrics(SM_CYSCREEN) }.clamp(900, 2532) / 2 * 2;
    let words = format!("-n .wildchak -nh -m {} -vsync no -fps 60 -s {side}x{side}@60 -nohold -nofreeze", address());
    let file = dir.join("arguments.txt");
    if std::fs::read_to_string(&file).is_ok_and(|t| t == words) {
        return Ok(());
    }
    std::fs::write(file, words)
}
/// Whatever is started from here on ends with this process, however that ends.
pub fn bind() {
    // SAFETY: the job is ours and is kept open on purpose until the process is gone.
    unsafe {
        let Ok(job) = CreateJobObjectW(None, None) else { return };
        let mut how = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        how.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&how) as u32;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const how).cast(), size).is_ok() {
            let _ = AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}
/// Keeps it running. `began` hears its number each time. Whoever sends something has it started anew.
pub fn keep(again: &Receiver<()>, began: impl Fn(u32)) {
    let mut wait = Duration::from_secs(1);
    loop {
        let Some((exe, args)) = program() else { return };
        let _ = tell();
        let at = Instant::now();
        let made = Command::new(&exe)
            .args(args)
            .current_dir(exe.parent().unwrap_or(&exe))
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = made {
            began(child.id());
            loop {
                match again.recv_timeout(Duration::from_secs(2)) {
                    Ok(()) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    Err(RecvTimeoutError::Timeout) if matches!(child.try_wait(), Ok(None)) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
        // One that ends at once again and again is not started without a pause.
        wait = if at.elapsed() > Duration::from_secs(60) { Duration::from_secs(1) } else { wait * 2 };
        std::thread::sleep(wait.min(Duration::from_secs(120)));
    }
}
