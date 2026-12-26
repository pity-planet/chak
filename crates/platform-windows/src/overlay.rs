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
pub(crate) struct Popup(pub HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: only the creating thread owns the window.
        if unsafe { DestroyWindow(self.0) }.is_err() {
            eprintln!("표시 창을 닫지 못했습니다.");
        }
    }
}
pub(crate) fn popup(r: Rect, style: u32, alpha: u8, pass: bool, text: &str) -> AppResult<Popup> {
    let [x, y, w, h] = crate::logic::adjust(r, r, r).ok_or_else(fail)?;
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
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
        );
        SetLayeredWindowAttributes(p.0, COLORREF(0), alpha, LWA_ALPHA).map_err(|_| fail())?;
        SetWindowPos(p.0, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW).map_err(|_| fail())?;
        Ok(p)
    }
}
pub(crate) fn pump() {
    // SAFETY: dedicated popup thread, dispatch only queued messages.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    std::thread::sleep(Duration::from_millis(12));
}
pub fn pressed() -> bool {
    // SAFETY: read only the current button state.
    unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) < 0 }
}
pub(crate) fn display() -> AppResult<Display> {
    // SAFETY: initialized point, no borrowed resources.
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).map_err(|_| fail())?;
        crate::displays::info(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)).ok_or_else(fail)
    }
}
static SERIAL: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
pub fn quiet() {
    SERIAL[2].fetch_add(1, Ordering::SeqCst);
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
        2,
        Duration::from_secs_f64(seconds.clamp(1., 3600.)),
        move || {
            let mut windows = vec![popup(r, 1 | 0x80, 245, true, &text)?];
            let width = w / labels.len().max(1) as f64;
            for (i, label) in labels.iter().enumerate() {
                let button = Rect::new(r.x + i as f64 * width, r.y + r.h, width - 1., 36. * d.scale);
                // SS_NOTIFY permits mouse hit testing. WS_EX_NOACTIVATE keeps the keyboard in the previous app.
                windows.push(popup(button, 1 | 0x100 | 0x200 | 0x80, 255, false, label)?);
            }
            Ok(windows)
        },
        Some(Box::new(answer)),
    )
}
pub(crate) fn meter(id: Option<&str>, level: f64) -> AppResult<()> {
    let d = match id {
        Some(id) => crate::displays::list()?.into_iter().find(|d| d.id == id).ok_or_else(fail)?,
        None => display()?,
    };
    let r = crate::logic::meter(d.work_area, d.scale, id.is_some());
    spawn(
        usize::from(id.is_some()),
        Duration::from_millis(900),
        move || {
            let mut panels = vec![popup(r, 4, 185, true, "")?];
            let h = (r.h * level.clamp(0., 1.)).round();
            if h >= 1. {
                panels.push(popup(Rect { y: r.y + r.h - h, h, ..r }, 6, 245, true, "")?);
            }
            Ok(panels)
        },
        None,
    )
}
fn spawn(
    index: usize,
    hold: Duration,
    make: impl FnOnce() -> AppResult<Vec<Popup>> + Send + 'static,
    answer: Option<Box<dyn Fn(usize) + Send>>,
) -> AppResult<()> {
    let serial = &SERIAL[index];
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
