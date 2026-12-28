//! A bottom-level window. Explorer owns the desktop and its icons.
use ol_core::{window::Rect, AppError, AppResult};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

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
        SetLayeredWindowAttributes(window, Default::default(), 255, LWA_ALPHA).map_err(|_| failed())?;
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED;
        SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, how).map_err(|_| failed())?;
        // An unseen frame around it would leave a rim of the wallpaper.
        crate::overlay::put(hwnd, area).map_err(|_| failed())
    }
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
