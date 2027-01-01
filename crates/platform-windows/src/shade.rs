//! The shadow of a panel that is at rest, as the Mac gives every window one. A clear window cannot have it itself: what is
//! drawn beside its form would take the clicks there. So it lies in a window of its own right below, which lets every
//! click through, is drawn once and costs nothing while it is there.

use ol_core::window::Rect;
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How soft it is, how far it lies below, and how dark it is right under the form. Points.
const SOFT: f64 = 13.0;
const BELOW: f64 = 7.0;
const DARK: f64 = 0.36;
const ROOM: f64 = 40.0;
const FADE: Duration = Duration::from_millis(160);

/// A form with round corners in pixels, what of the screen it may darken, and the scale there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Form {
    pub at: Rect,
    pub radius: f64,
    pub within: Rect,
    pub scale: f64,
}
/// How far a point is outside of the form; less than nothing inside.
pub(crate) fn outside(f: &Form, x: f64, y: f64) -> f64 {
    let r = f.radius.min(f.at.w / 2.0).min(f.at.h / 2.0);
    let dx = (x - f.at.x - f.at.w / 2.0).abs() - f.at.w / 2.0 + r;
    let dy = (y - f.at.y - f.at.h / 2.0).abs() - f.at.h / 2.0 + r;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}
/// The place of the picture and its darkness, one byte for each pixel.
fn draw(f: &Form) -> Option<(Rect, Vec<u8>)> {
    let k = f.scale;
    let (l, t) = ((f.at.x - ROOM * k).max(f.within.x), (f.at.y - ROOM * k).max(f.within.y));
    let r = (f.at.x + f.at.w + ROOM * k).min(f.within.x + f.within.w);
    let b = (f.at.y + f.at.h + ROOM * k).min(f.within.y + f.within.h);
    let (l, t, wide, tall) = (l.floor(), t.floor(), (r - l).ceil(), (b - t).ceil());
    if wide < 1.0 || tall < 1.0 || wide * tall > 4e7 {
        return None;
    }
    let far = 3.0 * SOFT * k;
    // A bell that has run out at the end of its room, by quarters of a pixel.
    let steps: Vec<u8> = (0..=(2.0 * far * 4.0) as usize)
        .map(|i| {
            let d = (i as f64 / 4.0 - far) / (SOFT * k);
            (255.0 * DARK / (1.0 + (1.7 * d).exp()) * (1.0 - ((d - 2.0) / 1.0).clamp(0.0, 1.0))) as u8
        })
        .collect();
    let mut all = Vec::with_capacity(wide as usize * tall as usize);
    for y in 0..tall as i32 {
        for x in 0..wide as i32 {
            let d = outside(f, l + f64::from(x) + 0.5, t + f64::from(y) + 0.5 - BELOW * k);
            all.push(steps[(((d + far).max(0.0)) * 4.0).min((steps.len() - 1) as f64) as usize]);
        }
    }
    Some((Rect::new(l, t, wide, tall), all))
}

