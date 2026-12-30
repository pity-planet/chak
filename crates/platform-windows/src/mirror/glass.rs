//! The window in the form of the phone. The receiver has its own, with a frame and black beside the picture; that one lies
//! beyond the screen, and what it shows appears here, cut to the picture. Nothing is copied: the system draws it twice.

use super::carry::Heard;
use super::hands::{self, Do, Order};
use super::{kind, lies, look, radius, receiver, touch};
use crate::drive::keys::{self, Held, Say, Whose};
use crate::shade::{self, outside, Form};
use ol_core::window::Rect;
use std::cell::{Cell, OnceCell, RefCell};
use std::io::BufRead;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::ImmAssociateContext;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::HRAWINPUT;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

#[cfg(feature = "probe")]
pub const STAND_IN: &str = "--phone-stand-in";
/// In points: how thick its edge is, and how near its corners it is made larger.
const EDGE: f64 = 9.0;
const GRIP: f64 = 40.0;

/// The middle, and so many slices above and below.
const SLICES: usize = 3;
const PICTURES: usize = 1 + 2 * SLICES;
/// How much of what holds it in Slide Over is seen around it, in points.
const RIM: f64 = 6.0;

const BEGAN: u32 = WM_APP + 1;
const ASKED: u32 = WM_APP + 2;
const HEARD: u32 = WM_APP + 3;
const OVER: u32 = WM_APP + 4;
const FORMED: u32 = WM_APP + 5;
/// The window with the pictures of a phone that is spoken to directly, or its end.
const TAKEN: u32 = WM_APP + 6;
/// What was pulled out of the phone is here, and the hand may still hold it.
const PULLED: u32 = WM_APP + 7;
const LOOK: usize = 1;
const SETTLE: usize = 2;
const REST: usize = 3;
const AGAIN: usize = 4;

#[derive(Default)]
struct Glass {
    me: Cell<HWND>,
    /// The edge around it while it stands by itself.
    edge: Cell<HWND>,
    video: Cell<HWND>,
    pictures: RefCell<Vec<isize>>,
    hook: Cell<HWINEVENTHOOK>,
    resizing: Cell<bool>,
    shown: Cell<bool>,
    lies: Cell<bool>,
    card: Cell<bool>,
    inside: Cell<bool>,
    heard: Cell<bool>,
    buttons: Cell<u8>,
    turn: Cell<i32>,
    /// Where the pointer is on the phone.
    at: Cell<(f64, f64)>,
    /// When the trackpad spoke last, how far its fingers have come together, and whether that has done something already.
    touched: Cell<u64>,
    going: Cell<i32>,
    went: Cell<bool>,
    caps: Cell<bool>,
    held: RefCell<Held>,
    /// Something was copied on the phone, and is not here yet.
    copied: Cell<bool>,
    hands: OnceCell<Sender<Do>>,
    again: OnceCell<Sender<()>>,
    /// The phone is spoken to directly: it takes fingers, and has no pointer of its own.
    near: Cell<bool>,
    pads: RefCell<crate::swipe::Reports>,
    /// How often in a row it was looked for and not to be seen, once in one and a half seconds.
    waited: Cell<u32>,
    /// The bar at the lower edge that leads home, and whether the pointer is on it.
    bar: Cell<HWND>,
    on_bar: Cell<bool>,
    /// When fingers were last written down for whoever looks for what went wrong.
    told: Cell<u64>,
}
thread_local! { static G: Glass = Glass::default(); }
fn g<T>(f: impl FnOnce(&Glass) -> T) -> T {
    G.with(f)
}
fn say(what: &str) {
    println!("{what}");
}
fn give(d: Do) {
    g(|g| g.hands.get().map(|h| h.send(d)));
}

/// How wide it is for its height.
fn ratio() -> f64 {
    let (w, h) = kind::now().pixels;
    let r = w / h;
    if g(|g| g.lies.get()) {
        1.0 / r
    } else {
        r
    }
}
fn scale(h: HWND) -> f64 {
    // SAFETY: a plain question.
    f64::from(unsafe { GetDpiForWindow(h) }).max(96.0) / 96.0
}
fn frame_of(h: HWND) -> Rect {
    let mut r = RECT::default();
    // SAFETY: a live output.
    let _ = unsafe { GetWindowRect(h, &mut r) };
    crate::displays::rect(r)
}
fn move_to(h: HWND, r: Rect, how: SET_WINDOW_POS_FLAGS) {
    if frame_of(h) == r {
        return;
    }
    // SAFETY: a window of ours, or one that is only asked.
    let _ = unsafe {
        SetWindowPos(
            h,
            None,
            r.x as i32,
            r.y as i32,
            r.w as i32,
            r.h as i32,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | how,
        )
    };
}

// ---- the picture

