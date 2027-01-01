use ol_core::{
    window::{Display, Rect},
    AppError, AppResult,
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
fn fail() -> AppError {
    AppError::internal("화면 위에 표시할 창을 만들지 못했습니다.")
}
pub(crate) struct Popup(pub HWND, Option<HFONT>);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: only the creating thread owns the window.
        if unsafe { DestroyWindow(self.0) }.is_err() {
            eprintln!("표시 창을 닫지 못했습니다.");
        }
        if let Some(font) = self.1 {
            // SAFETY: the static control no longer uses this private font.
            unsafe {
                let _ = DeleteObject(font.into());
            }
        }
    }
}
pub(crate) fn popup(r: Rect, style: u32, alpha: u8, pass: bool, text: &str) -> AppResult<Popup> {
    surface(r, style, alpha, pass, text, true)
}

pub(crate) fn surface(r: Rect, style: u32, alpha: u8, pass: bool, text: &str, top: bool) -> AppResult<Popup> {
    let [x, y, w, h] = crate::logic::adjust(r, r, r).ok_or_else(fail)?;
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if top {
        ex |= WS_EX_TOPMOST;
    }
    if pass {
        ex |= WS_EX_TRANSPARENT;
    }
    // SAFETY: predefined STATIC class copies title, no pointers retained.
    unsafe {
        let p = Popup(
            CreateWindowExW(
                ex,
                windows::core::w!("STATIC"),
                &HSTRING::from(text),
                WS_POPUP | WINDOW_STYLE(style),
                x,
                y,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .map_err(|_| fail())?,
            None,
        );
        SetLayeredWindowAttributes(p.0, COLORREF(0), alpha, LWA_ALPHA).map_err(|_| fail())?;
        if top {
            SetWindowPos(p.0, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW).map_err(|_| fail())?;
        }
        Ok(p)
    }
}
/// Puts a window of ours so that what can be seen of it fills the place. A window that can be resized has an unseen
/// frame around it, and on a screen with another scale both change once it has arrived there.
pub fn put(hwnd: isize, to: Rect) -> AppResult<()> {
    let h = HWND(hwnd as _);
    for _ in 0..2 {
        let (outer, visible) = crate::windows::frames(h).ok_or_else(fail)?;
        if visible.distance(&to) < 1. {
            break;
        }
        let [x, y, width, height] = crate::logic::adjust(to, outer, visible).ok_or_else(fail)?;
        // SAFETY: our own window; neither its order nor the focus changes.
        unsafe { SetWindowPos(h, None, x, y, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER) }
            .map_err(|_| fail())?;
    }
    Ok(())
}
/// Where what can be seen of a window is.
pub fn place(hwnd: isize) -> Option<Rect> {
    crate::windows::frames(HWND(hwnd as _)).map(|f| f.1)
}
/// Shows a window of ours above all others and leaves the keyboard where it is.
pub fn show(hwnd: isize) -> AppResult<()> {
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    // SAFETY: our own window, and no pointers.
    unsafe { SetWindowPos(HWND(hwnd as _), Some(HWND_TOPMOST), 0, 0, 0, 0, how) }.map_err(|_| fail())
}
pub fn hide(hwnd: isize) {
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_HIDEWINDOW;
    // SAFETY: as above.
    let _ = unsafe { SetWindowPos(HWND(hwnd as _), None, 0, 0, 0, 0, how) };
}
/// A piece of a window that takes clicks, in its own pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Box(Rect),
    Round(Rect),
}
/// Lets nobody draw a frame on a clear window. The system does so as soon as a window is cut, also on one without any
/// decorations, because it keeps the style of an ordinary one. Runs on the thread of the window.
pub fn bare(hwnd: isize) {
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    extern "system" fn quiet(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        // Drawing a caption and a frame, which the themes ask for by messages without a name.
        const CAPTION: u32 = 0xAE;
        const FRAME: u32 = 0xAF;
        match m {
            WM_NCPAINT | CAPTION | FRAME => LRESULT(0),
            // SAFETY: handed on as it came. Minus one tells the system not to draw the caption anew.
            WM_NCACTIVATE => unsafe { DefSubclassProc(h, m, w, LPARAM(-1)) },
            // SAFETY: handed on as it came.
            _ => unsafe { DefSubclassProc(h, m, w, l) },
        }
    }
    // SAFETY: a static function, on our own window.
    let _ = unsafe { SetWindowSubclass(HWND(hwnd as _), Some(quiet), 1, 0) };
}
/// Takes the frame off a clear window for good, for one that is given the keyboard: the system would draw it then. On the
/// thread of the window.
pub fn frameless(hwnd: isize) {
    let h = HWND(hwnd as _);
    let frame = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // SAFETY: our own window, plain numbers.
    unsafe {
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, (style & !frame.0 | WS_POPUP.0) as i32);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, how);
    }
    bare(hwnd);
}
/// All of a window.
pub fn whole(hwnd: isize) {
    let mut r = RECT::default();
    // SAFETY: a live output.
    if unsafe { GetWindowRect(HWND(hwnd as _), &mut r) }.is_ok() {
        let r = crate::displays::rect(r);
        // Room to grow by hand until it is cut again.
        cut(hwnd, &[Spot::Box(Rect::new(0., 0., r.w.max(8192.), r.h.max(8192.)))]);
    }
}
/// A clear window still takes every click on it. Outside of these pieces it is not there at all.
pub fn cut(hwnd: isize, spots: &[Spot]) {
    let make = |s: &Spot| {
        let (Spot::Box(r) | Spot::Round(r)) = s;
        let [x, y, w, h] = [r.x.floor(), r.y.floor(), (r.x + r.w).ceil(), (r.y + r.h).ceil()].map(|v| v as i32);
        // SAFETY: plain numbers.
        unsafe {
            match s {
                Spot::Box(_) => CreateRectRgn(x, y, w, h),
                Spot::Round(_) => CreateEllipticRgn(x, y, w, h),
            }
        }
    };
    // SAFETY: the region belongs to the system once the window has it; the pieces are given back here.
    unsafe {
        let mut all = None;
        for s in spots {
            let piece = make(s);
            match all {
                None => all = Some(piece),
                Some(a) => {
                    CombineRgn(Some(a), Some(a), Some(piece), RGN_OR);
                    let _ = DeleteObject(piece.into());
                }
            }
        }
        SetWindowRgn(HWND(hwnd as _), all, false);
    }
}
/// Gives a window of ours the keyboard, also where the person has pressed nothing of ours just before.
pub fn front(hwnd: isize) -> bool {
    crate::windows::to_front(HWND(hwnd as _))
}
/// The window that has the keyboard now.
pub fn in_front() -> isize {
    // SAFETY: no pointers.
    unsafe { GetForegroundWindow().0 as isize }
}
/// Hands the keyboard back to the window that had it. One of ours gives way to the app the person was in.
pub fn back_to(before: isize) {
    let mut pid = 0;
    // SAFETY: only looks the window up.
    unsafe { GetWindowThreadProcessId(HWND(before as _), Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        give_back();
    } else {
        front(before);
    }
}
/// The window of another app that was in front before gets the keyboard again, if one of ours has it now.
pub fn give_back() {
    crate::windows::give_back();
}
/// The same for a panel that goes, unless a window of ours that is no panel is in front.
pub fn give_back_from_panel() {
    crate::windows::give_back_from_panel();
}
pub(crate) fn pump() {
    drain();
    std::thread::sleep(Duration::from_millis(12));
}
/// Takes what waits for this thread, and does not wait itself.
pub(crate) fn drain() {
    // SAFETY: dedicated popup thread, dispatch only queued messages.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}
pub fn pressed() -> bool {
    // SAFETY: read only the current button state.
    unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) < 0 }
}
/// Whether a button of the mouse is down somewhere beside a window.
pub fn at_point(hwnd: isize, x: i32, y: i32) -> bool {
    // SAFETY: hit test only. WebView child windows belong to the same root.
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT).0 as isize == hwnd }
}

