//! Every press of a mouse button while something waits for one. Looking at the buttons now and then misses a tap on a
//! trackpad, which is over in a few milliseconds.

use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Where the last press was that nobody has asked for yet.
static LAST: Mutex<Option<(i32, i32)>> = Mutex::new(None);
fn last() -> std::sync::MutexGuard<'static, Option<(i32, i32)>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}
extern "system" fn on_event(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        // SAFETY: valid for the length of the call, as the system promises for this hook.
        let e = unsafe { *(l.0 as *const MSLLHOOKSTRUCT) };
        *last() = Some((e.pt.x, e.pt.y));
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, w, l) }
}
/// Listens as long as it is kept.
pub struct Presses(Option<(u32, JoinHandle<()>)>);
impl Presses {
    pub fn listen() -> Self {
        last().take();
        let (ready, started) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            // SAFETY: a static function; the hook lives as long as the loop of this thread and is taken away after it.
            unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_event), Some(module.into()), 0);
                let _ = ready.send(GetCurrentThreadId());
                let Ok(hook) = hook else { return };
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    DispatchMessageW(&m);
                }
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        Self(started.recv_timeout(Duration::from_secs(2)).ok().map(|id| (id, thread)))
    }
    /// The press since the last question.
    pub fn take(&self) -> Option<(i32, i32)> {
        last().take()
    }
}
impl Drop for Presses {
    fn drop(&mut self) {
        if let Some((id, thread)) = self.0.take() {
            // SAFETY: only asks that thread to leave its loop.
            let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = thread.join();
        }
    }
}
