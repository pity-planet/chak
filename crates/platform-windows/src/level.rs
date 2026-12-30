//! The bar for the sound and the light at the side of the screen. As `hud.rs` on the Mac it is drawn by the app itself: a
//! page would sleep between two presses, and a key has to be answered at once. The measures are those of the Mac.

use ol_core::window::{Edge, Rect};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// All in points: the room for it, half its length, how far it comes out, and the bar in it.
const ROOM: (f64, f64) = (24.0, 220.0);
const HALF: f64 = 74.0;
const DEEP: f64 = 16.0;
const CORNER: f64 = crate::typography::CORNER as f64;
const BAR: (f64, f64) = (5.0, 122.0);
const STAY: Duration = Duration::from_millis(1300);
/// How stiff it is and how much it is held back. Coming is quicker than on the Mac: here the key was heard later.
const COME: (f64, f64) = (3200.0, 106.0);
const PUSH: (f64, f64) = (900.0, 60.0);
const GO: (f64, f64) = (260.0, 31.0);
/// The bar covers most of its way in this time.
const FOLLOW: f64 = 0.009;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Show {
    pub screen: Rect,
    pub scale: f64,
    pub edge: Edge,
    pub level: f64,
    /// The key could do no more.
    pub end: bool,
    /// Nothing moves.
    pub reduce: bool,
}
enum Do {
    Show(Show),
    Hide,
}
static TO: Mutex<Option<Sender<Do>>> = Mutex::new(None);
fn tell(d: Do) {
    let mut to = TO.lock().unwrap_or_else(PoisonError::into_inner);
    let sender = to.get_or_insert_with(|| {
        let (to, from) = channel();
        std::thread::spawn(move || run(&from));
        to
    });
    let _ = sender.send(d);
}
pub fn show(s: Show) {
    tell(Do::Show(s));
}
/// The thread that calls this comes before others, also while the computer is busy. Only for one that sleeps until a hand
/// does something: a key that is answered late goes on to Windows, and its own sign comes up.
pub fn urgent() {
    // SAFETY: only the calling thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}
/// So that the first key finds everything ready.
pub fn prepare() {
    tell(Do::Hide);
}
/// Something else takes its place.
pub fn hide() {
    if TO.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
        tell(Do::Hide);
    }
}

/// Something that swings to its place.
#[derive(Debug, Clone, Copy, Default)]
struct Swing {
    at: f64,
    speed: f64,
    to: f64,
}
impl Swing {
    fn step(&mut self, (stiff, held): (f64, f64), dt: f64) {
        for _ in 0..(dt * 1000.0).ceil().max(1.0) as u32 {
            let d = 0.001f64.min(dt);
            self.speed += (stiff * (self.to - self.at) - held * self.speed) * d;
            self.at += self.speed * d;
        }
    }
    fn rests(&self) -> bool {
        (self.to - self.at).abs() < 0.04 && self.speed.abs() < 0.5
    }
    fn jump(&mut self) {
        (self.at, self.speed) = (self.to, 0.0);
    }
}

/// How much of a pixel lies inside, by how far its middle is from the outline in pixels; less than nothing is inside.
fn cover(d: f64) -> f64 {
    (0.5 - d).clamp(0.0, 1.0)
}
/// A bar with round ends: how far a point is from it.
fn round_box(x: f64, y: f64, (l, t, r, b): (f64, f64, f64, f64), q: f64) -> f64 {
    let q = q.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let dx = (x - (l + r) / 2.0).abs() - (r - l) / 2.0 + q;
    let dy = (y - (t + b) / 2.0).abs() - (b - t) / 2.0 + q;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - q
}
/// What hangs on the side: `far` from the side, `along` it, from one end to the other, so deep. Two round corners, and a
/// hollow at each end that joins it with the side. All in one unit.
fn hung(far: f64, along: f64, from: f64, to: f64, deep: f64) -> f64 {
    let r = CORNER.min(deep).min((to - from) / 2.0);
    let f = CORNER.min(deep);
    let by = (deep / (r + f).max(0.01)).min(1.0);
    let (r, f) = (r * by, f * by);
    // The part beyond the side makes its corners there sharp.
    let body = round_box(far, along, (-2.0 * CORNER, from, deep, to), r);
    let hollow = |end: f64, out: f64| {
        let a = (along - end) * out;
        if !(0.0..=f).contains(&a) || far > f {
            return f64::MAX;
        }
        // Inside is what is outside of the circle.
        f - (f - a).hypot(f - far)
    };
    body.min(hollow(from, -1.0)).min(hollow(to, 1.0))
}

