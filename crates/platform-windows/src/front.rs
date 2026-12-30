//! Tells of every change of the app in front, by the system's own event and without looking again and again.

use ol_core::{AppError, AppResult};
use std::cell::RefCell;
use std::sync::{mpsc, Arc};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, EVENT_SYSTEM_FOREGROUND, MSG,
    WINEVENT_OUTOFCONTEXT,
};

pub type Listener = Arc<dyn Fn(i32) + Send + Sync>;

thread_local! {
    static TELL: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

extern "system" fn came(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    crate::windows::came(h);
    crate::veil::foreground_changed();
    let mut pid = 0;
    // SAFETY: a window handle from the system and a live output.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if let Some(pid) = i32::try_from(pid).ok().filter(|p| *p > 0) {
        TELL.with_borrow(|t| {
            if let Some(tell) = t {
                tell(pid);
            }
        });
    }
}

/// Listens for the rest of the app's life. The events arrive on a thread of their own that sleeps in between.
pub fn watch(listener: Listener) -> AppResult<()> {
    let failed = || AppError::internal("사용 중인 앱을 확인할 수 없습니다.");
    let (ready, started) = mpsc::channel();
    std::thread::Builder::new()
        .name("front".into())
        .spawn(move || {
            TELL.set(Some(listener));
            // SAFETY: no arguments; the handle is only looked at.
            crate::windows::came(unsafe { GetForegroundWindow() });
            // SAFETY: out-of-context events are delivered to this thread's message loop, which lives as long as the hook.
            unsafe {
                let event = EVENT_SYSTEM_FOREGROUND;
                let hook = SetWinEventHook(event, event, None, Some(came), 0, 0, WINEVENT_OUTOFCONTEXT);
                let ok = !hook.is_invalid();
                let _ = ready.send(ok);
                if ok {
                    let mut m = MSG::default();
                    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                        DispatchMessageW(&m);
                    }
                    let _ = UnhookWinEvent(hook);
                }
            }
        })
        .map_err(|_| failed())?;
    if started.recv().unwrap_or(false) {
        Ok(())
    } else {
        Err(failed())
    }
}
