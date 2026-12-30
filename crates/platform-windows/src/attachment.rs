//! Physical edges for attached windows. rcWork may be old, or deliberately unchanged during auto-hide.
use ol_core::window::{Display, Rect};
use std::sync::{
    mpsc::{sync_channel, SyncSender},
    OnceLock,
};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{
            Accessibility::*,
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};

fn room(f: Rect, bar: Rect, shown: bool) -> Rect {
    let (x, y) = (bar.x.max(f.x), bar.y.max(f.y));
    let (right, bottom) = ((bar.x + bar.w).min(f.x + f.w), (bar.y + bar.h).min(f.y + f.h));
    if !shown || right <= x || bottom <= y {
        return f;
    }
    // Explorer leaves a one or two pixel reveal strip.
    if bar.h > bar.w {
        if right - x <= 2. || bottom - y < f.h / 2. {
            return f;
        }
        if x - f.x <= f.x + f.w - right {
            Rect::new(right, f.y, f.x + f.w - right, f.h)
        } else {
            Rect::new(f.x, f.y, x - f.x, f.h)
        }
    } else {
        if bottom - y <= 2. || right - x < f.w / 2. {
            return f;
        }
        if y - f.y <= f.y + f.h - bottom {
            Rect::new(f.x, bottom, f.w, f.y + f.h - bottom)
        } else {
            Rect::new(f.x, f.y, f.w, y - f.y)
        }
    }
}

pub fn attached(mut d: Display) -> Display {
    d.work_area = visible_room(d.frame);
    d
}
pub fn visible_room(frame: Rect) -> Rect {
    for h in crate::veil::bars() {
        let Some((mut b, m)) = crate::veil::places(h) else { continue };
        if crate::displays::rect(m.rcMonitor) != frame {
            continue;
        }
        // SAFETY: read-only shell queries. The window region is relative to the outer frame.
        unsafe {
            let mut clip = RECT::default();
            if GetWindowRgnBox(h, &mut clip) != RGN_ERROR {
                b.right = b.left + clip.right;
                b.bottom = b.top + clip.bottom;
                b.left += clip.left;
                b.top += clip.top;
            }
            let mut alpha = 255;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
            let transparent = GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && flags.contains(LWA_ALPHA)
                && alpha == 0;
            return room(frame, crate::displays::rect(b), IsWindowVisible(h).as_bool() && !transparent);
        }
    }
    frame
}
static WAKE: OnceLock<SyncSender<()>> = OnceLock::new();
pub(crate) fn changed() {
    if let Some(tx) = WAKE.get() {
        let _ = tx.try_send(());
    }
}
static CREATED: OnceLock<u32> = OnceLock::new();
extern "system" fn broadcast(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if matches!(m, WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED) || Some(&m) == CREATED.get() {
        changed();
    }
    // SAFETY: unmodified subclass arguments.
    unsafe { DefSubclassProc(h, m, w, l) }
}
extern "system" fn event(_: HWINEVENTHOOK, e: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != 0 || h.0.is_null() {
        return;
    }
    let mut name = [0; 64];
    // SAFETY: bounded class lookup, no Explorer handle is retained.
    let n = unsafe { GetClassNameW(h, &mut name) };
    if matches!(crate::displays::wide(&name).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
        || (e == EVENT_OBJECT_DESTROY && n == 0)
    {
        changed();
    }
}
/// One message loop for the lifetime of the host. Coalesce queued moves without polling.
pub fn watch(refresh: impl Fn(Vec<Display>) + Send + 'static) {
    let (tx, rx) = sync_channel(1);
    if WAKE.set(tx).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let mut last = Vec::new();
        while rx.recv().is_ok() {
            let Ok(displays) = crate::displays::list() else { continue };
            let now: Vec<_> = displays.into_iter().map(attached).collect();
            if now != last {
                last = now.clone();
                refresh(now);
            }
        }
    });
    std::thread::spawn(|| {
        // SAFETY: hidden top-level static receives broadcasts, hooks run on this pumping thread.
        unsafe {
            let Ok(h) =
                CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None)
            else {
                return;
            };
            let _ = CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let _ = SetWindowSubclass(h, Some(broadcast), 1, 0);
            let hooks =
                [(EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE), (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE)]
                    .map(|(a, b)| {
                        SetWinEventHook(a, b, None, Some(event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
                    });
            changed();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
            for hook in hooks {
                let _ = UnhookWinEvent(hook);
            }
            let _ = DestroyWindow(h);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_edges_and_auto_hide() {
        let f = Rect::new(-1600., 0., 1600., 900.);
        for (b, want) in [
            (Rect::new(-1600., 0., 36., 900.), Rect::new(-1564., 0., 1564., 900.)),
            (Rect::new(-48., 0., 48., 900.), Rect::new(-1600., 0., 1552., 900.)),
            (Rect::new(-1600., 0., 1600., 60.), Rect::new(-1600., 60., 1600., 840.)),
            (Rect::new(-1600., 840., 1600., 60.), Rect::new(-1600., 0., 1600., 840.)),
        ] {
            assert_eq!(room(f, b, true), want);
            assert_eq!(room(f, b, false), f);
            assert_eq!(room(Rect::new(0., 0., 1920., 1080.), b, true), Rect::new(0., 0., 1920., 1080.));
        }
    }
    #[test]
    fn moves_across_the_monitor_and_returns_after_explorer_restarts() {
        let screen = Rect::new(1920., -240., 1440., 900.);
        let left = Rect::new(1920., -240., 50., 900.);
        let right = Rect::new(3310., -240., 50., 900.);
        let top = Rect::new(1920., -240., 1440., 60.);
        let mut area = room(screen, left, true);
        let original = area;
        for (bar, shown, x, y, far) in [
            (left, false, 1920., -240., 3360.),
            (right, true, 1920., -240., 3310.),
            (top, true, 1920., -180., 3360.),
            (top, false, 1920., -240., 3360.),
            (left, true, 1970., -240., 3360.),
        ] {
            area = room(screen, bar, shown);
            assert_eq!((area.x, area.y, area.x + area.w), (x, y, far));
        }
        assert_eq!(area, original);
    }
    #[test]
    fn follows_explorer_and_veil_in_physical_pixels() {
        for scale in [1., 1.25, 1.5, 2.] {
            let f = Rect::new(0., 0., 1920. * scale, 1080. * scale);
            for width in [50., 36., 0., 2., 12., 36., 50.] {
                let bar = Rect::new((width - 50.) * scale, 0., 50. * scale, f.h);
                assert_eq!(room(f, bar, true).x, if width * scale <= 2. { 0. } else { width * scale });
            }
        }
    }
}
