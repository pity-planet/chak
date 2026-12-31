use crate::overlay::{self, Popup};
use ol_core::window::Rect;
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::*,
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            Variant::VARIANT,
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

pub fn automation() -> Option<impl Drop> {
    crate::media::Apartment::enter().ok()
}

// The icon view can be hosted by Progman or by a WorkerW on the same desktop.
fn desktop() -> Option<(HWND, HWND)> {
    // SAFETY: only borrowing Explorer window handles.
    unsafe {
        let mut host = GetShellWindow();
        for _ in 0..64 {
            if let Ok(view) = FindWindowExW(Some(host), None, w!("SHELLDLL_DefView"), None) {
                let list = FindWindowExW(Some(view), None, w!("SysListView32"), None).ok()?;
                return Some((host, list));
            }
            let after = (host != GetShellWindow()).then_some(host);
            host = FindWindowExW(None, after, w!("WorkerW"), None).ok()?;
        }
        None
    }
}

fn icons(list: HWND) -> Option<Vec<RECT>> {
    // SAFETY: the wallpaper listener owns its COM apartment and releases all interfaces here.
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = ui.ElementFromHandle(list).ok()?;
        let items =
            ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)).ok()?;
        let all = root.FindAll(TreeScope_Children, &items).ok()?;
        (0..all.Length().ok()?).map(|i| all.GetElement(i).ok()?.CurrentBoundingRectangle().ok()).collect()
    }
}

#[derive(Default)]
pub struct Remote {
    // Physical screen coordinates, refreshed along with the click-through region.
    icons: Vec<RECT>,
    changed: bool,
    hit: Option<Popup>,
    at: Option<Rect>,
    updated: Option<Instant>,
    over: bool,
}

impl Remote {
    fn place(&mut self, r: Rect) -> Option<()> {
        let (host, list) = desktop()?;
        let holes = icons(list)?;
        if self.icons != holes || self.at.is_none() {
            self.icons.clone_from(&holes);
            self.changed = true;
        }
        // SAFETY: this window lives only on the listener thread. SetWindowRgn takes ownership on success.
        unsafe {
            if self.hit.is_none() {
                self.hit = Some(overlay::surface(r, 0x100 /* SS_NOTIFY */, 1, false, "", false).ok()?);
            }
            let h = self.hit.as_ref()?.0;
            let above = GetWindow(host, GW_HWNDPREV).ok()?;
            let x = r.x.round() as i32;
            let y = r.y.round() as i32;
            let w = r.w.round() as i32;
            let hgt = r.h.round() as i32;
            let region = CreateRectRgn(0, 0, w, hgt);
            for a in holes {
                if a.right <= x || a.left >= x + w || a.bottom <= y || a.top >= y + hgt {
                    continue;
                }
                let hole = CreateRectRgn(a.left - x, a.top - y, a.right - x, a.bottom - y);
                let _ = CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
                let _ = DeleteObject(hole.into());
            }
            if SetWindowRgn(h, Some(region), false) == 0 {
                let _ = DeleteObject(region.into());
                return None;
            }
            if above != h {
                SetWindowPos(h, Some(above), x, y, w, hgt, SWP_NOACTIVATE | SWP_SHOWWINDOW).ok()?;
            } else {
                SetWindowPos(h, None, x, y, w, hgt, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW).ok()?;
            }
        }
        self.at = Some(r);
        Some(())
    }

    pub fn icon_changes(&mut self, paper: isize) -> Option<Vec<[f64; 4]>> {
        let origin = overlay::place(paper)?;
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        Some(
            self.icons
                .iter()
                .map(|r| {
                    [
                        f64::from(r.left) - origin.x,
                        f64::from(r.top) - origin.y,
                        f64::from(r.right) - origin.x,
                        f64::from(r.bottom) - origin.y,
                    ]
                })
                .collect(),
        )
    }

    pub fn poll(&mut self, paper: isize, area: Option<Rect>) -> Option<(&'static str, f64, f64)> {
        let Some(area) = area else {
            *self = Self::default();
            return None;
        };
        let base = overlay::place(paper)?;
        let r = Rect { x: base.x + area.x, y: base.y + area.y, ..area };
        if self.at != Some(r) || self.updated.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            self.updated = Some(Instant::now());
            if self.place(r).is_none() {
                self.hit = None;
                self.at = Some(r);
                return None;
            }
        }
        let h = self.hit.as_ref()?.0;
        // SAFETY: consume messages for the thread's own hit window, without activating it.
        unsafe {
            let mut msg = MSG::default();
            let mut click = None;
            while PeekMessageW(&mut msg, Some(h), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_LBUTTONDOWN {
                    click = Some(msg.pt);
                } else {
                    DispatchMessageW(&msg);
                }
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p).ok()?;
            if let Some(pt) = click {
                p = pt;
            }
            let inside = WindowFromPoint(p) == h;
            let kind = if inside && click.is_some() {
                "down"
            } else if inside {
                "over"
            } else if self.over {
                "out"
            } else {
                return None;
            };
            self.over = inside;
            Some((kind, p.x as f64 - base.x, p.y as f64 - base.y))
        }
    }
}