/// The part of the square window of the receiver that the phone fills.
pub fn part(wide: f64, tall: f64, ratio: f64) -> RECT {
    let (w, h) = if wide / tall > ratio { (tall * ratio, tall) } else { (wide, wide / ratio) };
    let (x, y) = ((wide - w) / 2.0, (tall - h) / 2.0);
    // A hair less, so that nothing of the black beside it is seen.
    RECT {
        left: x.ceil() as i32 + 1,
        top: y.ceil() as i32 + 1,
        right: (x + w).floor() as i32 - 1,
        bottom: (y + h).floor() as i32 - 1,
    }
}
/// The system draws the picture as a square, whatever form the window has. Where it stands by itself it is laid in slices,
/// each so far in that its ends lie under the edge: how far in, from where, and to where, of a corner so round.
fn slices(round: f64, edge: f64) -> [(f64, f64, f64); SLICES] {
    let outer = |y: f64| (round - ((round + edge).powi(2) - (round - y).powi(2)).max(0.0).sqrt()).max(0.0);
    let until = |deep: f64| round - (round.powi(2) - (round - deep).powi(2)).max(0.0).sqrt();
    let mut from = 0.0;
    std::array::from_fn(|_| {
        // Where nothing would stick out any more there is nothing to cut.
        let deep = if outer(from) > 0.0 { outer(from) + edge * 0.15 } else { 0.0 };
        let to = if deep > 0.0 { until(deep).max(from) } else { from };
        let one = (deep, from, to);
        from = to;
        one
    })
}
/// What of the window each picture fills: left, top, right, bottom. An empty one is not shown.
fn places(w: f64, h: f64, by_itself: Option<f64>) -> [[f64; 4]; PICTURES] {
    let mut all = [[0.0; 4]; PICTURES];
    let Some(edge) = by_itself else {
        all[0] = [0.0, 0.0, w, h];
        return all;
    };
    let cut = slices(radius(w, h), edge);
    let deep = cut[SLICES - 1].2.round();
    all[0] = [0.0, deep, w, h - deep];
    for (i, (x, from, to)) in cut.into_iter().enumerate() {
        let (x, from, to) = (x.round(), from.round(), to.round());
        all[1 + i] = [x, from, w - x, to];
        all[1 + SLICES + i] = [x, h - to, w - x, h - from];
    }
    all
}
fn lay() {
    let (me, video, card) = g(|g| (g.me.get(), g.video.get(), g.card.get()));
    let (mut to, mut from) = (RECT::default(), RECT::default());
    // SAFETY: live outputs.
    unsafe {
        let _ = GetClientRect(me, &mut to);
        let _ = GetClientRect(video, &mut from);
    }
    let (w, h) = (f64::from(to.right).max(1.0), f64::from(to.bottom).max(1.0));
    let part = part(f64::from(from.right), f64::from(from.bottom), ratio());
    let (pw, ph) = (f64::from(part.right - part.left), f64::from(part.bottom - part.top));
    let whole = |[l, t, r, b]: [f64; 4]| RECT { left: l as i32, top: t as i32, right: r as i32, bottom: b as i32 };
    let all = places(w, h, Some(if card { RIM } else { EDGE } * scale(me)));
    for (picture, at) in g(|g| g.pictures.borrow().clone()).into_iter().zip(all) {
        let [l, t, r, b] = at;
        let source = [l / w * pw, t / h * ph, r / w * pw, b / h * ph].map(f64::round);
        let source = whole(source);
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: whole(at),
            rcSource: RECT {
                left: part.left + source.left,
                top: part.top + source.top,
                right: part.left + source.right,
                bottom: part.top + source.bottom,
            },
            fVisible: (r > l && b > t).into(),
            fSourceClientAreaOnly: true.into(),
            ..Default::default()
        };
        // SAFETY: a picture that is ours.
        let _ = unsafe { DwmUpdateThumbnailProperties(picture, &p) };
    }
}
/// The window of the receiver goes away from the screen and becomes a square, so that the phone fits in either way.
fn aside(video: HWND) {
    // SAFETY: a window of the program we have started; it is only asked.
    unsafe {
        let _ = SetWindowLongW(video, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as i32);
        let _ = SetWindowLongW(video, GWL_EXSTYLE, (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as i32);
        let side = GetSystemMetrics(SM_CYSCREEN).clamp(900, 2532);
        let how = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS;
        let _ = SetWindowPos(video, Some(HWND_BOTTOM), -side - 6000, 0, side, side, how);
    }
}
fn take(video: HWND) {
    let me = g(|g| {
        g.video.set(video);
        g.me.get()
    });
    aside(video);
    // SAFETY: both windows are there; the picture is given back in `lose`.
    unsafe {
        let all: Vec<isize> = (0..PICTURES).filter_map(|_| DwmRegisterThumbnail(me, video).ok()).collect();
        g(|g| *g.pictures.borrow_mut() = all);
        let _ = KillTimer(Some(me), AGAIN);
        // Until the first picture is in it.
        SetTimer(Some(me), SETTLE, if g(|g| g.near.get()) { 60 } else { 350 }, None);
    }
}
fn lose() {
    VIEW.store(0, std::sync::atomic::Ordering::Release);
    let (me, pictures, shown) = g(|g| {
        g.video.set(HWND::default());
        (g.me.get(), g.pictures.take(), g.shown.take())
    });
    for picture in pictures {
        // SAFETY: ours, and not used after this.
        let _ = unsafe { DwmUnregisterThumbnail(picture) };
    }
    if shown {
        free();
        give(Do::On(None));
        say("gone");
        by_itself(false);
        bar();
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(me, SW_HIDE);
            let _ = KillTimer(Some(me), LOOK);
            if !g(|g| g.near.get()) {
                // A receiver that has lost its phone may hold on to it. A phone that comes back by itself does so at once.
                SetTimer(Some(me), AGAIN, 5000, None);
            }
        }
    }
}
/// Where it stands when it comes up by itself.
fn home(me: HWND) -> Rect {
    let k = scale(me);
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: a live output of the size that is told.
    let _ = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m) };
    let a = crate::displays::rect(m.rcWork);
    let long = super::long_side(a.x, a.y, k, a.h - 60.0 * k);
    let (w, h) = if ratio() < 1.0 { (long * ratio(), long) } else { (long, long / ratio()) };
    let (w, h) = (w.round(), h.round());
    Rect::new((a.x + a.w - w - 48.0 * k).round(), (a.y + (a.h - h) / 2.0).round(), w, h)
}
static VIEW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub(super) fn visible() -> bool {
    let h = HWND(VIEW.load(std::sync::atomic::Ordering::Acquire) as _);
    // SAFETY: read-only queries for the viewer, never the offscreen source.
    h.is_invalid() || unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}
