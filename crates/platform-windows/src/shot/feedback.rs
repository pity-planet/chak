use super::*;
use crate::{
    overlay::{popup, Popup},
    typography,
};
use windows::{core::BSTR, Win32::UI::Accessibility::*};

pub(super) fn animations() -> bool {
    let mut on = windows::core::BOOL(0);
    // SAFETY: reads the user's existing motion preference.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()).is_ok()
            && on.as_bool()
    }
}
pub(super) fn announce(h: HWND, label: &str) {
    // SAFETY: use the live shield's host provider; no focus change or window title is needed.
    unsafe {
        if let Ok(host) = UiaHostProviderFromHwnd(h) {
            let _ = UiaRaiseNotificationEvent(
                &host,
                NotificationKind_Other,
                NotificationProcessing_MostRecent,
                &BSTR::from(label),
                &BSTR::from("capture"),
            );
        }
    }
}
pub(super) struct Pointer {
    camera: HCURSOR,
    cross: HCURSOR,
    old: HCURSOR,
}
impl Pointer {
    pub(super) fn new() -> AppResult<Self> {
        // A camera with a transparent background and a white outline on dark windows.
        let mut and = [255u8; 128];
        let mut xor = [0u8; 128];
        for y in 0i32..32 {
            for x in 0i32..32 {
                let distance = (x - 16).pow(2) + (y - 17).pow(2);
                let body = |x, y| {
                    (5..27).contains(&x) && (10..25).contains(&y) || (11..21).contains(&x) && (7..10).contains(&y)
                };
                if body(x, y) || body(x - 1, y) || body(x + 1, y) || body(x, y - 1) || body(x, y + 1) {
                    let byte = (y * 4 + x / 8) as usize;
                    let bit = 128 >> (x % 8);
                    and[byte] &= !bit;
                    if !body(x, y) || (12..=27).contains(&distance) {
                        xor[byte] |= bit;
                    }
                }
            }
        }
        // SAFETY: two complete monochrome 32x32 planes; the system cursor is shared.
        unsafe {
            let cross = LoadCursorW(None, IDC_CROSS).map_err(|_| fail())?;
            let camera =
                CreateCursor(None, 16, 17, 32, 32, and.as_ptr().cast(), xor.as_ptr().cast()).map_err(|_| fail())?;
            Ok(Self { camera, cross, old: GetCursor() })
        }
    }
    pub(super) fn set(&self, drag: bool) {
        // SAFETY: the choosing thread owns the shields under this pointer.
        unsafe {
            SetCursor(Some(if drag { self.cross } else { self.camera }));
        }
    }
}
impl Drop for Pointer {
    fn drop(&mut self) {
        // SAFETY: deselect before freeing the private cursor.
        unsafe {
            SetCursor(Some(self.old));
            let _ = DestroyCursor(self.camera);
        }
    }
}

pub(super) struct Highlight {
    wash: Popup,
    line: Option<Popup>,
}
impl Highlight {
    pub(super) fn fade(&self, t: f32) {
        let t = t.clamp(0., 1.);
        let ease = t * t * (3. - 2. * t);
        // SAFETY: both layered windows belong to this thread.
        unsafe {
            let _ = SetLayeredWindowAttributes(self.wash.0, COLORREF(0), (43. * ease) as u8, LWA_ALPHA);
            if let Some(line) = &self.line {
                let _ = SetLayeredWindowAttributes(line.0, COLORREF(0), (215. * ease) as u8, LWA_ALPHA);
            }
        }
    }
}
pub(super) fn highlight(r: Rect, k: f64, window: bool) -> AppResult<Highlight> {
    // SS_WHITERECT at low alpha. The desktop fills its display.
    let wash = popup(r, 6, 0, true, "")?;
    if !window {
        return Ok(Highlight { wash, line: None });
    }
    let line = popup(r, 6, 0, true, "")?;
    let (w, h) = (r.w as i32, r.h as i32);
    let inset = (2. * k).round() as i32;
    let diameter = (2. * k * f64::from(typography::CORNER)).round() as i32;
    typography::round(wash.0, w, h, k);
    // SAFETY: transfer the ring to the window on success, delete temporary regions locally.
    unsafe {
        let ring = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
        if w > 2 * inset && h > 2 * inset {
            let inner = CreateRoundRectRgn(
                inset,
                inset,
                w + 1 - inset,
                h + 1 - inset,
                diameter - 2 * inset,
                diameter - 2 * inset,
            );
            CombineRgn(Some(ring), Some(ring), Some(inner), RGN_DIFF);
            let _ = DeleteObject(inner.into());
        }
        if SetWindowRgn(line.0, Some(ring), true) == 0 {
            let _ = DeleteObject(ring.into());
        }
    }
    Ok(Highlight { wash, line: Some(line) })
}

pub(super) fn pill(r: Rect, d: &ol_core::window::Display, pos: (i32, i32)) -> AppResult<Popup> {
    let k = d.scale;
    let f = d.frame;
    let (w, h) = ((126. * k).min(f.w), (30. * k).min(f.h));
    let beside = |p: f64, start: f64, length: f64, size: f64| {
        let gap = 16. * k;
        let x = if p + gap + size <= start + length { p + gap } else { p - gap - size };
        x.clamp(start, (start + length - size).max(start))
    };
    let at = Rect::new(beside(pos.0.into(), f.x, f.w, w), beside(pos.1.into(), f.y, f.h, h), w, h);
    let label = format!("{} × {}", r.w, r.h);
    let pill = popup(at, 4, 241, true, "")?;
    typography::round(pill.0, w as i32, h as i32, k);
    // SAFETY: synchronous paint of our static. Restore selected objects before freeing them.
    unsafe {
        let _ = UpdateWindow(pill.0);
        let dc = GetDC(Some(pill.0));
        let font = CreateFontW(
            -(13. * k).round() as i32,
            0,
            0,
            0,
            550,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            typography::face(),
        );
        let old = SelectObject(dc, font.into());
        let mut rect = RECT { right: w as i32, bottom: h as i32, ..Default::default() };
        FillRect(dc, &rect, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xffffff));
        let cell = (8.0 * k).round() as i32;
        let mut x = (rect.right - label.chars().count() as i32 * cell) / 2;
        for c in label.chars() {
            rect.left = x;
            rect.right = x + cell;
            DrawTextW(dc, &mut [c as u16], &mut rect, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            x += cell;
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        ReleaseDC(Some(pill.0), dc);
    }
    Ok(pill)
}
pub(super) fn flash(r: Rect) {
    if let Ok(_light) = popup(r, 6, 74, true, "") {
        std::thread::sleep(Duration::from_millis(58));
    }
}
