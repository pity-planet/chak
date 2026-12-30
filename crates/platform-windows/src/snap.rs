//! Beside the layouts that Windows shows at the button that makes a window large: one more place to send it to. Windows
//! lets nobody into its own window, so ours stands right below it, and goes when that goes.

use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Send = Arc<dyn Fn(String) + std::marker::Send + Sync>;
static SEND: Mutex<Option<Send>> = Mutex::new(None);
const GOES: usize = 1;
thread_local! {
    static OURS: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static LAYOUTS: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static MEANT: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}
fn is_layouts(h: HWND) -> bool {
    let mut b = [0u16; 64];
    // SAFETY: a plain question into a buffer of ours.
    let n = unsafe { GetClassNameW(h, &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n]) == "XamlExplorerHostIslandWindow"
}
/// The window whose large button is under the pointer.
fn at_button() -> Option<HWND> {
    // SAFETY: plain questions; a window that does not answer in time is left alone.
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        let place = LPARAM(((p.y as u16 as isize) << 16) | p.x as u16 as isize);
        let mut said = 0usize;
        SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), place, SMTO_ABORTIFHUNG, 120, Some(&mut said));
        // Apps that know nothing of fine screens count in other points; for them the place in the window has to do.
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        let k = f64::from(GetDpiForSystem().max(96)) / 96.0;
        let near = f64::from(p.y - r.top) < 48.0 * k && f64::from(r.right - p.x) < 170.0 * k;
        (said as u32 == HTMAXBUTTON || near).then_some(h)
    }
}
unsafe extern "system" fn heard(_: HWINEVENTHOOK, e: u32, h: HWND, o: i32, _: i32, _: u32, _: u32) {
    if o != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    // SAFETY: windows of this thread, and plain questions about another one.
    unsafe {
        if e == EVENT_OBJECT_UNCLOAKED && is_layouts(h) {
            let Some(meant) = at_button() else { return };
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() || r.right - r.left < 200 {
                return;
            }
            LAYOUTS.set(h);
            MEANT.set(meant);
            let me = OURS.get();
            let _ = KillTimer(Some(me), GOES);
            let k = f64::from(GetDpiForWindow(h)).max(96.0) / 96.0;
            let (wide, high) = (r.right - r.left, (40.0 * k) as i32);
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(me, Some(HWND_TOPMOST), r.left, r.bottom + (6.0 * k) as i32, wide, high, how);
            crate::typography::round(me, wide, high, k);
            let _ = InvalidateRect(Some(me), None, true);
        } else if matches!(e, EVENT_OBJECT_CLOAKED | EVENT_OBJECT_HIDE) && h == LAYOUTS.get() {
            // Time enough to come over to it.
            SetTimer(Some(OURS.get()), GOES, 650, None);
        }
    }
}
unsafe extern "system" fn on_ours(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: a window of this thread, and handles that are given back here.
    unsafe {
        match m {
            WM_TIMER => {
                let (mut p, mut r) = (POINT::default(), RECT::default());
                let _ = (GetCursorPos(&mut p), GetWindowRect(h, &mut r));
                if PtInRect(&r, p).as_bool() {
                    return LRESULT(0);
                }
                let _ = KillTimer(Some(h), GOES);
                let _ = ShowWindow(h, SW_HIDE);
                return LRESULT(0);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP => {
                let _ = ShowWindow(h, SW_HIDE);
                let id = crate::windows::id_of(MEANT.get());
                let send = SEND.lock().unwrap_or_else(PoisonError::into_inner).clone();
                if let (Some(id), Some(send)) = (id, send) {
                    std::thread::spawn(move || send(id));
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let ground = CreateSolidBrush(COLORREF(0x002b_2b2b));
                FillRect(dc, &r, ground);
                let _ = DeleteObject(ground.into());
                let high = -(14 * GetDpiForWindow(h) as i32 / 96);
                let font = CreateFontW(
                    high,
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    crate::typography::face(),
                );
                let old = SelectObject(dc, font.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00ff_ffff));
                let mut text: Vec<u16> = "Slide Over로 보내기".encode_utf16().collect();
                DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(dc, old);
                let _ = DeleteObject(font.into());
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, wp, l)
    }
}
/// Listens for as long as the app runs.
pub fn watch(send: Send) {
    if SEND.lock().unwrap_or_else(PoisonError::into_inner).replace(send).is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("snap".into()).spawn(|| {
        // SAFETY: a window and a hook of this thread, which has the loop they need.
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            let name = w!("ChakSnap");
            let c = WNDCLASSW {
                lpfnWndProc: Some(on_ours),
                hInstance: module.into(),
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&c);
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let Ok(me) = CreateWindowExW(ex, name, name, WS_POPUP, 0, 0, 10, 10, None, None, None, None) else {
                return;
            };
            let (dark, round) = (1i32, DWMWCP_ROUND);
            let _ = DwmSetWindowAttribute(me, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
            let _ = DwmSetWindowAttribute(me, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            OURS.set(me);
            for (a, b) in [(EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)] {
                SetWinEventHook(a, b, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        }
    });
}