fn settle(me: HWND) {
    VIEW.store(me.0 as isize, std::sync::atomic::Ordering::Release);
    let video = g(|g| g.video.get());
    let on_side = look(video).and_then(|l| lies(&l)).unwrap_or(false);
    g(|g| {
        g.lies.set(on_side);
        g.shown.set(true);
        g.card.set(false);
    });
    give(Do::On(Some(video.0 as isize)));
    screen();
    move_to(me, home(me), SWP_NOSENDCHANGING);
    lay();
    // SAFETY: our own window. Below the others: whoever waits for it brings it to where it belongs.
    unsafe {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(me, Some(HWND_BOTTOM), 0, 0, 0, 0, how);
        SetTimer(Some(me), LOOK, 1500, None);
    }
    if let Some(n) = look(video).and_then(|l| super::narrow(&l)) {
        say(&format!("narrow {n:.3}"));
    }
    say(&format!("shown {} {}", me.0 as isize, u8::from(on_side)));
}
/// How large it is on the phone, in its own points, the way it is held.
fn points() -> (f64, f64) {
    let (w, h) = kind::now().points;
    if g(|g| g.lies.get()) {
        (h, w)
    } else {
        (w, h)
    }
}
fn screen() {
    let (w, h) = points();
    give(Do::Screen(w, h));
}
/// Whether the phone has been turned.
fn check(me: HWND) {
    let video = g(|g| g.video.get());
    // SAFETY: plain questions.
    if !unsafe { IsWindow(Some(video)) }.as_bool() {
        return lose();
    }
    // Nobody sees it where it waits.
    // SAFETY: as above.
    if unsafe { MonitorFromWindow(me, MONITOR_DEFAULTTONULL) }.is_invalid() {
        // A phone that is spoken to directly comes back within a second. It is let go, so that it does not tire.
        let waits = g(|g| {
            g.waited.set(g.waited.get() + 1);
            g.near.get() && g.waited.get() > 20
        });
        if waits {
            touch::enough();
        }
        return;
    }
    g(|g| g.waited.set(0));
    let now = look(video).and_then(|l| lies(&l));
    if now.is_some_and(|n| n != g(|g| g.lies.replace(n))) {
        screen();
        let r = frame_of(me);
        let (w, h) = (r.h, r.w);
        if !g(|g| g.card.get()) {
            move_to(me, Rect::new((r.x + (r.w - w) / 2.0).round(), r.y, w, h), SWP_NOSENDCHANGING);
        }
        lay();
        say(&format!("turned {}", u8::from(ratio() > 1.0)));
    }
}
extern "system" fn event(_: HWINEVENTHOOK, what: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let known = g(|g| g.video.get());
    match what {
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE if h == known => lose(),
        EVENT_OBJECT_SHOW | EVENT_OBJECT_NAMECHANGE if known.is_invalid() => {
            let mut title = [0; 64];
            // SAFETY: a buffer of the size that is told; a plain question.
            let (n, seen) = unsafe { (GetWindowTextW(h, &mut title), IsWindowVisible(h).as_bool()) };
            if seen && String::from_utf16_lossy(&title[..n.max(0) as usize]) == receiver::TITLE {
                take(h);
            }
        }
        _ => {}
    }
}

// ---- standing by itself

