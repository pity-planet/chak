//! Puts the light of a screen out while the computer goes on. Telling Windows to switch the screen off is no way to do it:
//! computers of today take that as going to sleep, stop everything and lock. So the screen is covered with black in all
//! its points. On a screen whose points shine themselves that is the same as off; behind others a light goes on burning,
//! as low as it goes. While it is dark nothing may put the computer to sleep because nobody seems to be there.

use ol_core::window::Rect;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What was pressed to call for it must not end it at once.
const DEAF: Duration = Duration::from_millis(400);

thread_local! {
    static LIT: Cell<bool> = const { Cell::new(false) };
    static BEGAN: Cell<Option<Instant>> = const { Cell::new(None) };
}
static ON: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

pub fn is_on() -> bool {
    ON.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|e| !e.load(SeqCst))
}
/// Light again.
pub fn end() {
    if let Some(e) = ON.lock().unwrap_or_else(PoisonError::into_inner).take() {
        e.store(true, SeqCst);
    }
}

fn light() {
    if BEGAN.get().is_some_and(|b| b.elapsed() > DEAF) {
        LIT.set(true);
    }
}
extern "system" fn window(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            light();
            LRESULT(0)
        }
        // No pointer: it would be the only thing that shines.
        WM_SETCURSOR => {
            // SAFETY: plain call.
            unsafe { SetCursor(None) };
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // SAFETY: handed on as it came.
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}
extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && [WM_KEYDOWN, WM_SYSKEYDOWN].contains(&(w.0 as u32)) {
        light();
        // The key that brings the light back does nothing else.
        return LRESULT(1);
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Keeps the computer and its screen awake for as long as it is there.
struct Awake(windows::Win32::Foundation::HANDLE);
impl Awake {
    fn new() -> Option<Self> {
        let mut why: Vec<u16> = "화면을 어둡게 해 두었습니다".encode_utf16().chain([0]).collect();
        let how = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_mut_ptr()) },
        };
        // SAFETY: the text outlives the call, which copies it; the handle is closed below.
        unsafe {
            let h = PowerCreateRequest(&how).ok()?;
            let _ = PowerSetRequest(h, PowerRequestDisplayRequired);
            let _ = PowerSetRequest(h, PowerRequestSystemRequired);
            Some(Self(h))
        }
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: ours, closed once. Its wishes end with it.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Covers this screen. Any press of a button on it ends it, and any key where it is the only screen. `gone` hears when
/// it is light again, and whether the person has pressed something for it.
pub fn begin(screen: Rect, only: bool, gone: impl FnOnce(bool) + Send + 'static) {
    let over = Arc::new(AtomicBool::new(false));
    if let Some(old) = ON.lock().unwrap_or_else(PoisonError::into_inner).replace(over.clone()) {
        old.store(true, SeqCst);
    }
    std::thread::spawn(move || {
        LIT.set(false);
        BEGAN.set(Some(Instant::now()));
        let _awake = Awake::new();
        // SAFETY: a static function and a window of this thread, both taken away before it ends.
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window),
                hInstance: module.into(),
                lpszClassName: w!("ChakDark"),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassW(&class);
            let [x, y, wide, tall] = [screen.x, screen.y, screen.w, screen.h].map(|v| v.round() as i32);
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let made = CreateWindowExW(
                ex,
                class.lpszClassName,
                w!(""),
                WS_POPUP,
                x,
                y,
                wide,
                tall,
                None,
                None,
                Some(module.into()),
                None,
            );
            let Ok(h) = made else {
                over.store(true, SeqCst);
                return gone(true);
            };
            let keys =
                only.then(|| SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0).ok()).flatten();
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let mut looks = 0;
            while !over.load(SeqCst) && !LIT.get() {
                // Whatever came up meanwhile, such as a notice, goes below it again.
                if looks % 25 == 0 {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
                }
                if looks == 1 {
                    // It is asked which pointer belongs here only once the pointer has moved, if only to where it is.
                    let mut p = POINT::default();
                    if GetCursorPos(&mut p).is_ok() {
                        let _ = SetCursorPos(p.x + if p.x > x { -1 } else { 1 }, p.y);
                        crate::overlay::drain();
                        let _ = SetCursorPos(p.x, p.y);
                    }
                }
                looks += 1;
                crate::overlay::drain();
                MsgWaitForMultipleObjectsEx(None, 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            if let Some(k) = keys {
                let _ = UnhookWindowsHookEx(k);
            }
            let _ = DestroyWindow(h);
        }
        over.store(true, SeqCst);
        gone(LIT.get());
    });
}