pub fn pressed_outside(hwnd: isize) -> bool {
    let (mut p, mut r) = (POINT::default(), RECT::default());
    // SAFETY: live outputs, and reads of the state of the buttons.
    unsafe {
        let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|b| GetAsyncKeyState(b.0.into()) < 0);
        down && GetCursorPos(&mut p).is_ok()
            && GetWindowRect(HWND(hwnd as _), &mut r).is_ok()
            && !PtInRect(&r, p).as_bool()
    }
}
pub(crate) fn display() -> AppResult<Display> {
    // SAFETY: initialized point, no borrowed resources.
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).map_err(|_| fail())?;
        crate::displays::info(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)).ok_or_else(fail)
    }
}
static SERIAL: AtomicU64 = AtomicU64::new(0);
pub fn quiet() {
    SERIAL.fetch_add(1, Ordering::SeqCst);
}
fn alarm_label(r: Rect, k: f64, text: &str, button: bool) -> AppResult<Popup> {
    let style = if button { 0x100 | 0x200 } else { 0 };
    let mut control = popup(r, 1 | 0x80 | style, if button { 255 } else { 245 }, !button, text)?;
    crate::typography::round(control.0, r.w.round() as i32, r.h.round() as i32, k);
    // SAFETY: WM_SETFONT borrows the font until the control is destroyed.
    unsafe {
        let font = CreateFontW(
            -(13. * k).round() as i32,
            0,
            0,
            0,
            500,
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
        if !font.is_invalid() {
            control.1 = Some(font);
            SendMessageW(control.0, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
    }
    Ok(control)
}
pub fn alarm(
    text: String,
    seconds: f64,
    labels: Vec<String>,
    answer: impl Fn(usize) + Send + 'static,
) -> AppResult<()> {
    let d = display()?;
    let a = d.work_area;
    let w = (380. * d.scale).min(a.w);
    let r = Rect::new(a.x + (a.w - w) / 2., a.y + 16. * d.scale, w, 90. * d.scale);
    if !seconds.is_finite() {
        return Err(fail());
    }
    spawn(
        if seconds > 3600. { Duration::MAX } else { Duration::from_secs_f64(seconds.clamp(1., 3600.)) },
        move || {
            let mut windows = vec![alarm_label(r, d.scale, &text, false)?];
            let width = w / labels.len().max(1) as f64;
            for (i, label) in labels.iter().enumerate() {
                let button = Rect::new(r.x + i as f64 * width, r.y + r.h, width - 1., 36. * d.scale);
                // SS_NOTIFY permits mouse hit testing. WS_EX_NOACTIVATE keeps the keyboard in the previous app.
                windows.push(alarm_label(button, d.scale, label, true)?);
            }
            Ok(windows)
        },
        Some(Box::new(answer)),
    )
}
fn spawn(
    hold: Duration,
    make: impl FnOnce() -> AppResult<Vec<Popup>> + Send + 'static,
    answer: Option<Box<dyn Fn(usize) + Send>>,
) -> AppResult<()> {
    let serial = &SERIAL;
    let token = serial.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let Ok(windows) = make() else {
                return;
            };
            if tx.send(()).is_err() {
                return;
            }
            let mut down = None;
            let start = Instant::now();
            while start.elapsed() < hold && serial.load(Ordering::SeqCst) == token {
                // SAFETY: only messages addressed to our own button windows can select an answer.
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        if let Some(answer) = &answer {
                            let hit = windows.iter().skip(1).position(|w| w.0 == msg.hwnd);
                            if msg.message == WM_LBUTTONDOWN {
                                down = hit;
                            }
                            if msg.message == WM_LBUTTONUP && hit == down.take() {
                                if let Some(i) = hit.filter(|_| serial.load(Ordering::SeqCst) == token) {
                                    answer(i);
                                    return;
                                }
                            }
                        }
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(12));
            }
        })
        .map_err(|_| fail())?;
    rx.recv_timeout(Duration::from_millis(500)).map_err(|_| fail())
}
