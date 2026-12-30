//! The clock of an upright taskbar, drawn over the one of Windows: the hour, the month and the day below each other, so that
//! the date does not decide how wide the taskbar has to be. It takes no click; the clock below it still opens the calendar.

use crate::displays::wide;
use std::ffi::c_void;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Globalization::{
    GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, LOCALE_SNAME, LOCALE_SSHORTTIME,
    TIME_FORMAT_FLAGS,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ClassNamePropertyId};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lines in points of the taskbar, which is 48 wide: height of the text and of its line.
const LINES: [(f64, f64); 3] = [(12.0, 16.0), (11.0, 14.0), (11.0, 14.0)];

pub struct Clock {
    window: HWND,
    find: Option<IUIAutomation>,
    /// The part of the taskbar it covers.
    at: Option<RECT>,
    /// Colours of the taskbar right above and below.
    back: Option<[u32; 2]>,
    drawn: Option<([String; 3], RECT, [u32; 2], u8)>,
}
impl Clock {
    pub fn new() -> Option<Self> {
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        // SAFETY: a window of a class of the system, which belongs to this thread like the interface that finds the clock.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let window =
                CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, None, None).ok()?;
            let find = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
            Some(Self { window, find, at: None, back: None, drawn: None })
        }
    }
    /// Looks where the clock of Windows is. `seen` is what can be seen of the taskbar.
    pub fn locate(&mut self, bar: HWND, seen: RECT, k: f64) {
        self.at = self.find.as_ref().and_then(|f| {
            // SAFETY: interfaces of this thread; the element is only asked for its place.
            let r = unsafe {
                let class = VARIANT::from("SystemTray.OmniButtonLeft");
                let is = f.CreatePropertyCondition(UIA_ClassNamePropertyId, &class).ok()?;
                f.ElementFromHandle(bar).ok()?.FindFirst(TreeScope_Descendants, &is).ok()?.CurrentBoundingRectangle()
            };
            covered(r.ok()?, seen, k)
        });
        if self.at.is_none() {
            self.hide();
        }
    }
    /// Takes the colours from the screen. Only while the taskbar is really there.
    pub fn match_colours(&mut self) {
        let Some(at) = self.at else { return };
        // SAFETY: the picture of the screen is given back, and only two points of the taskbar are read.
        let c = unsafe {
            let dc = GetDC(None);
            let x = (at.left + at.right) / 2;
            let c = [at.top - 1, at.bottom + 1].map(|y| GetPixel(dc, x, y).0);
            ReleaseDC(None, dc);
            c
        };
        if c.iter().all(|c| *c != CLR_INVALID) {
            self.back = Some(c);
        }
    }
    pub fn ready(&self) -> bool {
        self.at.is_some() && self.back.is_some()
    }
    pub fn middle(&self) -> Option<POINT> {
        self.at.map(|r| POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 })
    }
    pub fn hide(&mut self) {
        if self.drawn.take().is_some() {
            // SAFETY: our own window.
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
    /// Draws it as clear as the taskbar is, when anything about it has changed.
    pub fn show(&mut self, alpha: u8, k: f64) {
        let (Some(at), Some(back)) = (self.at, self.back) else { return };
        let next = (lines(), at, back, alpha);
        if self.drawn.as_ref() != Some(&next) && paint(self.window, &next.0, at, back, alpha, k) {
            self.drawn = Some(next);
        }
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: our own window. The taskbar is topmost too and comes to the front of those when it is pressed.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        // SAFETY: made by this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// The button and the free space around it, as wide as what is seen of the taskbar.
fn covered(button: RECT, seen: RECT, k: f64) -> Option<RECT> {
    let need: f64 = LINES.iter().map(|l| l.1).sum::<f64>() * k;
    let high = f64::from(button.bottom - button.top);
    // Beyond that it is not the button of an upright taskbar.
    if high < 20.0 * k || high > 60.0 * k {
        return None;
    }
    let more = (need - high).max(0.0);
    // There is twice as much space above as below.
    let (up, down) = ((more * 0.67).round() as i32, (more * 0.33).round() as i32);
    Some(RECT { left: seen.left, right: seen.right, top: button.top - up, bottom: button.bottom + down })
}
fn locale(what: u32) -> String {
    let mut t = [0; 85];
    // SAFETY: a buffer with its own length.
    unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut t)) };
    wide(&t)
}
/// As the person set the time, without the words for the half of the day.
fn time_pattern(short: &str) -> String {
    let p = short.replace("tt", "").replace('t', "");
    let p = p.trim();
    if p.is_empty() {
        "H:mm".into()
    } else {
        p.into()
    }
}
fn date_patterns(locale: &str) -> [&'static str; 2] {
    match locale.split('-').next().unwrap_or_default() {
        "ko" => ["M'월'", "d'일'"],
        "ja" | "zh" => ["M'月'", "d'日'"],
        _ => ["MMM", "%d"],
    }
}
fn lines() -> [String; 3] {
    let time = HSTRING::from(time_pattern(&locale(LOCALE_SSHORTTIME)));
    let [month, day] = date_patterns(&locale(LOCALE_SNAME)).map(HSTRING::from);
    let date = |p: &HSTRING| {
        let mut t = [0; 40];
        // SAFETY: terminated texts, and a buffer with its own length.
        unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, p, Some(&mut t), PCWSTR::null()) };
        wide(&t)
    };
    let mut t = [0; 40];
    // SAFETY: as above.
    unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, &time, Some(&mut t)) };
    [wide(&t), date(&month), date(&day)]
}
fn parts(c: u32) -> [f64; 3] {
    [c & 255, c >> 8 & 255, c >> 16 & 255].map(f64::from)
}
/// White on what is dark, and nearly black on what is light.
fn ink(back: [u32; 2]) -> u32 {
    let light: f64 = back
        .iter()
        .map(|c| {
            let [r, g, b] = parts(*c);
            r * 0.3 + g * 0.59 + b * 0.11
        })
        .sum::<f64>()
        / 2.0;
    if light < 140.0 {
        0x00ff_ffff
    } else {
        0x001a_1a1a
    }
}
/// So many times larger the text is drawn before it is made small again. At its own size the old way of drawing leaves
/// steps at the rims of small Hangul.
const FINE: i32 = 4;