static OWNER: AtomicIsize = AtomicIsize::new(0);
/// With its own edge, round corners and a shadow, or without them where something else holds it.
fn by_itself(on: bool) {
    let (me, edge) = g(|g| {
        g.card.set(!on);
        (g.me.get(), g.edge.get())
    });
    shade::hide("phone");
    // SAFETY: windows of ours.
    unsafe {
        if on {
            // At its place before it is seen: from then on the one follows the other.
            around(me, edge);
            draw(edge);
        }
        let _ = ShowWindow(edge, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if on {
            corners(me);
            SetTimer(Some(me), REST, 120, None);
        } else {
            corners(me);
        }
    }
    lay();
}
/// Its corners lie under the edge, which has the smooth ones.
fn corners(me: HWND) {
    let (r, k) = (frame_of(me), scale(me));
    let d = (2.0 * (radius(r.w, r.h) + k)) as i32;
    // SAFETY: the form belongs to the system once the window has it.
    unsafe { SetWindowRgn(me, Some(CreateRoundRectRgn(0, 0, r.w as i32 + 1, r.h as i32 + 1, d, d)), true) };
}
/// Whoever moves the window among the others may leave its edge behind.
fn above(me: HWND, edge: HWND) {
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: windows of ours, and only their order.
    unsafe {
        let _ = SetWindowPos(edge, Some(me), 0, 0, 0, 0, how);
        let _ = SetWindowPos(me, Some(edge), 0, 0, 0, 0, how);
    }
}
fn around(me: HWND, edge: HWND) {
    let (r, e) = (frame_of(me), (EDGE * scale(me)).round());
    move_to(edge, Rect::new(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), SET_WINDOW_POS_FLAGS(0));
}
/// Black, with a hair of metal at its outside.
fn draw(edge: HWND) {
    let (r, k) = (frame_of(edge), scale(edge));
    let (wide, tall, e) = (r.w as i32, r.h as i32, (EDGE * k).round());
    if wide < 40 || tall < 40 {
        return;
    }
    let round = radius(r.w - 2.0 * e, r.h - 2.0 * e);
    let form = |at: Rect, radius: f64| Form { at, radius, within: r, scale: k };
    let outer = form(Rect::new(0.0, 0.0, r.w, r.h), round + e);
    let inner = form(Rect::new(e, e, r.w - 2.0 * e, r.h - 2.0 * e), round);
    let ring = (round + e + 2.0) as i32;
    // SAFETY: every handle is given back here; the picture has room for all that is written into it.
    unsafe {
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
        if let Ok(picture) = CreateDIBSection(Some(paper), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let to = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (wide * tall) as usize);
            for y in 0..tall {
                for x in 0..wide {
                    // The middle is clear, and it is most of it.
                    let far = |v: i32, all: i32| v >= ring && v < all - ring;
                    let near = |v: i32, all: i32| f64::from(v) < e + 1.0 || f64::from(all - v) < e + 1.0;
                    if !(near(x, wide) || near(y, tall)) && (far(x, wide) || far(y, tall)) {
                        continue;
                    }
                    let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let out = outside(&outer, px, py);
                    let a = (0.5 - out).clamp(0.0, 1.0) * (outside(&inner, px, py) + 0.5).clamp(0.0, 1.0);
                    let metal = 74.0 * (1.0 - (out + 0.9 * k).abs() / (0.9 * k)).clamp(0.0, 1.0);
                    let c = (metal * a) as u32;
                    to[(y * wide + x) as usize] = ((a * 255.0) as u32) << 24 | c << 16 | c << 8 | c;
                }
            }
            let old = SelectObject(paper, picture.into());
            let blend = BLENDFUNCTION { SourceConstantAlpha: 255, AlphaFormat: 1, ..Default::default() };
            let (size, from) = (SIZE { cx: wide, cy: tall }, POINT::default());
            let _ = UpdateLayeredWindow(
                edge,
                None,
                None,
                Some(&size),
                Some(paper),
                Some(&from),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(paper, old);
            let _ = DeleteObject(picture.into());
        }
        let _ = DeleteDC(paper);
    }
}
/// The form that is wanted, as wide and high as the phone is.
fn fit(w: f64, h: f64) -> (f64, f64) {
    let r = ratio();
    if w / h > r {
        ((h * r).round(), h)
    } else {
        (w, (w / r).round())
    }
}
fn both(l: LPARAM) -> (i32, i32) {
    (i32::from(l.0 as i16), i32::from((l.0 >> 16) as i16))
}
unsafe extern "system" fn on_edge(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let me = HWND(OWNER.load(SeqCst) as _);
    // SAFETY: windows of this thread, and what the system hands over for the length of the call.
    unsafe {
        match m {
            WM_NCHITTEST => {
                let (r, grip) = (frame_of(h), GRIP * scale(h));
                let (x, y) = both(l);
                let (x, y) = (f64::from(x) - r.x, f64::from(y) - r.y);
                let (left, right, up, down) = (x < grip, x > r.w - grip, y < grip, y > r.h - grip);
                let at = match (left, right, up, down) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    _ => HTCAPTION,
                };
                return LRESULT(at as isize);
            }
            WM_MOUSEACTIVATE => {
                let _ = SetForegroundWindow(me);
                return LRESULT(MA_NOACTIVATE as isize);
            }
            WM_ENTERSIZEMOVE => {
                g(|g| g.resizing.set(false));
            }
            WM_SIZING => {
                g(|g| g.resizing.set(true));
                let r = &mut *(l.0 as *mut RECT);
                let e = 2.0 * (EDGE * scale(h)).round();
                let wide = f64::from(r.right - r.left).max(150.0 * scale(h) + e) - e;
                let (nw, nh) = ((wide + e) as i32, ((wide / ratio()).round() + e) as i32);
                if matches!(w.0 as u32, WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
                    r.left = r.right - nw;
                } else {
                    r.right = r.left + nw;
                }
                if matches!(w.0 as u32, WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
                    r.top = r.bottom - nh;
                } else {
                    r.bottom = r.top + nh;
                }
                return LRESULT(1);
            }
            WM_EXITSIZEMOVE => {
                if !g(|g| g.resizing.replace(false)) {
                    say("moved");
                    return LRESULT(0);
                }
                let r = frame_of(me);
                let size = r.w.max(r.h) / super::real(r.x + r.w / 2.0, r.y + r.h / 2.0, scale(me)) * 100.0;
                super::SIZE.store(size.round() as u32, SeqCst);
                say(&format!("sized {size:.0}"));
            }
            WM_WINDOWPOSCHANGED => {
                let p = &*(l.0 as *const WINDOWPOS);
                if !p.flags.contains(SWP_NOSIZE) {
                    draw(h);
                }
                if IsWindowVisible(h).as_bool() {
                    let (r, e) = (frame_of(h), (EDGE * scale(h)).round());
                    move_to(me, Rect::new(r.x + e, r.y + e, r.w - 2.0 * e, r.h - 2.0 * e), SWP_NOSENDCHANGING);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

// ---- the mouse and the keyboard

const DISCONNECT: usize = 413;
fn aim(l: LPARAM) {
    let me = g(|g| g.me.get());
    let (r, (x, y)) = (frame_of(me), both(l));
    // SAFETY: standard child button owned by this window.
    unsafe {
        let mut button = GetDlgItem(Some(me), DISCONNECT as i32).unwrap_or_default();
        if y < 46 && g(|g| g.buttons.get() == 0) {
            if button.is_invalid() {
                button = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("BUTTON"),
                    w!("연결 끊기"),
                    WS_CHILD,
                    0,
                    0,
                    0,
                    0,
                    Some(me),
                    Some(HMENU(DISCONNECT as _)),
                    None,
                    None,
                )
                .unwrap_or_default();
            }
            if !button.is_invalid() {
                let _ = SetWindowPos(
                    button,
                    Some(HWND_TOP),
                    (r.w as i32 - 104) / 2,
                    6,
                    104,
                    34,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        } else if !button.is_invalid() {
            let _ = ShowWindow(button, SW_HIDE);
        }
    }
    let (w, h) = points();
    let at = (f64::from(x) / r.w.max(1.0) * w, f64::from(y) / r.h.max(1.0) * h);
    if !g(|g| g.inside.replace(true)) {
        let mut t = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: me,
            dwHoverTime: 0,
        };
        // SAFETY: a structure of the size that is told.
        let _ = unsafe { TrackMouseEvent(&mut t) };
        give(Do::Enter);
    }
    g(|g| g.at.set(at));
    hover(touch::on_bar(at, (w, h)));
    give(Do::Aim { x: at.0, y: at.1, buttons: g(|g| g.buttons.get()) });
}
/// Two fingers on a trackpad. They come in small pieces where a wheel comes in whole ones. On the phone they are a finger on
/// the glass; brought together, or up from the lower edge, they lead to its home screen. Says whether that was it.
fn fingers(m: u32, w: WPARAM) -> bool {
    let turned = i32::from((w.0 >> 16) as i16);
    // SAFETY: a plain question.
    let now = unsafe { GetTickCount64() };
    let gone = now.saturating_sub(g(|g| g.touched.get()));
    let pinch = w.0 & 8 != 0 && m == WM_MOUSEWHEEL;
    if turned % 120 == 0 && gone > 700 && !pinch {
        return false;
    }
    g(|g| g.touched.set(now));
    if gone > 250 {
        g(|g| {
            g.going.set(0);
            g.went.set(false);
        });
    }
    if g(|g| g.went.get()) {
        return true;
    }
    let (_, h) = points();
    let low = m == WM_MOUSEWHEEL && g(|g| g.at.get().1) > h - 44.0;
    if pinch || low {
        let sum = g(|g| g.going.get()) + turned;
        g(|g| g.going.set(sum));
        if sum < -90 {
            g(|g| g.went.set(true));
            give(Do::Home);
        }
        return true;
    }
    let by = f64::from(turned) * 0.6;
    give(if m == WM_MOUSEWHEEL { Do::Pan(0.0, by) } else { Do::Pan(-by, 0.0) });
    true
}
/// The bar gets a little larger under the pointer.
fn hover(on: bool) {
    if g(|g| g.near.get() && g.on_bar.replace(on) != on) {
        bar();
    }
}
/// Draws the bar where the phone has its own, so that the two are one where it shows that, and there is always one.
fn bar() {
    let (me, bar, shown, on) = g(|g| (g.me.get(), g.bar.get(), g.shown.get(), g.on_bar.get()));
    if bar.is_invalid() {
        return;
    }
    let r = frame_of(me);
    // SAFETY: plain questions, and a window of ours.
    unsafe {
        if !shown || !IsWindowVisible(me).as_bool() {
            let _ = ShowWindow(bar, SW_HIDE);
            return;
        }
    }
    let k = r.w.min(r.h) / 390.0;
    let (long, thick) = if on { (150.0 * k, 7.0 * k) } else { (134.0 * k, 5.0 * k) };
    let air = (3.0 * k).ceil();
    let (wide, tall) = ((long + 2.0 * air).ceil(), (thick + 2.0 * air).ceil());
    let at = Rect::new((r.x + (r.w - wide) / 2.0).round(), (r.y + r.h - 8.0 * k - thick - air).round(), wide, tall);
    let whole = Rect::new(0.0, 0.0, wide, tall);
    let form = Form { at: Rect::new(air, air, long, thick), radius: thick / 2.0, within: whole, scale: k };
    paint(bar, at, |x, y| {
        let out = outside(&form, x, y);
        let white = (0.5 - out).clamp(0.0, 1.0) * if on { 1.0 } else { 0.9 };
        // A soft dark rim, so that it is seen on white as well.
        let dark = (1.0 - out.max(0.0) / air).clamp(0.0, 1.0).powi(2) * 0.4;
        let a = white + dark * (1.0 - white);
        (a, white)
    });
    // SAFETY: a window of ours that never takes the keyboard.
    let _ = unsafe { ShowWindow(bar, SW_SHOWNOACTIVATE) };
}
/// Gives a layered window its picture: how much of it covers, and how much of that is white, for each point.
fn paint(to: HWND, at: Rect, f: impl Fn(f64, f64) -> (f64, f64)) {
    let (wide, tall) = (at.w as i32, at.h as i32);
    if wide < 1 || tall < 1 {
        return;
    }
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
    // SAFETY: every handle is given back here; the picture has room for all that is written into it.
    unsafe {
        let paper = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        if let Ok(picture) = CreateDIBSection(Some(paper), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let all = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (wide * tall) as usize);
            for (i, p) in all.iter_mut().enumerate() {
                let (a, white) = f(f64::from(i as i32 % wide) + 0.5, f64::from(i as i32 / wide) + 0.5);
                let c = (white * 255.0) as u32;
                *p = ((a * 255.0) as u32) << 24 | c << 16 | c << 8 | c;
            }
            let old = SelectObject(paper, picture.into());
            let blend = BLENDFUNCTION { SourceConstantAlpha: 255, AlphaFormat: 1, ..Default::default() };
            let (size, from) = (SIZE { cx: wide, cy: tall }, POINT::default());
            let place = POINT { x: at.x as i32, y: at.y as i32 };
            let _ = UpdateLayeredWindow(
                to,
                None,
                Some(&place),
                Some(&size),
                Some(paper),
                Some(&from),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(paper, old);
            let _ = DeleteObject(picture.into());
        }
        let _ = DeleteDC(paper);
    }
}
fn press(button: u8, down: bool, l: LPARAM) {
    let me = g(|g| {
        g.buttons.set(if down { g.buttons.get() | button } else { g.buttons.get() & !button });
        g.me.get()
    });
    // SAFETY: a window of this thread. What is held is followed beyond its edge.
    unsafe {
        if down {
            SetCapture(me);
            let _ = SetForegroundWindow(me);
        } else if g(|g| g.buttons.get()) == 0 {
            let _ = ReleaseCapture();
        }
    }
    aim(l);
}
fn key(w: WPARAM, l: LPARAM, up: bool) {
    let (scan, extended) = (((l.0 >> 16) & 0xFF) as u32, l.0 & (1 << 24) != 0);
    let caps = g(|g| g.caps.get());
    let Some(k) = keys::at(scan, extended, w.0 as u16, caps, Whose::Phone) else { return };
    // With the key that is the command key there.
    if let (keys::Key::Plain(p), true) = (k, g(|g| g.held.borrow().commands())) {
        match p {
            // Copied there: that is newer than what is here, and comes along when the person leaves.
            0x06 | 0x1B if !up => {
                hands::same_now();
                g(|g| g.copied.set(true));
            }
            0x19 if !up && hands::newer_here() => {
                give(Do::Carry(Order::Paste));
                return;
            }
            _ => {}
        }
    }
    for s in g(|g| g.held.borrow_mut().next(k, up)) {
        give(Do::Say(s));
    }
}
fn free() {
    g(|g| {
        g.buttons.set(0);
        *g.held.borrow_mut() = Held::default();
    });
    give(Do::Free);
}
fn asked(what: usize) {
    let tap = |m: u16| {
        give(Do::Say(Say::Media(m)));
        give(Do::Say(Say::Media(0)));
    };
    match what {
        5 => {
            if !g(|g| g.card.get()) {
                let me = g(|g| g.me.get());
                let r = frame_of(me);
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let long = super::long_side(x, y, scale(me), f64::MAX);
                let factor = long / r.w.max(r.h).max(1.0);
                let (width, height) = ((r.w * factor).round(), (r.h * factor).round());
                move_to(
                    me,
                    Rect::new((x - width / 2.0).round(), (y - height / 2.0).round(), width, height),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        0 => by_itself(false),
        1 => by_itself(true),
        2 => give(Do::Home),
        3 => (0..2).for_each(|_| tap(0x0223)),
        4 => {
            give(Do::Say(Say::Keys([8, 0, 0x2C, 0, 0, 0, 0, 0])));
            give(Do::Say(Say::Keys([0; 8])));
        }
        _ => {}
    }
}

/// The bar only shows itself: what is pressed there goes to the phone below it.
unsafe extern "system" fn on_bar(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    unsafe { DefWindowProcW(h, m, w, l) }
}
unsafe extern "system" fn on_glass(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    // SAFETY: windows of this thread, and what the system hands over for the length of the call.
    unsafe {
        match m {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut p);
                FillRect(dc, &p.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                let _ = EndPaint(h, &p);
                return zero;
            }
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                if !p.flags.contains(SWP_NOSIZE) && p.cx > 0 && p.cy > 0 {
                    let (w, h) = fit(f64::from(p.cx), f64::from(p.cy));
                    (p.cx, p.cy) = (w as i32, h as i32);
                }
                // The form it hangs in has the round corners, and stays above it when it gets the keyboard.
                if !p.flags.contains(SWP_NOZORDER) && g(|g| g.card.get()) && p.hwndInsertAfter != HWND_BOTTOM {
                    let rim = FindWindowW(w!("Tauri Window"), w!("Slide Over")).unwrap_or_default();
                    if p.hwndInsertAfter != HWND_NOTOPMOST && !rim.is_invalid() && IsWindowVisible(rim).as_bool() {
                        p.hwndInsertAfter = rim;
                    }
                }
                return zero;
            }
            WM_WINDOWPOSCHANGED => {
                let p = &*(l.0 as *const WINDOWPOS);
                if !p.flags.contains(SWP_NOSIZE) {
                    lay();
                    if g(|g| g.card.get()) {
                        corners(h);
                    }
                }
                if g(|g| g.near.get()) {
                    bar();
                }
                let (card, edge) = g(|g| (g.card.get(), g.edge.get()));
                if !card && IsWindowVisible(edge).as_bool() {
                    around(h, edge);
                    if !p.flags.contains(SWP_NOSIZE) {
                        corners(h);
                    }
                    if !p.flags.contains(SWP_NOMOVE | SWP_NOSIZE) {
                        shade::hide("phone");
                        SetTimer(Some(h), REST, 180, None);
                    }
                }
                return zero;
            }
            WM_TIMER => {
                if w.0 != LOOK {
                    let _ = KillTimer(Some(h), w.0);
                }
                match w.0 {
                    LOOK => check(h),
                    SETTLE => settle(h),
                    REST if !g(|g| g.card.get()) && !IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() => {
                        let edge = g(|g| g.edge.get());
                        above(h, edge);
                        let (at, k) = (frame_of(edge), scale(h));
                        let screen = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                        let _ = GetMonitorInfoW(screen, &mut m);
                        let e = EDGE * k;
                        let radius = radius(at.w - 2.0 * e, at.h - 2.0 * e) + e;
                        let within = crate::displays::rect(m.rcMonitor);
                        shade::show("phone", h.0 as isize, Form { at, radius, within, scale: k });
                    }
                    AGAIN if g(|g| g.video.get()).is_invalid() => {
                        g(|g| g.again.get().map(|a| a.send(())));
                    }
                    _ => {}
                }
                return zero;
            }
            // What can be pressed at the edges of the phone says so.
            WM_SETCURSOR if (l.0 & 0xFFFF) as u32 == HTCLIENT && g(|g| g.near.get()) => {
                let hand = touch::is_edge(g(|g| g.at.get()), points());
                SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
                return LRESULT(1);
            }
            WM_SETCURSOR if (l.0 & 0xFFFF) as u32 == HTCLIENT && g(|g| g.heard.get()) => {
                // The phone has a pointer of its own.
                SetCursor(None);
                return LRESULT(1);
            }
            WM_MOUSEMOVE => aim(l),
            WM_MOUSELEAVE => {
                if let Ok(button) = GetDlgItem(Some(h), DISCONNECT as i32) {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&mut cursor).is_err() || WindowFromPoint(cursor) != button {
                        let _ = ShowWindow(button, SW_HIDE);
                    }
                }
                g(|g| g.inside.set(false));
                hover(false);
            }
            WM_LBUTTONDOWN => press(1, true, l),
            WM_LBUTTONUP => press(1, false, l),
            WM_RBUTTONDOWN => press(2, true, l),
            WM_RBUTTONUP => press(2, false, l),
            WM_MBUTTONDOWN => press(4, true, l),
            WM_MBUTTONUP => press(4, false, l),
            WM_INPUT => {
                for one in g(|g| g.pads.borrow_mut().read(HRAWINPUT(l.0 as _))) {
                    if one.fingers.len() > 1 && GetTickCount64().saturating_sub(g(|g| g.told.get())) > 3000 {
                        g(|g| g.told.set(GetTickCount64()));
                        let (inside, shown, b) = g(|g| (g.inside.get(), g.shown.get(), g.buttons.get()));
                        let n = one.fingers.len();
                        hands::note(&format!(
                            "{n} fingers, inside {inside}, shown {shown}, held {b}, pressed {}",
                            one.pressed
                        ));
                    }
                    let ours = g(|g| g.inside.get() && g.shown.get() && g.buttons.get() == 0) && !one.pressed;
                    give(Do::Pad(if ours { one.fingers } else { Vec::new() }));
                }
            }
            // The same fingers once more, as the system understands them.
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if g(|g| g.near.get()) && touch::felt() => {
                return zero;
            }
            // The fingers themselves were not told. What the system makes of them is, and a finger goes along with that.
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL
                if g(|g| g.near.get()) && (i32::from((w.0 >> 16) as i16) % 120 != 0 || touch::rolls()) =>
            {
                let by = f64::from(i32::from((w.0 >> 16) as i16)) * 0.6;
                give(if m == WM_MOUSEWHEEL { Do::Pan(0.0, by) } else { Do::Pan(-by, 0.0) });
                return zero;
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if !g(|g| g.near.get()) && fingers(m, w) => return zero,
            WM_MOUSEHWHEEL => return zero,
            WM_MOUSEWHEEL => {
                let turned = g(|g| g.turn.get()) + i32::from((w.0 >> 16) as i16);
                // The phone goes further for one than Windows does for a whole notch.
                g(|g| g.turn.set(turned % 60));
                if turned / 60 != 0 {
                    give(Do::Wheel(turned / 60));
                }
                return zero;
            }
            // Closing it stays with Windows.
            WM_SYSKEYDOWN if w.0 as u16 == VK_F4.0 => return DefWindowProcW(h, m, w, l),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                key(w, l, false);
                return zero;
            }
            WM_KEYUP | WM_SYSKEYUP => {
                key(w, l, true);
                return zero;
            }
            WM_CHAR | WM_SYSCHAR => return zero,
            WM_SETFOCUS if !g(|g| g.card.get()) => {
                // It has come before the others: its edge and its shadow come along.
                shade::hide("phone");
                SetTimer(Some(h), REST, 60, None);
            }
            WM_KILLFOCUS => {
                free();
                if g(|g| g.copied.take() || g.near.get() && g.shown.get()) {
                    give(Do::Carry(Order::Fetch));
                }
            }
            WM_DROPFILES => {
                let drop = HDROP(w.0 as _);
                let many = DragQueryFileW(drop, u32::MAX, None);
                let all = (0..many.min(200)).map(|n| {
                    let mut b = vec![0u16; DragQueryFileW(drop, n, None) as usize + 1];
                    let len = DragQueryFileW(drop, n, Some(&mut b)) as usize;
                    std::path::PathBuf::from(String::from_utf16_lossy(&b[..len]))
                });
                let all: Vec<_> = all.filter(|p| p.is_file()).collect();
                DragFinish(drop);
                if !all.is_empty() {
                    give(Do::Carry(Order::Files(all)));
                }
                return zero;
            }
            WM_COMMAND if w.0 == DISCONNECT && l.0 != 0 => {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                return zero;
            }
            WM_CLOSE => {
                if g(|g| g.near.get()) {
                    touch::enough();
                } else {
                    g(|g| g.again.get().map(|a| a.send(())));
                }
                lose();
                return zero;
            }
            BEGAN => {
                let hook = SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_NAMECHANGE,
                    None,
                    Some(event),
                    w.0 as u32,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                let old = g(|g| g.hook.replace(hook));
                if !old.is_invalid() {
                    let _ = UnhookWinEvent(old);
                }
                return zero;
            }
            PULLED => {
                // The hand still holds it: it goes to where the hand lets go.
                let Some(p) = touch::pulled() else { return zero };
                let front = GetForegroundWindow() == h;
                let _ = SetForegroundWindow(h);
                let _ = ReleaseCapture();
                g(|g| g.buttons.set(0));
                let began = GetTickCount64();
                let taken = crate::dock::carried(h.0 as isize, &p);
                let ms = GetTickCount64() - began;
                hands::note(&format!("carried by hand for {ms} ms, in front {front}, taken {taken:?}"));
                if !taken.unwrap_or(false) {
                    if let Some(n) = touch::into_downloads(&p) {
                        say(&format!("carried file {n}"));
                    }
                }
                return zero;
            }
            TAKEN => {
                match w.0 {
                    0 => lose(),
                    v => take(HWND(v as _)),
                }
                return zero;
            }
            ASKED => {
                asked(w.0);
                return zero;
            }
            HEARD => {
                g(|g| g.heard.set(w.0 != 0));
                say(if w.0 != 0 { "hands 1" } else { "hands 0" });
                return zero;
            }
            FORMED => {
                // Now it is known which one it is.
                screen();
                if g(|g| g.shown.get()) {
                    if !g(|g| g.card.get()) {
                        move_to(h, home(h), SWP_NOSENDCHANGING);
                    }
                    lay();
                    say(&format!("turned {}", u8::from(ratio() > 1.0)));
                }
                return zero;
            }
            OVER => PostQuitMessage(0),
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn class(name: PCWSTR, f: WNDPROC) {
    // SAFETY: static functions and names; the picture is that of this program.
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let c = WNDCLASSW {
            lpfnWndProc: f,
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(module.into()), PCWSTR(32512 as _)).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&c);
    }
}
pub fn run(device: Option<String>, pace: f64, caps: bool) {
    // SAFETY: before anything else of this process has asked for a size.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let near = device.as_deref() == Some(super::NEAR);
    if !near {
        receiver::bind();
    }
    class(w!("ChakPhone"), Some(on_glass));
    class(w!("ChakPhoneEdge"), Some(on_edge));
    class(w!("ChakPhoneBar"), Some(on_bar));
    // SAFETY: windows of this thread, which has the loop they need.
    unsafe {
        let make = |ex, name, title, owner| {
            CreateWindowExW(ex, name, title, WS_POPUP, 0, 0, 390, 844, owner, None, None, None)
        };
        let Ok(me) = make(WINDOW_EX_STYLE(0), w!("ChakPhone"), w!("iPhone"), None) else { return };
        OWNER.store(me.0 as isize, SeqCst);
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let Ok(edge) = make(ex, w!("ChakPhoneEdge"), w!(""), Some(me)) else { return };
        let ex = ex | WS_EX_TRANSPARENT;
        let bar =
            if near { make(ex, w!("ChakPhoneBar"), w!(""), Some(me)).unwrap_or_default() } else { HWND::default() };
        // The phone has its own way to write Hangul.
        ImmAssociateContext(me, Default::default());
        // Its corners are ours.
        let square = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(me, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const square).cast(), 4);
        let (hands, does) = channel();
        let walks = hands.clone();
        let (again, asked) = channel();
        g(|g| {
            g.me.set(me);
            g.edge.set(edge);
            g.bar.set(bar);
            g.caps.set(caps);
            g.near.set(near);
            let _ = g.hands.set(hands);
            let _ = g.again.set(again);
        });
        DragAcceptFiles(me, true);
        let to = me.0 as isize;
        let post = move |m: u32, w: usize| {
            let _ = PostMessageW(Some(HWND(to as _)), m, WPARAM(w), LPARAM(0));
        };
        let tell = move |n| match n {
            hands::News::There(on) => post(HEARD, usize::from(on)),
            hands::News::Model(m) => {
                say(&format!("model {m}"));
                if kind::set(&m) {
                    post(FORMED, 0);
                }
            }
            hands::News::Pace(p) => say(&format!("pace {p:.3}")),
            hands::News::Learnt(Some(r)) => say(&format!("learnt {r}")),
            hands::News::Learnt(None) => say("learnt"),
            hands::News::Carried(h) => say(&match h {
                Heard::Text(_) => "carried text".into(),
                Heard::Pasted(_) => "carried picture".into(),
                Heard::File(p) => format!("carried file {}", p.file_name().unwrap_or_default().to_string_lossy()),
                Heard::Gone => "carried gone".into(),
                Heard::Copied => "carried copied".into(),
                _ => return,
            }),
            hands::News::NotCarried => say("carried nothing"),
            hands::News::VideoFailed => say("video-failed"),
            hands::News::Fading => say("fading"),
            hands::News::Locked => say("locked"),
            hands::News::DeveloperOff => say("developer-off"),
            hands::News::NotFound => say("not-found"),
            hands::News::PairFailed => say("pair-failed"),
            hands::News::ImageFailed => say("image-failed"),
            hands::News::Reached(there) => say(if there { "reached 1" } else { "reached 0" }),
        };
        if near {
            hands::note(&format!("the trackpad tells its fingers: {}", crate::swipe::listen(me)));
            if let Err(e) = windows::Win32::System::Ole::OleInitialize(None) {
                eprintln!("phone: drag: {e}");
            }
            let side = GetSystemMetrics(SM_CYSCREEN).clamp(900, 2532) as u32;
            std::thread::spawn(move || {
                touch::pictures(&asked, side, |h| post(TAKEN, h.unwrap_or(0) as usize), tell);
            });
            std::thread::spawn(move || touch::run(&does, tell, move || post(PULLED, 0)));
        } else {
            std::thread::spawn(move || receiver::keep(&asked, |id| post(BEGAN, id as usize)));
            std::thread::spawn(move || hands::run(&does, device.as_deref(), pace, tell));
        }
        let bring = g(|g| g.again.get().cloned());
        // Nobody speaks any more: the app is gone, however it went.
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if let Some((id, model)) = line.strip_prefix("device\t").and_then(|d| d.split_once('\t')) {
                    let _ = walks.send(Do::Device(id.to_owned()));
                    if kind::set(model) {
                        post(FORMED, 0);
                    }
                    continue;
                }
                if let Some(order) = match line.split_once('\t').map_or(line.as_str(), |l| l.0) {
                    "fetch" => Some(Order::Fetch),
                    "paste" => Some(Order::Paste),
                    "choose" => Some(Order::Choose),
                    "files" => Some(Order::Files(line.split('\t').skip(1).map(Into::into).collect())),
                    _ => None,
                } {
                    let _ = walks.send(Do::Carry(order));
                    continue;
                }
                if line == "open" {
                    if near && touch::opening() {
                        continue;
                    }
                    let _ = bring.as_ref().map(|b| b.send(()));
                    continue;
                }
                if line == "learn" {
                    let _ = walks.send(Do::Learn);
                    continue;
                }
                if let Some(r) = line.strip_prefix("reach ") {
                    let way = r.parse();
                    if let Ok(way) = way {
                        let _ = walks.send(Do::Reach(way));
                    }
                    continue;
                }
                if let Some(n) = line.strip_prefix("size ").and_then(|n| n.parse().ok()) {
                    super::SIZE.store(n, SeqCst);
                    post(ASKED, 5);
                    continue;
                }
                let all = ["card", "free", "home", "apps", "search"];
                if let Some(i) = all.iter().position(|w| *w == line) {
                    post(ASKED, i);
                }
            }
            post(OVER, 0);
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

/// A window as the receiver has it, with a picture from a file, for tests.
#[cfg(feature = "probe")]
pub fn stand_in() {
    static PICTURE: std::sync::OnceLock<(i32, i32, Vec<u8>)> = std::sync::OnceLock::new();
    unsafe extern "system" fn on(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: a window of this thread and a picture that stays.
        unsafe {
            match m {
                WM_PAINT => {
                    let mut p = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut p);
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    FillRect(dc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                    if let Some((wide, tall, px)) = PICTURE.get() {
                        let side = GetPropW(h, w!("side")).0 as usize != 0;
                        let ratio = f64::from(*wide) / f64::from(*tall);
                        let ratio = if side { 1.0 / ratio } else { ratio };
                        let to = part(f64::from(r.right), f64::from(r.bottom), ratio);
                        let info = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: *wide,
                                biHeight: -tall,
                                biPlanes: 1,
                                biBitCount: 32,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        SetStretchBltMode(dc, HALFTONE);
                        let (x, y, w, h) = (to.left - 1, to.top - 1, to.right - to.left + 2, to.bottom - to.top + 2);
                        StretchDIBits(
                            dc,
                            x,
                            y,
                            w,
                            h,
                            0,
                            0,
                            *wide,
                            *tall,
                            Some(px.as_ptr().cast()),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                    let _ = EndPaint(h, &p);
                    return LRESULT(0);
                }
                // A test turns the phone, or takes it away.
                m if m == WM_APP + 50 => {
                    let _ = SetPropW(h, w!("side"), Some(HANDLE(w.0 as _)));
                    let _ = InvalidateRect(Some(h), None, false);
                }
                WM_SIZE => {
                    let _ = InvalidateRect(Some(h), None, false);
                }
                WM_DESTROY => PostQuitMessage(0),
                _ => {}
            }
            DefWindowProcW(h, m, w, l)
        }
    }
    let file = std::env::var_os("OL_PHONE_STAND_IN").unwrap_or_default();
    if let Ok(i) = image::open(file) {
        let i = i.to_rgba8();
        let (w, h) = i.dimensions();
        let mut px = i.into_raw();
        px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        let _ = PICTURE.set((w as i32, h as i32, px));
    }
    std::thread::sleep(std::time::Duration::from_secs(3));
    class(w!("StandIn"), Some(on));
    // SAFETY: a window of this thread, which has its loop.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let title = w!("AirPlay Video Stream");
        let made = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("StandIn"),
            title,
            style,
            300,
            60,
            900,
            1400,
            None,
            None,
            None,
            None,
        );
        if made.is_err() {
            return;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_picture_is_cut_out() {
        let r = part(1800.0, 1800.0, 1170.0 / 2532.0);
        assert_eq!((r.top, r.bottom), (1, 1799));
        assert!((r.left - 485).abs() < 2 && (r.right - 1315).abs() < 2, "{r:?}");
        let r = part(1800.0, 1800.0, 2532.0 / 1170.0);
        assert_eq!((r.left, r.right), (1, 1799));
    }
    #[test]
    fn the_slices_end_under_the_edge() {
        // By itself, in Slide Over in two sizes, and one without round corners.
        for (round, edge) in [(94.0, 18.0), (94.0, 12.0), (63.0, 8.0), (0.0, 12.0)] {
            let cut = slices(round, edge);
            let inset = |r: f64, y: f64| round - (r * r - (round - y).powi(2)).max(0.0).sqrt();
            for (n, (deep, from, to)) in cut.into_iter().enumerate() {
                assert!(n == 0 || cut[n - 1].2 == from);
                assert!(deep >= inset(round + edge, from) - 0.01, "it shows outside at {from}");
                assert!(from == to || deep <= inset(round, to) + 0.01, "there is a gap at {to}");
            }
            // Below them the whole width lies under the edge.
            assert!(inset(round + edge, cut[SLICES - 1].2) <= 0.0, "{round} {edge}: {cut:?}");
        }
    }
    #[test]
    fn it_keeps_its_form() {
        assert_eq!(fit(768.0, 1688.0), (768.0, 1662.0));
        assert_eq!(fit(2000.0, 1000.0), (462.0, 1000.0));
    }
}
