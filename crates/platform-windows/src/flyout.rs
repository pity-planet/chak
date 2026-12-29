//! The small sign of Windows itself at the lower edge, which comes up for the keys of the brightness. Those keys reach
//! nobody, so it cannot be kept from coming as the one for the sound is; it is put away the moment it is there. Switching
//! windows and other things come in the same kind of window, so only one of this size at this place is meant. It is put
//! away before it is known what it is about: a key that can do no more changes nothing. Who listens finds that out, and
//! gets it back when it was about something of which this app has no sign.

use ol_core::window::Rect;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The window and the news of the brightness come so close to each other, in either order.
const NEAR: u64 = 700;
/// So long the news may take until somebody is asked.
const LATE: u32 = 220;
type Explain = Box<dyn Fn() -> bool + Send + Sync>;
static EXPLAIN: Mutex<Option<Explain>> = Mutex::new(None);
/// Nobody has said what the last one was about.
fn ask() {
    let t = now();
    // Said right after it had come.
    if LIGHT.load(SeqCst) + 60 >= CAME.load(SeqCst) && t - LIGHT.load(SeqCst) < NEAR {
        return;
    }
    let ours = EXPLAIN.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_none_or(|f| f());
    if !ours {
        GIVEN.store(true, SeqCst);
        // SAFETY: only asks; it goes by itself after its time.
        let _ = unsafe { ShowWindowAsync(HWND(WINDOW.load(SeqCst) as _), SW_SHOWNOACTIVATE) };
    }
}

fn now() -> u64 {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    // Never nothing, which stands for not at all.
    BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64 + NEAR + 1
}
static LIGHT: AtomicU64 = AtomicU64::new(0);
static CAME: AtomicU64 = AtomicU64::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static GIVEN: AtomicBool = AtomicBool::new(false);
thread_local! {
    static SHELL: Cell<u32> = const { Cell::new(0) };
    static WAIT: Cell<usize> = const { Cell::new(0) };
}

/// Small, low and in the middle of what the taskbar leaves of its screen.
fn is_sign(w: &Rect, screen: &Rect, k: f64) -> bool {
    let middle = (w.x + w.w / 2.0) - (screen.x + screen.w / 2.0);
    let below = screen.y + screen.h - w.y - w.h;
    (60.0..=420.0).contains(&(w.w / k))
        && (24.0..=110.0).contains(&(w.h / k))
        // A taskbar at a side that hides moves it aside, though the screen says that all of it is free.
        && middle.abs() < 60.0 * k
        && below < 200.0 * k
        && below > -w.h
}
fn put_away(h: isize) {
    // SAFETY: only asks; the owner shows it anew the next time.
    let _ = unsafe { ShowWindowAsync(HWND(h as _), SW_HIDE) };
}
/// The brightness has changed just now.
pub fn light() {
    let t = now();
    LIGHT.store(t, SeqCst);
    if t - CAME.load(SeqCst) < NEAR {
        put_away(WINDOW.load(SeqCst));
    }
}
extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let mut class = [0u16; 64];
    // SAFETY: buffers of the size that is told, and live outputs.
    unsafe {
        let n = GetClassNameW(h, &mut class) as usize;
        if String::from_utf16_lossy(&class[..n]) != "XamlExplorerHostIslandWindow" {
            return;
        }
        let (mut r, mut m) =
            (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        let screen = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(screen, &mut m).as_bool() {
            return;
        }
        let k = f64::from(windows::Win32::UI::HiDpi::GetDpiForWindow(h)).max(96.0) / 96.0;
        if !is_sign(&crate::displays::rect(r), &crate::displays::rect(m.rcWork), k) {
            return;
        }
    }
    let t = now();
    WINDOW.store(h.0 as isize, SeqCst);
    CAME.store(t, SeqCst);
    // Given back just now. It comes up several times for one key, so when it came last says nothing.
    if GIVEN.swap(false, SeqCst) {
        return;
    }
    put_away(h.0 as isize);
    crate::brightness::sign();
    // SAFETY: a clock of this thread, which has a loop.
    WAIT.with(|w| unsafe {
        let _ = KillTimer(None, w.get());
        w.set(SetTimer(None, 0, LATE, None));
    });
}
fn shell() -> u32 {
    let mut pid = 0;
    // SAFETY: a live output.
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    pid
}

static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
/// `explain` is asked about a sign that nobody has told of: it shows ours and says yes, or says no.
pub fn watch(on: bool, explain: Option<Explain>) {
    *EXPLAIN.lock().unwrap_or_else(PoisonError::into_inner) = explain;
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    if running.as_ref().is_some_and(|(_, t)| !t.is_finished()) == on {
        return;
    }
    if let Some((id, thread)) = running.take() {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
    if !on {
        return;
    }
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        // SAFETY: a static function; the hook goes with the loop of this thread, which hears it.
        unsafe {
            let hook = || {
                let pid = shell();
                SHELL.set(pid);
                SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), pid, 0, WINEVENT_OUTOFCONTEXT)
            };
            let mut held = hook();
            let _ = ready.send(GetCurrentThreadId());
            // Explorer may be started anew, and is another one then.
            let clock = SetTimer(None, 0, 20_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_TIMER && m.wParam.0 == WAIT.get() {
                    let _ = KillTimer(None, WAIT.replace(0));
                    ask();
                } else if m.message == WM_TIMER && shell() != SHELL.get() {
                    let _ = UnhookWinEvent(held);
                    held = hook();
                }
                DispatchMessageW(&m);
            }
            let _ = KillTimer(None, clock);
            let _ = UnhookWinEvent(held);
        }
    });
    if let Ok(id) = started.recv_timeout(Duration::from_secs(3)) {
        *running = Some((id, thread));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_small_one_low_in_the_middle_is_meant() {
        let screen = Rect::new(0.0, 0.0, 2880.0, 1800.0);
        let sign = |x, y, w, h| is_sign(&Rect::new(x, y, w, h), &screen, 2.0);
        assert!(sign(1271.0, 1676.0, 338.0, 122.0) && sign(1206.0, 1676.0, 468.0, 124.0));
        // With the taskbar at the left it is the middle of the rest.
        let beside = Rect::new(96.0, 0.0, 2784.0, 1800.0);
        assert!(is_sign(&Rect::new(1320.0, 1678.0, 338.0, 122.0), &beside, 2.0) && sign(1319.0, 1678.0, 338.0, 122.0));
        // Switching windows, something in the corner, and one in the middle of the screen.
        assert!(
            !sign(0.0, 0.0, 2880.0, 1800.0)
                && !sign(2500.0, 1676.0, 338.0, 122.0)
                && !sign(1271.0, 800.0, 338.0, 122.0)
        );
    }
    /// Puts every such sign away for some seconds. For a script that presses the keys meanwhile.
    #[test]
    #[ignore = "needs somebody to press a key"]
    fn puts_it_away() {
        watch(true, None);
        for _ in 0..60 {
            light();
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("came {} of now {}", CAME.load(SeqCst), now());
        watch(false, None);
    }
}
