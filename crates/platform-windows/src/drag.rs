//! Notices when the person drags a window by its title bar. Windows itself says when that begins and ends; in between only
//! the pointer is looked at.

use ol_core::AppResult;
use std::cell::RefCell;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    Began,
    /// The pointer, in pixels of the screens.
    Moved(f64, f64),
    Ended(f64, f64),
}
pub type DragListener = Arc<dyn Fn(Drag) + Send + Sync>;

thread_local! {
    static TELL: RefCell<Option<(DragListener, Arc<AtomicBool>)>> = const { RefCell::new(None) };
}
static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);

fn pointer() -> (f64, f64) {
    let mut p = POINT::default();
    // SAFETY: a live output.
    let _ = unsafe { GetCursorPos(&mut p) };
    (f64::from(p.x), f64::from(p.y))
}
extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    TELL.with_borrow(|t| {
        let Some((tell, going)) = t else { return };
        let (x, y) = pointer();
        if event == EVENT_SYSTEM_MOVESIZESTART {
            tell(Drag::Began);
            going.store(true, Ordering::SeqCst);
            let (tell, going) = (tell.clone(), going.clone());
            std::thread::spawn(move || {
                let mut last = (x, y);
                while going.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(25));
                    let now = pointer();
                    if now != last && going.load(Ordering::SeqCst) {
                        last = now;
                        tell(Drag::Moved(now.0, now.1));
                    }
                }
            });
        } else if going.swap(false, Ordering::SeqCst) {
            tell(Drag::Ended(x, y));
        }
    });
}
/// Windows has a habit of its own at the edges. While ours is on, that one rests. A helper gives it back however this app
/// ends; it was on before, or it is not touched at all.
const GUARD: &str = "--snap-guard";
static HELPER: Mutex<Option<Child>> = Mutex::new(None);
fn habit() -> bool {
    let mut on = windows::core::BOOL(0);
    // SAFETY: a live output of the size the system expects.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETDOCKMOVING, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && on.as_bool()
}
fn set_habit(on: bool) {
    // SAFETY: a plain flag, and nothing is written to the settings of the person.
    let _ = unsafe {
        SystemParametersInfoW(SPI_SETDOCKMOVING, u32::from(on), None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
}
fn rest_habit(rest: bool) {
    let mut helper = HELPER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(mut g) = helper.take() {
        let _ = g.kill();
        let _ = g.wait();
        set_habit(true);
    }
    if !rest || !habit() {
        return;
    }
    let made = std::env::current_exe().and_then(|exe| {
        Command::new(exe).arg(GUARD).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    });
    if let Ok(g) = made {
        *helper = Some(g);
        set_habit(false);
    }
}
/// The helper that never becomes an app.
pub fn guard() -> bool {
    if std::env::args().nth(1).as_deref() != Some(GUARD) {
        return false;
    }
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    set_habit(true);
    true
}

/// `None` stops listening.
pub fn watch(listener: Option<DragListener>) -> AppResult<()> {
    let old = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some((id, thread)) = old {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
    rest_habit(listener.is_some());
    let Some(listener) = listener else { return Ok(()) };
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        TELL.set(Some((listener, Arc::default())));
        let (a, b) = (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND);
        // SAFETY: events arrive on the loop of this thread, which lives as long as the hook.
        unsafe {
            let hook =
                SetWinEventHook(a, b, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let _ = ready.send(GetCurrentThreadId());
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            let _ = UnhookWinEvent(hook);
        }
    });
    if let Ok(id) = started.recv_timeout(Duration::from_secs(3)) {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, thread));
    }
    Ok(())
}
