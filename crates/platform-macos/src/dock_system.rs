//! Settings of the system Dock: reading its place and keeping it away while ours is shown.
//!
//! The system Dock cannot be switched off. It is told to hide and to wait very long before it comes back. A small
//! helper process restores the user's own values as soon as this app ends, however it ends.

use crate::dock::Side;
use objc2_core_foundation::{CFBoolean, CFNumber, CFPropertyList, CFRetained, CFString, CFType};
use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C-unwind" {
    fn CFPreferencesCopyAppValue(key: &CFString, app: &CFString) -> *const CFType;
    fn CFPreferencesSetAppValue(key: &CFString, value: Option<&CFPropertyList>, app: &CFString);
    fn CFPreferencesAppSynchronize(app: &CFString) -> u8;
}

/// Seconds before the hidden Dock answers. The odd fraction marks the value as ours.
const NEVER: f64 = 86_400.625;

fn domain() -> CFRetained<CFString> {
    CFString::from_static_str("com.apple.dock")
}
fn get(key: &str) -> Option<CFRetained<CFType>> {
    // SAFETY: a Copy-rule function; the result is null or ours.
    unsafe {
        CFPreferencesAppSynchronize(&domain());
        let p = CFPreferencesCopyAppValue(&CFString::from_str(key), &domain());
        std::ptr::NonNull::new(p.cast_mut()).map(|p| CFRetained::from_raw(p))
    }
}
fn flag(key: &str) -> Option<bool> {
    let v = get(key)?;
    v.downcast_ref::<CFBoolean>()
        .map(CFBoolean::as_bool)
        .or_else(|| v.downcast_ref::<CFNumber>()?.as_i64().map(|n| n != 0))
}
fn number(key: &str) -> Option<f64> {
    get(key)?.downcast_ref::<CFNumber>()?.as_f64()
}
fn set(key: &str, value: Option<&CFType>) {
    // SAFETY: CFBoolean and CFNumber, the only values given, are property list types; null removes the key.
    unsafe { CFPreferencesSetAppValue(&CFString::from_str(key), value, &domain()) }
}

/// Side of the screen and icon size the user chose for the system Dock.
pub fn place() -> (Side, f64) {
    let side = get("orientation").and_then(|v| v.downcast_ref::<CFString>().map(ToString::to_string));
    let side = match side.as_deref() {
        Some("left") => Side::Left,
        Some("right") => Side::Right,
        _ => Side::Bottom,
    };
    (side, number("tilesize").unwrap_or(64.0).clamp(16.0, 128.0))
}

/// What the user had. `None` means the key was not set.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Original {
    pub hides: Option<bool>,
    pub delay: Option<f64>,
}

pub fn current() -> Original {
    Original { hides: flag("autohide"), delay: number("autohide-delay") }
}
pub fn is_ours(o: &Original) -> bool {
    o.delay == Some(NEVER)
}

fn write(o: Original) -> AppResult<()> {
    let hides = o.hides.map(CFBoolean::new);
    let delay = o.delay.map(CFNumber::new_f64);
    set("autohide", hides.map(|b| b as &CFType));
    set("autohide-delay", delay.as_deref().map(|n| n as &CFType));
    // SAFETY: plain call.
    if unsafe { CFPreferencesAppSynchronize(&domain()) } == 0 {
        return Err(AppError::internal("Dock 설정을 저장하지 못했습니다."));
    }
    // The Dock reads its settings when it starts; macOS starts it again at once.
    let done = Command::new("/usr/bin/killall").arg("Dock").stdout(Stdio::null()).stderr(Stdio::null()).status();
    match done {
        Ok(s) if s.success() => Ok(()),
        _ => Err(AppError::internal("Dock을 다시 시작하지 못했습니다.")),
    }
}

static GUARD: Mutex<Option<Child>> = Mutex::new(None);

/// Keeps the system Dock away and says whether it had to be restarted for that. `keeper` is a file naming the process in charge, next to the app's data.
pub fn put_away(original: Original, keeper: &Path) -> AppResult<bool> {
    let mut guard = GUARD.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.is_some() {
        return Ok(false);
    }
    let failed = |_| AppError::internal("macOS Dock을 되돌릴 준비를 하지 못해 숨기지 않았습니다.");
    std::fs::write(keeper, std::process::id().to_string()).map_err(failed)?;
    let me = std::env::current_exe().map_err(failed)?;
    // First the way back, then the change.
    let child = Command::new(me)
        .arg("--dock-guard")
        .arg(serde_json::to_string(&original).map_err(|_| AppError::internal("Dock 설정을 저장하지 못했습니다."))?)
        .arg(keeper)
        .arg(std::process::id().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    *guard = Some(child);
    if is_ours(&current()) {
        return Ok(false);
    }
    write(Original { hides: Some(true), delay: Some(NEVER) }).map(|()| true)
}

/// Gives the system Dock back and waits until it is done.
pub fn bring_back() {
    let child = GUARD.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(mut c) = child {
        // Closing its input is the signal.
        drop(c.stdin.take());
        let _ = c.wait();
    }
}

/// Restores after a run that could not, for example a power cut.
pub fn repair(original: Original) -> AppResult<()> {
    if is_ours(&current()) {
        write(original)?;
    }
    Ok(())
}

/// Body of the helper process: sleeps until the app is gone, then restores. Returns false when not asked for.
pub fn guard() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let [_, flag, original, keeper, owner] = args.as_slice() else { return false };
    if flag != "--dock-guard" {
        return false;
    }
    let Ok(original) = serde_json::from_str::<Original>(original) else { return true };
    // Its own group, so it outlives a terminal or launcher that stops the app's whole group.
    // SAFETY: plain call.
    unsafe { libc::setsid() };
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    let keeper = PathBuf::from(keeper);
    let mine = || std::fs::read_to_string(&keeper).is_ok_and(|s| s.trim() == owner);
    if is_ours(&current()) && mine() {
        let _ = std::fs::remove_file(&keeper);
        // Until it is really so. A next start of the app would repair it too, but that may be days away.
        for _ in 0..8 {
            if write(original).is_ok() && current() == original {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}