/// A picture to draw on, given back with everything that belongs to it.
struct Sheet {
    dc: HDC,
    picture: HBITMAP,
    before: HGDIOBJ,
    points: *mut u32,
    size: (i32, i32),
}
impl Sheet {
    fn new(w: i32, h: i32) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: what is made here is given back when this goes.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(picture) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let before = SelectObject(dc, picture.into());
            Some(Self { dc, picture, before, points: bits.cast(), size: (w, h) })
        }
    }
    fn points(&mut self) -> &mut [u32] {
        // SAFETY: the picture has w times h points of four bytes, and what was drawn before is finished.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.points, (self.size.0 * self.size.1) as usize)
        }
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: made by `new`, and the picture is selected out first.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.picture.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
/// How much of every point the text covers, from 0 to 255.
fn letters(text: &[String; 3], w: i32, h: i32, k: f64) -> Option<Vec<u8>> {
    let mut big = Sheet::new(w * FINE, h * FINE)?;
    big.points().fill(0);
    let k = k * f64::from(FINE);
    let all: f64 = LINES.iter().map(|l| l.1).sum::<f64>() * k;
    let mut y = (f64::from(h * FINE) - all) / 2.0;
    // In line with the icons, which stand a point to the right to make room for their marks.
    let aside = k.round() as i32;
    for (line, (size, high)) in text.iter().zip(LINES) {
        // SAFETY: the font is selected out and given back here; the text has its own length.
        unsafe {
            SetBkMode(big.dc, TRANSPARENT);
            SetTextColor(big.dc, COLORREF(0x00ff_ffff));
            let font = CreateFontW(
                -(size * k).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_ONLY_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                crate::typography::face(),
            );
            let old = SelectObject(big.dc, font.into());
            let (top, bottom) = (y.round() as i32, (y + high * k).round() as i32);
            let mut r = RECT { left: aside, right: w * FINE + aside, top, bottom };
            let mut t: Vec<u16> = line.encode_utf16().collect();
            DrawTextW(big.dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
            SelectObject(big.dc, old);
            let _ = DeleteObject(font.into());
        }
        y += high * k;
    }
    let (wide, fine) = ((w * FINE) as usize, FINE as usize);
    let points = big.points();
    let share = |x: usize, y: usize| {
        let sum: u32 = (0..fine)
            .flat_map(|j| (0..fine).map(move |i| (y * fine + j) * wide + x * fine + i))
            .map(|n| points[n] & 255)
            .sum();
        (sum / (fine * fine) as u32) as u8
    };
    Some((0..h as usize).flat_map(|y| (0..w as usize).map(move |x| (x, y))).map(|(x, y)| share(x, y)).collect())
}
fn paint(window: HWND, text: &[String; 3], at: RECT, back: [u32; 2], alpha: u8, k: f64) -> bool {
    let (w, h) = (at.right - at.left, at.bottom - at.top);
    if w <= 0 || h <= 0 || w > 400 || h > 1000 {
        return false;
    }
    let (Some(mut sheet), Some(cover)) = (Sheet::new(w, h), letters(text, w, h, k)) else { return false };
    let ([from, to], ink) = (back.map(parts), parts(ink(back)));
    for (n, (point, c)) in sheet.points().iter_mut().zip(cover).enumerate() {
        let t = (n / w as usize) as f64 / f64::from(h);
        let c = f64::from(c) / 255.0;
        let [r, g, b] = [0, 1, 2].map(|i| {
            let ground = from[i] + (to[i] - from[i]) * t;
            (ground + (ink[i] - ground) * c).round() as u32
        });
        *point = 0xff00_0000 | r << 16 | g << 8 | b;
    }
    let how = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let (place, size, zero) = (POINT { x: at.left, y: at.top }, SIZE { cx: w, cy: h }, POINT::default());
    // SAFETY: our own window and a finished picture; all records live until the call is over.
    unsafe {
        UpdateLayeredWindow(
            window,
            None,
            Some(&place),
            Some(&size),
            Some(sheet.dc),
            Some(&zero),
            COLORREF(0),
            Some(&how),
            ULW_ALPHA,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn as_the_person_set_it() {
        assert_eq!(time_pattern("tt h:mm"), "h:mm");
        assert_eq!(time_pattern("h:mm tt"), "h:mm");
        assert_eq!(time_pattern("HH:mm"), "HH:mm");
        assert_eq!(date_patterns("ko-KR"), ["M'월'", "d'일'"]);
        assert_eq!(date_patterns("en-US")[0], "MMM");
        assert!(lines().iter().all(|l| !l.is_empty()));
    }
    #[test]
    fn covers_the_button_and_the_space_around_it() {
        let seen = RECT { left: 0, top: 0, right: 64, bottom: 1800 };
        let r = covered(RECT { left: -16, top: 1640, right: 80, bottom: 1712 }, seen, 2.0).unwrap();
        assert_eq!((r.left, r.right), (0, 64));
        // Between the battery above and the bell below.
        assert!(r.top >= 1624 && r.bottom <= 1720 && r.bottom - r.top >= 87);
        assert!(covered(RECT { left: 0, top: 0, right: 96, bottom: 300 }, seen, 2.0).is_none());
    }
    #[test]
    fn small_letters_have_soft_rims() {
        let cover = letters(&["8:42".into(), "12월".into(), "28일".into()], 72, 92, 2.0).unwrap();
        let (full, soft) =
            (cover.iter().filter(|c| **c > 250).count(), cover.iter().filter(|c| (1..=250).contains(*c)).count());
        assert!(full > 50 && soft > 300, "{full} {soft}");
    }
    #[test]
    fn ink_can_be_read() {
        assert_eq!(ink([0x0020_2020, 0x0030_1040]), 0x00ff_ffff);
        assert_eq!(ink([0x00f0_f0f0, 0x00ee_eeee]), 0x001a_1a1a);
    }
}