/// One pixel: black, the groove, and what of it is full. How dark and how bright, with the first already in it.
fn pixel(far: f64, along: f64, k: f64, form: (f64, f64, f64), level: f64, seen: f64) -> u32 {
    let a = cover(hung(far, along, form.0, form.1, form.2) * k);
    if a <= 0.0 {
        return 0;
    }
    let mid = ROOM.1 / 2.0;
    let (l, r) = (DEEP / 2.0 - BAR.0 / 2.0, DEEP / 2.0 + BAR.0 / 2.0);
    let (t, b) = (mid - BAR.1 / 2.0, mid + BAR.1 / 2.0);
    let groove = 0.24 * cover(round_box(far, along, (l, t, r, b), BAR.0 / 2.0) * k);
    let full = b - BAR.1 * level.clamp(0.0, 1.0);
    let white = if b - full < 0.05 { 0.0 } else { cover(round_box(far, along, (l, full, r, b), BAR.0 / 2.0) * k) };
    let c = (groove.max(white) * seen * a * 255.0) as u32;
    ((a * 255.0) as u32) << 24 | c << 16 | c << 8 | c
}

/// The window and the paper for it, for one scale.
struct Sheet {
    window: HWND,
    paper: HDC,
    picture: HBITMAP,
    bits: *mut u32,
    size: (i32, i32),
}
impl Sheet {
    fn new(k: f64) -> Option<Self> {
        let size = ((ROOM.0 * k).ceil() as i32, (ROOM.1 * k).ceil() as i32);
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        // SAFETY: everything belongs to this thread and is given back when it goes.
        unsafe {
            let (class, none) = (w!("STATIC"), w!(""));
            let window =
                CreateWindowExW(ex, class, none, WS_POPUP, 0, 0, size.0, size.1, None, None, None, None).ok()?;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.0,
                    biHeight: -size.1,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let paper = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let picture = CreateDIBSection(Some(paper), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            SelectObject(paper, picture.into());
            Some(Self { window, paper, picture, bits: bits.cast(), size })
        }
    }
    fn draw(&self, s: &Show, form: (f64, f64, f64), level: f64, seen: f64) {
        let (w, h) = self.size;
        // SAFETY: the picture has room for exactly these.
        let to = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
        for (i, p) in to.iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let far = if s.edge == Edge::Left { f64::from(x) + 0.5 } else { f64::from(w - x) - 0.5 };
            *p = pixel(far / s.scale, (f64::from(y) + 0.5) / s.scale, s.scale, form, level, seen);
        }
        let left = if s.edge == Edge::Left { s.screen.x } else { s.screen.x + s.screen.w - f64::from(w) };
        let at = POINT { x: left as i32, y: (s.screen.y + (s.screen.h - f64::from(h)) / 2.0) as i32 };
        let (size, from) = (SIZE { cx: w, cy: h }, POINT::default());
        let blend = BLENDFUNCTION { SourceConstantAlpha: 255, AlphaFormat: 1, ..Default::default() };
        // SAFETY: our own window and paper; plain structures.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&at),
                Some(&size),
                Some(self.paper),
                Some(&from),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
    fn up(&self) {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: our own window.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
    }
    fn down(&self) {
        // SAFETY: our own window.
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: made by this thread, and not used after this.
        unsafe {
            let _ = DeleteDC(self.paper);
            let _ = DeleteObject(self.picture.into());
            let _ = DestroyWindow(self.window);
        }
    }
}

fn run(from: &Receiver<Do>) {
    // A program without a window in front is slowed down by the system, and a key would be answered late. This one does
    // nothing at all while nothing happens, so that costs nothing.
    let quick = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: a structure of the size that is told.
    unsafe {
        let size = size_of_val(&quick) as u32;
        let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const quick).cast(), size);
    }
    urgent();
    let mut sheet: Option<(f64, Sheet)> = None;
    loop {
        // Nothing is seen: it waits for the next one, however long.
        let first = match from.recv() {
            Ok(Do::Show(s)) => s,
            Ok(Do::Hide) => continue,
            Err(_) => return,
        };
        if sheet.as_ref().is_none_or(|s| s.0 != first.scale) {
            sheet = Sheet::new(first.scale).map(|s| (first.scale, s));
        }
        let Some((_, page)) = &sheet else { continue };
        match play(page, first, from) {
            Some(next) => {
                // At another side, or on another screen: anew.
                page.down();
                tell(Do::Show(next));
            }
            None => page.down(),
        }
    }
}
/// From its coming until it is gone. Answers one that belongs elsewhere.
fn play(page: &Sheet, first: Show, from: &Receiver<Do>) -> Option<Show> {
    let mid = ROOM.1 / 2.0;
    let mut now = first;
    // Most of it stands there in the very first picture: the hand has pressed already.
    let mut deep = Swing { at: DEEP * 0.7, speed: 0.0, to: DEEP };
    let mut half = Swing { at: HALF * 0.8, speed: 0.0, to: HALF };
    // How far it gives when the key can do no more.
    let mut give = Swing::default();
    let (mut level, mut seen) = (now.level, 0.7f64);
    let (mut last, mut heard) = (Instant::now(), Instant::now());
    let mut going = false;
    // Something of it at once, in the very first picture.
    let mut dt = 0.012;
    let mut up = false;
    loop {
        if now.reduce {
            deep.jump();
            half.jump();
            level = now.level;
            seen = if going { 0.0 } else { 1.0 };
        }
        let how = if going { GO } else { COME };
        deep.step(how, dt);
        half.step(how, dt);
        give.step(PUSH, dt);
        if give.at.abs() > 6.0 {
            give.to = 0.0;
        }
        level += (now.level - level) * (1.0 - (-dt / FOLLOW).exp());
        seen = (seen + if going { -dt / 0.1 } else { dt / 0.045 }).clamp(0.0, 1.0);
        let (a, b) = (mid - half.at + give.at.min(0.0), mid + half.at + give.at.max(0.0));
        page.draw(&now, (a, b, deep.at.max(0.0)), level, seen);
        if !up {
            page.up();
            up = true;
        }
        crate::overlay::drain();
        if going && deep.at < 0.3 {
            return None;
        }
        let rests = deep.rests() && half.rests() && give.rests() && (now.level - level).abs() < 0.001 && seen >= 1.0;
        let next = if rests && !going {
            from.recv_timeout(STAY.saturating_sub(heard.elapsed()).max(Duration::from_millis(1)))
        } else {
            // SAFETY: waits until the screen has taken this picture.
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
            from.try_recv().map_err(|_| RecvTimeoutError::Timeout)
        };
        let still = rests && !going;
        // Of several only the last counts: what it shows is where it is now.
        let mut news = next.ok();
        while let Ok(more) = from.try_recv() {
            news = Some(more);
        }
        match news {
            Some(Do::Hide) => return None,
            Some(Do::Show(s)) if (s.edge, s.scale) != (now.edge, now.scale) || s.screen != now.screen => {
                return Some(s);
            }
            Some(Do::Show(s)) => {
                if s.end {
                    give.to = if s.level > 0.5 { -7.0 } else { 7.0 };
                }
                (now, heard, going) = (s, Instant::now(), false);
                (deep.to, half.to) = (DEEP, HALF);
            }
            None if !going && heard.elapsed() >= STAY => {
                going = true;
                (deep.to, half.to) = (0.0, 16.0);
            }
            None => {}
        }
        dt = if still { 0.008 } else { last.elapsed().as_secs_f64().clamp(0.001, 0.034) };
        last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_hangs_on_the_side_with_round_corners_and_hollows() {
        let inside = |far, along| hung(far, along, 36.0, 184.0, 16.0) < 0.0;
        assert!(inside(1.0, 110.0) && inside(15.5, 110.0) && !inside(16.5, 110.0));
        // The corner is round, the end at the side reaches further than the form.
        assert!(
            !inside(15.5, 36.5) && inside(8.0, 36.5) && inside(0.4, 33.0) && !inside(6.0, 31.0) && !inside(0.4, 20.0)
        );
    }
    #[test]
    fn the_bar_is_as_high_as_the_level() {
        let white = |level: f64| {
            (0..440)
                .filter(|y| pixel(8.0, f64::from(*y) / 2.0 + 0.25, 2.0, (36.0, 184.0, 16.0), level, 1.0) & 0xFF > 230)
                .count()
        };
        assert_eq!(white(0.0), 0);
        assert!((white(0.5) as i32 - 122).abs() <= 3 && (white(1.0) as i32 - 244).abs() <= 3);
    }
    #[test]
    fn it_is_there_soon_and_does_not_swing_over() {
        let mut s = Swing { at: 0.0, speed: 0.0, to: DEEP };
        let mut most = 0.0f64;
        for ms in 0..200 {
            s.step(COME, 0.001);
            most = most.max(s.at);
            assert!(ms < 60 || s.at > 0.8 * DEEP, "{ms} {}", s.at);
        }
        assert!(most < DEEP * 1.06 && s.rests());
    }
}
