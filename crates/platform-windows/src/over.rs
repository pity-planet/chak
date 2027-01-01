use ol_core::window::{Edge, Rect};

pub fn target(area: Rect, edge: Edge, width: f64) -> Rect {
    let width = width.min(area.w - 20.);
    let x = if edge == Edge::Left { area.x + 10. } else { area.x + area.w - width - 10. };
    Rect::new(x, area.y + 10., width, area.h - 20.)
}

pub fn ease(t: f64) -> f64 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}
pub fn frame(from: f64, to: f64, ms: u128, reduce: bool) -> f64 {
    if reduce || ms >= 200 {
        to
    } else {
        from + (to - from) * ease(ms as f64 / 200.)
    }
}

#[cfg(windows)]
pub use native::*;
#[cfg(windows)]
mod native {
    use super::*;
    use crate::{
        logic::adjust,
        windows::{check, frames, lookup, place, ready},
    };
    use ol_core::{AppError, AppResult};
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn denied() -> AppError {
        AppError::unsupported("이 앱은 Slide Over로 열 수 없습니다.")
    }
    pub fn topmost(id: &str) -> AppResult<bool> {
        let (h, _) = lookup(id)?;
        ready(h, id)?;
        // SAFETY: validated foreign window, read only.
        Ok(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0)
    }
    pub fn set_topmost(id: &str, on: bool) -> AppResult<()> {
        if topmost(id)? == on {
            return Ok(());
        }
        let (h, _) = lookup(id)?;
        // SAFETY: validated window, only changes stacking order.
        unsafe {
            SetWindowPos(
                h,
                Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        }
        .map_err(|e| {
            if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
                AppError::unsupported("관리자 권한으로 실행한 앱은 Slide Over로 열 수 없습니다.")
            } else {
                denied()
            }
        })?;
        // Some take a moment, and some keep to their own order. A card also comes to the front by itself, so that it can
        // be used all the same.
        for _ in 0..5 {
            if topmost(id)? == on {
                break;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        Ok(())
    }
    /// Whether there is such a window at all, also one that cannot be used right now.
    pub fn exists(id: &str) -> bool {
        crate::logic::Key::parse(id).is_some_and(|k| check(windows::Win32::Foundation::HWND(k.0 as _), id).is_ok())
    }
    /// Where a window is seen, unless it is gone or minimized. Quick, for whoever asks again and again.
    pub fn place_of(id: &str) -> Option<Rect> {
        let h = windows::Win32::Foundation::HWND(crate::logic::Key::parse(id)?.0 as _);
        // SAFETY: plain questions; one that is gone answers no.
        let there = unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
        there.then(|| frames(h)).flatten().map(|f| f.1)
    }
    pub fn moving(id: &str) -> bool {
        let Some(key) = crate::logic::Key::parse(id) else { return false };
        // SAFETY: query the owning thread without changing its input queue.
        unsafe {
            let thread = GetWindowThreadProcessId(windows::Win32::Foundation::HWND(key.0 as _), None);
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            thread != 0 && GetGUIThreadInfo(thread, &mut info).is_ok() && info.flags.contains(GUI_INMOVESIZE)
        }
    }
    pub fn on_caption(id: &str, x: i32, y: i32) -> bool {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        let Some(key) = crate::logic::Key::parse(id) else { return false };
        let point = LPARAM(((y as u16 as isize) << 16) | x as u16 as isize);
        let mut hit = 0;
        // SAFETY: WM_NCHITTEST takes packed coordinates and the result stays live until the call returns.
        unsafe {
            SendMessageTimeoutW(HWND(key.0 as _), WM_NCHITTEST, WPARAM(0), point, SMTO_ABORTIFHUNG, 40, Some(&mut hit));
        }
        hit as u32 == HTCAPTION
    }
    /// Above the others again, without the keyboard.
    pub fn raise(id: &str) {
        if let Ok((h, _)) = lookup(id) {
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            // SAFETY: validated window, only changes stacking order.
            let _ = unsafe { SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, how) };
        }
    }
    /// One that waits unseen goes below all others, or the system would choose it when another window is closed.
    pub fn rest(id: &str) -> AppResult<()> {
        set_topmost(id, false)?;
        let (h, _) = lookup(id)?;
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY: validated window, only changes stacking order.
        unsafe { SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, how) }.map_err(|_| denied())
    }
    /// Whether a button is held down on something that is neither this window nor of its app, nor ours, nor the taskbar.
    pub fn elsewhere(id: &str, (x, y): (i32, i32)) -> bool {
        use windows::Win32::Foundation::{HWND, POINT};
        let Some(card) = crate::logic::Key::parse(id).map(|k| HWND(k.0 as _)) else { return false };
        let pid = |h: HWND| {
            let mut pid = 0;
            // SAFETY: a live output; a window that is gone answers with zero.
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            pid
        };
        let mut class = [0; 64];
        // SAFETY: a live output of the size given; handles are only asked about.
        let (on, owner, framed) = unsafe {
            let on = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            GetClassNameW(on, &mut class);
            let style = GetWindowLongW(on, GWL_STYLE) as u32;
            (on, GetAncestor(on, GA_ROOTOWNER), style & WS_CAPTION.0 == WS_CAPTION.0)
        };
        let class = crate::displays::wide(&class);
        // Menus and lists of the app in the card belong to it. Another window of the same app does not, nor does the
        // desktop, which is a window of the Explorer.
        let own = pid(on) == pid(card) && !framed && !matches!(class.as_str(), "Progman" | "WorkerW");
        on != card
            && owner != card
            && !own
            && pid(on) != std::process::id()
            && !matches!(
                class.as_str(),
                "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "XamlExplorerHostIslandWindow"
                    | "TopLevelWindowForOverflowXamlIsland"
            )
    }
    /// Gives a window the size it has in Slide Over, beyond the screen. It may keep to a width of its own.
    pub fn prepare(id: &str, wanted: Rect, beyond: f64) -> AppResult<Rect> {
        let (_, w) = lookup(id)?;
        let fits = (w.bounds.w - wanted.w).abs() < 1. && (w.bounds.h - wanted.h).abs() < 1.;
        // One that waited has its size already.
        if fits && !w.minimized && !w.fullscreen {
            return Ok(w.bounds);
        }
        place(id, Rect { x: beyond, ..wanted })
    }
    /// Moves it there at once, on top of all others but below `rim`.
    pub fn seat(id: &str, to: Rect, rim: Option<isize>) -> AppResult<Rect> {
        let (h, _) = lookup(id)?;
        set_topmost(id, true)?;
        let (outer, visible) = frames(h).ok_or_else(denied)?;
        let [x, y, _, _] = adjust(Rect { w: visible.w, h: visible.h, ..to }, outer, visible).ok_or_else(denied)?;
        let after = rim.map_or(HWND_TOPMOST, |r| windows::Win32::Foundation::HWND(r as _));
        // SAFETY: validated window, a handle of ours, and no size.
        unsafe { SetWindowPos(h, Some(after), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) }
            .map_err(|_| denied())?;
        Ok(lookup(id)?.1.bounds)
    }
    pub fn slide(id: &str, area: Rect, edge: Edge, width: f64, show: bool, reduce: bool) -> AppResult<Rect> {
        let (h, w) = lookup(id)?;
        let left = edge == Edge::Left;
        let wanted = target(area, edge, width);
        let mut r = if show {
            let mut start = if w.resizable { wanted } else { Rect { w: w.bounds.w, h: w.bounds.h, ..wanted } };
            start.x = if left { area.x - start.w - 24. } else { area.x + area.w + 24. };
            if reduce {
                start.x = target(area, edge, start.w).x;
            }
            // One that waited has its size already. Making sure of that would take longer than the whole movement.
            let fits = (w.bounds.w - start.w).abs() < 1. && (w.bounds.h - start.h).abs() < 1.;
            let actual = if fits && !w.minimized && !w.fullscreen { start } else { place(id, start)? };
            set_topmost(id, true)?;
            actual
        } else {
            w.bounds
        };
        let from = r.x;
        let to = if show {
            if left {
                area.x + 10.
            } else {
                area.x + area.w - r.w - 10.
            }
        } else if left {
            area.x - r.w - 24.
        } else {
            area.x + area.w + 24.
        };
        let start = Instant::now();
        loop {
            let ms = start.elapsed().as_millis();
            r.x = frame(from, to, ms, reduce);
            check(h, id)?;
            let (outer, visible) = frames(h).ok_or_else(denied)?;
            let [x, y, _, _] = adjust(r, outer, visible).ok_or_else(denied)?;
            // SAFETY: identity checked each frame and DWM offsets included.
            unsafe {
                SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)
            }
            .map_err(|_| denied())?;
            if reduce || ms >= 200 {
                break;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        let actual = lookup(id)?.1.bounds;
        if (actual.x - to).abs() > 3. || (actual.y - r.y).abs() > 3. {
            return Err(denied());
        }
        Ok(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sides() {
        let area = Rect::new(-1600., 30., 1600., 900.);
        assert_eq!(target(area, Edge::Left, 400.), Rect::new(-1590., 40., 400., 880.));
        assert_eq!(target(area, Edge::Right, 400.).x, -410.);
        assert_eq!(target(area, Edge::Right, 2000.).w, 1580.);
    }
    #[test]
    fn timing() {
        assert_eq!(ease(-1.), 0.);
        assert_eq!(ease(2.), 1.);
        assert_eq!(frame(800., 0., 100, false), 100.);
        assert_eq!(frame(0., 800., 0, true), 800.);
        assert_eq!(frame(0., 800., 210, false), 800.);
    }
}