struct Shown {
    window: HWND,
    began: Instant,
    going: bool,
    done: bool,
}
impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: made by this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}
impl Shown {
    fn new(owner: isize, f: &Form) -> Option<Self> {
        let (at, dark) = draw(f)?;
        let (wide, tall) = (at.w as i32, at.h as i32);
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        // SAFETY: every handle is given back here; the picture has room for all that is written into it.
        unsafe {
            let none = w!("");
            let window = CreateWindowExW(
                ex,
                w!("STATIC"),
                none,
                WS_POPUP,
                at.x as i32,
                at.y as i32,
                wide,
                tall,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let s = Self { window, began: Instant::now(), going: false, done: false };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: wide,
                    biHeight: -tall,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let paper = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let made = CreateDIBSection(Some(paper), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let mut fine = false;
            if let Ok(picture) = made {
                if !bits.is_null() {
                    // Black needs no colour: only how much of it there is.
                    let to = std::slice::from_raw_parts_mut(bits.cast::<u32>(), dark.len());
                    to.iter_mut().zip(&dark).for_each(|(p, a)| *p = u32::from(*a) << 24);
                    let old = SelectObject(paper, picture.into());
                    let size = SIZE { cx: wide, cy: tall };
                    let blend = BLENDFUNCTION { SourceConstantAlpha: 0, AlphaFormat: 1, ..Default::default() };
                    let from = POINT::default();
                    let how = ULW_ALPHA;
                    fine = UpdateLayeredWindow(
                        window,
                        None,
                        None,
                        Some(&size),
                        Some(paper),
                        Some(&from),
                        COLORREF(0),
                        Some(&blend),
                        how,
                    )
                    .is_ok();
                    SelectObject(paper, old);
                }
                let _ = DeleteObject(picture.into());
            }
            let _ = DeleteDC(paper);
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            // Under a window that is not above all others it must not be either, or it would lie on it.
            if GetWindowLongW(HWND(owner as _), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
                let _ =
                    SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            (fine && SetWindowPos(window, Some(HWND(owner as _)), 0, 0, 0, 0, how).is_ok()).then_some(s)
        }
    }
    /// One step of coming or going. Says whether it is gone.
    fn step(&mut self) -> bool {
        let t = (self.began.elapsed().as_secs_f64() / FADE.as_secs_f64()).min(1.0);
        let a = if self.going { 1.0 - t } else { t };
        let blend = BLENDFUNCTION { SourceConstantAlpha: (a * 255.0) as u8, AlphaFormat: 1, ..Default::default() };
        // SAFETY: our own window; without a picture only the strength changes.
        let _ = unsafe {
            UpdateLayeredWindow(self.window, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA)
        };
        self.done = t >= 1.0;
        self.done && self.going
    }
}

enum Do {
    Show(&'static str, isize, Form),
    Hide(&'static str),
}
static TO: Mutex<Option<Sender<Do>>> = Mutex::new(None);
fn tell(what: Do) {
    let mut to = TO.lock().unwrap_or_else(PoisonError::into_inner);
    let sender = to.get_or_insert_with(|| {
        let (to, from) = channel();
        std::thread::spawn(move || {
            let mut all: HashMap<&'static str, Shown> = HashMap::new();
            loop {
                let moving = all.values().any(|s| !s.done);
                let most = if moving { Duration::from_millis(12) } else { Duration::from_secs(5) };
                match from.recv_timeout(if all.is_empty() { Duration::from_secs(3600) } else { most }) {
                    Ok(Do::Show(key, owner, form)) => {
                        all.remove(key);
                        all.extend(Shown::new(owner, &form).map(|s| (key, s)));
                    }
                    Ok(Do::Hide(key)) => {
                        if let Some(s) = all.get_mut(key).filter(|s| !s.going) {
                            (s.going, s.done, s.began) = (true, false, Instant::now());
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                all.retain(|_, s| s.done || !s.step());
                crate::overlay::drain();
            }
        });
        to
    });
    let _ = sender.send(what);
}
/// Puts it under a window of ours that has come to rest. Another one with the same name goes.
pub fn show(name: &'static str, owner: isize, form: Form) {
    tell(Do::Show(name, owner, form));
}
pub fn hide(name: &'static str) {
    if TO.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
        tell(Do::Hide(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn darkest_below_and_gone_at_its_end() {
        let f = Form {
            at: Rect::new(100.0, 100.0, 200.0, 120.0),
            radius: 20.0,
            within: Rect::new(0.0, 0.0, 800.0, 600.0),
            scale: 1.0,
        };
        assert!((outside(&f, 200.0, 100.0)).abs() < 1e-9 && (outside(&f, 200.0, 90.0) - 10.0).abs() < 1e-9);
        // Around a corner it is as far as from the round one.
        assert!((outside(&f, 100.0, 100.0) - 20.0 * (2f64.sqrt() - 1.0)).abs() < 1e-9);
        let (at, all) = draw(&f).unwrap();
        assert_eq!((at.x, at.y, at.w, at.h), (60.0, 60.0, 280.0, 200.0));
        let dark = |x: f64, y: f64| all[((y - at.y) * at.w + (x - at.x)) as usize];
        assert!(dark(200.0, 226.0) > dark(200.0, 94.0) && dark(200.0, 226.0) > 20);
        assert_eq!((dark(60.0, 60.0), dark(200.0, 60.0), dark(339.0, 160.0)), (0, 0, 0));
        // At the edge of the screen it ends there.
        let f = Form { within: Rect::new(0.0, 0.0, 300.0, 600.0), ..f };
        assert_eq!(draw(&f).unwrap().0.w, 240.0);
    }
    /// A picture of it, for the eye.
    #[test]
    #[ignore = "writes a picture to OL_SHADE_PICTURE"]
    fn looks_like_this() {
        let within = Rect::new(0.0, 0.0, 1400.0, 900.0);
        let sheet = Form { at: Rect::new(900.0, 120.0, 620.0, 640.0), radius: 40.0, within, scale: 2.0 };
        let card = Form { at: Rect::new(180.0, 160.0, 420.0, 300.0), radius: 40.0, within, scale: 2.0 };
        let round = Form { at: Rect::new(280.0, 560.0, 240.0, 240.0), radius: 120.0, within, scale: 2.0 };
        let mut p = image::RgbImage::from_pixel(1400, 900, image::Rgb([236, 238, 242]));
        let began = Instant::now();
        for f in [sheet, card, round] {
            let (at, all) = draw(&f).unwrap();
            for (i, a) in all.iter().enumerate() {
                let (x, y) = (at.x as usize + i % at.w as usize, at.y as usize + i / at.w as usize);
                let inside = outside(&f, x as f64 + 0.5, y as f64 + 0.5) < 0.0;
                let q = p.get_pixel_mut(x as u32, y as u32);
                q.0 = if inside {
                    [28, 40, 110]
                } else {
                    q.0.map(|c| (u32::from(c) * (255 - u32::from(*a)) / 255) as u8)
                };
            }
        }
        println!("drawn in {:?}", began.elapsed());
        p.save(std::env::var("OL_SHADE_PICTURE").unwrap()).unwrap();
    }
}
