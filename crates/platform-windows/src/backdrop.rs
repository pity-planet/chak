//! A bottom-level window. Explorer owns the desktop and its icons.
use ol_core::{window::Rect, AppError, AppResult};
use windows::Win32::{
    Foundation::{HANDLE, HWND},
    UI::WindowsAndMessaging::*,
};

mod remote;
pub use remote::{automation, Remote};

pub fn show(hwnd: isize, area: Rect) -> AppResult<()> {
    let window = HWND(hwnd as _);
    let failed = || AppError::internal("음악 배경화면을 표시하지 못했습니다.");
    // SAFETY: These calls take an opaque window handle, no borrowed pointers.
    // Only GWL_EXSTYLE is accessed, never the window procedure.
    unsafe {
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let wanted = style | (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0;
        SetWindowLongW(window, GWL_EXSTYLE, wanted as i32);
        if GetWindowLongW(window, GWL_EXSTYLE) as u32 & wanted != wanted {
            return Err(failed());
        }
        // It fills the screen, and Windows would take it for an app in full screen and keep a hidden taskbar away. This is
        // the mark the system has for windows that are none.
        SetPropW(window, windows::core::w!("NonRudeHWND"), Some(HANDLE(1 as _))).map_err(|_| failed())?;
        SetLayeredWindowAttributes(
            window,
            Default::default(),
            if IsWindowVisible(window).as_bool() { 255 } else { 0 },
            LWA_ALPHA,
        )
        .map_err(|_| failed())?;
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED;
        SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, how).map_err(|_| failed())?;
        // An unseen frame around it would leave a rim of the wallpaper.
        crate::overlay::put(hwnd, area).map_err(|_| failed())
    }
}

/// Whether enough of it is to be seen for anybody to look at it: of places spread over it, those that no window covers.
pub fn is_seen(hwnd: isize) -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    const PLACES: (usize, usize) = (18, 11);
    struct Look {
        own: isize,
        free: Vec<(f64, f64)>,
    }
    /// From the front to the back, until ours comes or nothing of it is free any more.
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: handed over below for the length of the call.
        let look = unsafe { &mut *(l.0 as *mut Look) };
        if h.0 as isize == look.own {
            return false.into();
        }
        // SAFETY: plain questions about a window, with a live output of the size that is told.
        let covers = unsafe {
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            // One that may be seen through covers nothing for sure.
            let clear = GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 != 0;
            IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && cloaked == 0 && !clear
        };
        if covers {
            if let Some((_, r)) = crate::windows::frames(h) {
                look.free.retain(|p| !(r.x <= p.0 && p.0 < r.x + r.w && r.y <= p.1 && p.1 < r.y + r.h));
            }
        }
        (!look.free.is_empty()).into()
    }
    let Some((r, _)) = crate::windows::frames(HWND(hwnd as _)) else { return true };
    let at = |i: usize, n: usize, from: f64, long: f64| from + long * (i as f64 + 0.5) / n as f64;
    let free = (0..PLACES.0 * PLACES.1)
        .map(|i| (at(i % PLACES.0, PLACES.0, r.x, r.w), at(i / PLACES.0, PLACES.1, r.y, r.h)))
        .collect();
    let mut look = Look { own: hwnd, free };
    // SAFETY: the function above, and what it writes into lives until it is done. It ends early on purpose.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut look as isize)) };
    // A strip beside a window is no picture yet.
    look.free.len() * 25 > PLACES.0 * PLACES.1
}

pub fn opacity(hwnd: isize, level: u8) {
    // SAFETY: the wallpaper owns this layered HWND; a closed handle fails.
    let _ = unsafe { SetLayeredWindowAttributes(HWND(hwnd as _), Default::default(), level, LWA_ALPHA) };
}
pub fn hide(hwnd: isize) -> AppResult<()> {
    // SAFETY: The handle is opaque and SetWindowPos validates it. No pointers are passed.
    unsafe {
        SetWindowPos(
            HWND(hwnd as _),
            None,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        )
    }
    .map_err(|_| AppError::internal("음악 배경화면을 숨기지 못했습니다."))
}

/// The backdrop itself remains click-through. Only report a press made on the desktop.
pub fn desktop_pointer(hwnd: isize, held: bool) -> Option<(i32, i32, bool)> {
    use windows::Win32::{
        Foundation::POINT,
        UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
    };
    // SAFETY: borrowed window handles, local output buffers. No messages are sent to Explorer.
    unsafe {
        let down = GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0;
        if !held && !down {
            return None;
        }
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        if !held {
            let hit = WindowFromPoint(pt);
            let mut name = [0; 64];
            let len = GetClassNameW(hit, &mut name);
            let class = String::from_utf16_lossy(&name[..len as usize]);
            if !matches!(class.as_str(), "Progman" | "WorkerW" | "SysListView32") {
                return None;
            }
            let root = GetAncestor(hit, GA_ROOT);
            let len = GetClassNameW(root, &mut name);
            if !matches!(String::from_utf16_lossy(&name[..len as usize]).as_str(), "Progman" | "WorkerW") {
                return None;
            }
        }
        let mut bounds = windows::Win32::Foundation::RECT::default();
        GetWindowRect(HWND(hwnd as _), &mut bounds).ok()?;
        Some((pt.x - bounds.left, pt.y - bounds.top, down))
    }
}
