//! Hides a taskbar that stands at the left, above or at the right, where Windows itself cannot hide it, and makes one that
//! stands upright thinner, which Windows cannot do either.
//!
//! Two things keep the windows of the person still. The taskbar is never closed, only made clear and let through by the
//! pointer: closing it makes Windows give every window a new size. And the room it takes is given back without telling
//! anyone, since Explorer answers that message by taking the room again. It comes back over the windows, not beside them.

use crate::push::{self, Owner, Place, Said, Zone};
use crate::{clock::Clock, displays::wide};
use ol_core::window::{Edge, Rect};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, Owned, BOOL, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, GetMonitorInfoW, GetWindowRgnBox, MonitorFromWindow, SetWindowRgn, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, RGN_ERROR,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

const GUARD: &str = "--taskbar-guard";
const LOOK: Duration = Duration::from_millis(66);
/// Looks with the pointer elsewhere before it goes again.
const AWAY: u32 = 6;
/// Looks before the room is taken back. Explorer sets it several times in a row after a move; answering each one
/// would make the windows tremble.
const CALM: u32 = 20;
/// Everything that can be seen in a taskbar is in this one window.
const INSIDE: windows::core::PCWSTR = w!("Windows.UI.Composition.DesktopWindowContentBridge");
/// Looks until the clock is looked for again: icons come and go beside it.
const SEEK: u32 = 60;
const CLEAR: isize = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;

/// What is wanted of the taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Want {
    pub hides: bool,
    pub thin: bool,
    /// Without fading.
    pub still: bool,
}
struct Running {
    want: Want,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    guard: Option<Child>,
}
static NOW: Mutex<Option<Running>> = Mutex::new(None);

pub fn start(want: Want) {
    let same = NOW.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|r| r.want == want);
    match same {
        Some(true) => return,
        Some(false) => stop(),
        None => {}
    }
    let mut now = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    // Lives as long as this pipe, so it notices however this app ends.
    let guard = std::env::current_exe().and_then(|exe| {
        Command::new(exe).arg(GUARD).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    });
    // Without it a crash would leave the person with a taskbar that cannot be seen.
    let Ok(guard) = guard else { return };
    let stop = Arc::new(AtomicBool::new(false));
    let end = stop.clone();
    let thread = std::thread::Builder::new().name("veil".into()).spawn(move || run(&end, want)).ok();
    *now = Some(Running { want, stop, thread, guard: Some(guard) });
}
pub fn stop() {
    VISIBLE.lock().unwrap_or_else(PoisonError::into_inner).clear();
    let Some(mut r) = NOW.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    r.stop.store(true, Ordering::SeqCst);
    if let Some(t) = r.thread.take() {
        let _ = t.join();
    }
    if let Some(mut g) = r.guard.take() {
        let _ = g.kill();
        let _ = g.wait();
    }
    BARS_UP.lock().unwrap_or_else(PoisonError::into_inner).clear();
    give_back();
    crate::attachment::changed();
}
/// The helper that never becomes an app: gives the taskbar back when the app is gone.
pub fn guard() -> bool {
    if std::env::args().nth(1).as_deref() != Some(GUARD) {
        return false;
    }
    // Otherwise the sizes of windows come rounded, and none is recognised.
    // SAFETY: before anything else of this process has asked for a size.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    give_back();
    true
}

/// Every taskbar as Windows has it. Does nothing to one that is as it should be.
pub fn give_back() {
    for h in bars() {
        // SAFETY: a window of the system that is asked for its style and form; one that is gone answers with zero.
        let (clear, cut) = unsafe {
            let form = GetWindowRgnBox(h, &mut RECT::default());
            (GetWindowLongPtrW(h, GWL_EXSTYLE) & CLEAR == CLEAR, form != RGN_ERROR)
        };
        if clear {
            veil(h, 255);
        }
        if cut {
            shape(h, None);
        }
        if clear || cut {
            reserve(h);
        }
    }
}
/// How wide an upright taskbar is when it is thin, and how far what is in it moves. The marks of the running apps stand at
/// the left of it and come to lie right at the cut.
fn thinned(width: i32, at: Side) -> (i32, i32) {
    let (thin, marks) = ((width * 3 / 4).max(2) & !1, width * 10 / 96);
    (thin, if at == Side::Left { -marks } else { width - thin - marks })
}
/// What can be seen of a taskbar.
type Frame = ol_core::window::Rect;
type Follow = fn();
static VISIBLE: Mutex<Vec<(RECT, RECT)>> = Mutex::new(Vec::new());
static FOLLOW: Mutex<Option<Follow>> = Mutex::new(None);

pub fn follow_edge(f: Follow) {
    *FOLLOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(f)
}
fn publish(screen: RECT, room: RECT) {
    let mut bars = VISIBLE.lock().unwrap_or_else(PoisonError::into_inner);
    if bars.iter().any(|(s, b)| *s == screen && *b == room) {
        return;
    }
    bars.retain(|(s, _)| *s != screen);
    bars.push((screen, room));
    drop(bars);
    let f = *FOLLOW.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(f) = f {
        f()
    }
}
fn visible(screen: RECT, bar: RECT, at: Side, alpha: u8) -> RECT {
    let room = beside(screen, bar, at);
    let value = |x: i32, y: i32| x + ((y - x) * i32::from(alpha)).div_euclid(255);
    RECT {
        left: value(screen.left, room.left),
        right: value(screen.right, room.right),
        top: value(screen.top, room.top),
        bottom: value(screen.bottom, room.bottom),
    }
}
/// One physical pixel overlaps a visible boundary regardless of scale.
pub fn attached(frame: Frame, work: Frame) -> Frame {
    let v = visible_room(frame, work);
    let x = (v.x - 1.).max(frame.x);
    let y = (v.y - 1.).max(frame.y);
    Frame::new(x, y, (v.x + v.w + 1.).min(frame.x + frame.w) - x, (v.y + v.h + 1.).min(frame.y + frame.h) - y)
}
pub fn visible_room(frame: Frame, work: Frame) -> Frame {
    let bars = VISIBLE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((s, b)) = bars.iter().find(|(s, _)| {
        f64::from(s.left) == frame.x
            && f64::from(s.top) == frame.y
            && f64::from(s.right - s.left) == frame.w
            && f64::from(s.bottom - s.top) == frame.h
    }) else {
        return work;
    };
    let x = if s.left != b.left || s.right != b.right { b.left.into() } else { work.x };
    let y = if s.top != b.top || s.bottom != b.bottom { b.top.into() } else { work.y };
    Frame::new(
        x,
        y,
        if s.left != b.left || s.right != b.right { f64::from(b.right - b.left) } else { work.w },
        if s.top != b.top || s.bottom != b.bottom { f64::from(b.bottom - b.top) } else { work.h },
    )
}
fn part(bar: RECT, at: Side, thin: bool) -> RECT {
    let (w, _) = thinned(bar.right - bar.left, at);
    match at {
        Side::Left if thin => RECT { right: bar.left + w, ..bar },
        Side::Right if thin => RECT { left: bar.right - w, ..bar },
        _ => bar,
    }
}
/// Cuts the empty margins off and moves the inside to the edge, or undoes both. Explorer does not notice, and keeps the
/// whole width to itself, so the room is set apart from this.
fn shape(h: HWND, thin: Option<(RECT, Side)>) {
    // SAFETY: windows of the system. The form belongs to it once it is set.
    unsafe {
        let Ok(inside) = FindWindowExW(Some(h), None, INSIDE, None) else { return };
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let Some((bar, at)) = thin else {
            let _ = SetWindowPos(inside, None, 0, 0, 0, 0, how);
            SetWindowRgn(h, None, true);
            return;
        };
        let (seen, (_, x)) = (part(bar, at, true), thinned(bar.right - bar.left, at));
        let _ = SetWindowPos(inside, None, x, 0, 0, 0, how);
        let form = CreateRectRgn(seen.left - bar.left, 0, seen.right - bar.left, bar.bottom - bar.top);
        SetWindowRgn(h, Some(form), true);
    }
}
/// Whether it is still cut: Explorer puts everything back when it lays the taskbar out anew.
fn is_shaped(h: HWND, bar: RECT, at: Side) -> bool {
    let mut r = RECT::default();
    let x = thinned(bar.right - bar.left, at).1;
    // SAFETY: live outputs.
    unsafe {
        let ok = FindWindowExW(Some(h), None, INSIDE, None).is_ok_and(|i| GetWindowRect(i, &mut r).is_ok());
        ok && r.left - bar.left == x && GetWindowRgnBox(h, &mut RECT::default()) != RGN_ERROR
    }
}
/// Gives a taskbar that is seen all the time its room again, as Explorer does.
fn reserve(h: HWND) {
    let Some((bar, m)) = places(h) else { return };
    let (at, now) = (side(bar, m.rcMonitor), m.rcWork);
    let to = match at {
        Side::Left => RECT { left: now.left.max(bar.right), ..now },
        Side::Top => RECT { top: now.top.max(bar.bottom), ..now },
        Side::Right => RECT { right: now.right.min(bar.left), ..now },
        // Windows may be hiding it there.
        Side::Bottom => return,
    };
    if to != now {
        set_room(now, to, SPIF_SENDCHANGE);
    }
}
/// Where a taskbar is, and its screen.
pub(crate) fn places(h: HWND) -> Option<(RECT, MONITORINFO)> {
    let mut bar = RECT::default();
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: live outputs of the sizes given; the handle is only asked about.
    unsafe {
        GetWindowRect(h, &mut bar).ok()?;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool().then_some((bar, m))
    }
}
pub(crate) fn bars() -> Vec<HWND> {
    let mut all = Vec::new();
    // SAFETY: static names; every handle is only passed on.
    unsafe {
        all.extend(FindWindowW(w!("Shell_TrayWnd"), None).ok());
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
            all.push(h);
            last = Some(h);
        }
    }
    all
}
fn veil(h: HWND, seen: u8) {
    // SAFETY: a window of the system. When it is gone, the calls fail and nothing else happens.
    unsafe {
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let new = if seen == 255 { old & !CLEAR } else { old | CLEAR };
        // Fully there before it stops being layered, or it would blink.
        if seen != 255 && new != old {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), seen, LWA_ALPHA);
        if seen == 255 && new != old {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Top,
    Right,
    Bottom,
}
/// At which side of its screen a taskbar stands.
fn side(bar: RECT, screen: RECT) -> Side {
    let (w, h) = (bar.right - bar.left, bar.bottom - bar.top);
    if h >= w {
        if bar.left - screen.left <= screen.right - bar.right {
            Side::Left
        } else {
            Side::Right
        }
    } else if bar.top - screen.top <= screen.bottom - bar.bottom {
        Side::Top
    } else {
        Side::Bottom
    }
}
/// The room with what the taskbar took given back. What other programs keep for themselves stays theirs.
fn freed(room: RECT, screen: RECT, at: Side) -> RECT {
    match at {
        Side::Left => RECT { left: screen.left, ..room },
        Side::Top => RECT { top: screen.top, ..room },
        Side::Right => RECT { right: screen.right, ..room },
        Side::Bottom => RECT { bottom: screen.bottom, ..room },
    }
}
pub(crate) fn at_edge(p: POINT, screen: RECT, at: Side) -> bool {
    inside(p, screen)
        && match at {
            Side::Left => p.x <= screen.left + 1,
            Side::Top => p.y <= screen.top + 1,
            Side::Right => p.x >= screen.right - 2,
            Side::Bottom => p.y >= screen.bottom - 2,
        }
}
pub(crate) fn inside(p: POINT, r: RECT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// What one taskbar does next, from look to look.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Turn {
    pub shown: bool,
    count: u32,
}
impl Turn {
    /// `edge`: the pointer is at the edge. `held`: something of the taskbar is in use.
    pub fn next(self, edge: bool, held: bool) -> Self {
        match (self.shown, edge, held) {
            // Start was opened by its key.
            (false, _, true) => Self { shown: true, count: 0 },
            // Twice, so that a pointer flying past to another screen does not call it.
            (false, true, false) => Self { shown: self.count >= 1, count: if self.count >= 1 { 0 } else { 1 } },
            (true, false, false) if self.count + 1 >= AWAY => Self::default(),
            (true, false, false) => Self { shown: true, count: self.count + 1 },
            (shown, _, _) => Self { shown, count: 0 },
        }
    }
}

struct Seen {
    zone: Option<Zone>,
    h: HWND,
    turn: Turn,
    /// Looks since Explorer took the room.
    taken: u32,
    clock: Option<Clock>,
    /// Looks since the clock was looked for.
    sought: u32,
}
fn run(stop: &AtomicBool, want: Want) {
    let mut seen: Vec<Seen> = Vec::new();
    let mut names = Names::default();
    let mut look = 0u32;
    while !stop.load(Ordering::SeqCst) {
        // Explorer starting anew brings new ones.
        // SAFETY: only asks whether a handle is alive.
        if look.is_multiple_of(15) || seen.iter().any(|s| !unsafe { IsWindow(Some(s.h)) }.as_bool()) {
            let all = bars();
            seen.retain(|s| all.contains(&s.h));
            for h in all {
                if !seen.iter().any(|s| s.h == h) {
                    seen.push(Seen {
                        zone: None,
                        h,
                        turn: Turn { shown: !want.hides, count: 0 },
                        taken: 0,
                        clock: None,
                        sought: 0,
                    });
                }
            }
        }
        look = look.wrapping_add(1);
        for s in &mut seen {
            step(s, &mut names, want);
        }
        if want.hides {
            let mut edges = EDGES_FOR_BARS.lock().unwrap_or_else(PoisonError::into_inner);
            let zones: Vec<_> = seen.iter().filter_map(|s| s.zone).collect();
            if edges.zones != zones {
                edges.zones = zones;
                edges.publish();
            }
        }
        crate::overlay::pump();
        // One that stays has nobody to wait for.
        std::thread::sleep(if want.hides { LOOK } else { 3 * LOOK });
    }
    if want.hides {
        let mut edges = EDGES_FOR_BARS.lock().unwrap_or_else(PoisonError::into_inner);
        edges.zones.clear();
        edges.publish();
    }
}
fn step(s: &mut Seen, names: &mut Names, want: Want) {
    let Some((whole, m)) = places(s.h) else {
        s.zone = None;
        return;
    };
    let at = side(whole, m.rcMonitor);
    // At the bottom Windows hides it itself.
    if at == Side::Bottom {
        publish(
            m.rcMonitor,
            if whole.top >= m.rcMonitor.bottom - 2 { m.rcMonitor } else { beside(m.rcMonitor, whole, at) },
        );
        s.zone = None;
        return;
    }
    let upright = matches!(at, Side::Left | Side::Right);
    let thin = want.thin && upright;
    let bar = part(whole, at, thin);
    publish(m.rcMonitor, visible(m.rcMonitor, bar, at, if !want.hides || s.turn.shown { 255 } else { 0 }));
    if thin && !is_shaped(s.h, whole, at) {
        shape(s.h, Some((whole, at)));
        crate::attachment::changed();
        s.sought = 0;
    }
    let free = freed(m.rcWork, if want.hides { m.rcMonitor } else { beside(m.rcMonitor, bar, at) }, at);
    s.taken = if free == m.rcWork { 0 } else { s.taken + 1 };
    // One that stays is looked at three times less often.
    if s.taken >= if want.hides { CALM } else { CALM / 3 } {
        s.taken = 0;
        // No flag: nobody is told, see above.
        set_room(m.rcWork, free, Default::default());
    }
    if want.hides {
        let screen = crate::displays::rect(m.rcMonitor);
        if s.zone.is_none_or(|z| z.screen != screen || zone(screen, at, z.scale) != Some(z)) {
            // SAFETY: query the monitor of the live Explorer window.
            let monitor = unsafe { MonitorFromWindow(s.h, MONITOR_DEFAULTTONEAREST) };
            let scale = crate::displays::info(monitor).map_or(1., |d| d.scale.max(1.));
            s.zone = zone(screen, at, scale);
        }
        hide(s, names, want.still, (bar, m.rcMonitor, at));
    }
    if thin {
        clock(s, bar, f64::from(whole.right - whole.left) / 48.0);
    }
}
/// The screen without what is seen of the taskbar.
fn beside(screen: RECT, bar: RECT, at: Side) -> RECT {
    match at {
        Side::Left => RECT { left: bar.right, ..screen },
        Side::Top => RECT { top: bar.bottom, ..screen },
        Side::Right => RECT { right: bar.left, ..screen },
        Side::Bottom => RECT { bottom: bar.top, ..screen },
    }
}
// Explorer windows and companions share the actual transition, including the
// interval between a push and Explorer being raised.
#[derive(Default)]
struct BarState {
    origin: (i32, i32),
    shown: bool,
    requested: bool,
}
static BARS_UP: Mutex<Vec<BarState>> = Mutex::new(Vec::new());

pub(crate) fn shown(screen: Rect) -> bool {
    BARS_UP
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|b| b.origin == (screen.x as i32, screen.y as i32) && b.shown)
}

fn zone(screen: Rect, side: Side, scale: f64) -> Option<Zone> {
    let (place, area) = match side {
        Side::Left => (Place::Side(Edge::Left), Rect::new(screen.x, screen.y, 1., screen.h - 1.)),
        Side::Right => (Place::Side(Edge::Right), Rect::new(screen.x + screen.w - 2., screen.y, 1., screen.h - 1.)),
        Side::Top => (Place::Top, Rect::new(screen.x, screen.y, screen.w - 1., 1.)),
        Side::Bottom => return None,
    };
    Some(Zone { screen, area, place, scale, second: true, click: false, in_full: true })
}

struct Edges {
    zones: Vec<Zone>,
    second: bool,
    click: bool,
    listener: Option<push::Listener>,
}
static EDGES_FOR_BARS: Mutex<Edges> =
    Mutex::new(Edges { zones: Vec::new(), second: true, click: false, listener: None });

impl Edges {
    fn publish(&self) {
        let Some(listener) = self.listener.clone() else { return };
        let zones = self.zones.iter().map(|z| Zone { second: self.second, click: self.click, ..*z }).collect();
        push::set(
            Owner::Taskbar,
            zones,
            Arc::new(move |z, said| {
                if said == Said::Open {
                    let mut bars = BARS_UP.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(b) = bars.iter_mut().find(|b| b.origin == (z.screen.x as i32, z.screen.y as i32)) {
                        b.requested = true;
                    }
                }
                listener(z, said);
            }),
        );
    }
}

pub fn configure(second: bool, click: bool, listener: push::Listener) {
    let mut edges = EDGES_FOR_BARS.lock().unwrap_or_else(PoisonError::into_inner);
    edges.second = second;
    edges.click = click;
    edges.listener = Some(listener);
    edges.publish();
}
static EDGES: Mutex<Vec<std::thread::Thread>> = Mutex::new(Vec::new());

pub(crate) fn foreground_changed() {
    for thread in EDGES.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        thread.unpark();
    }
}

pub struct Companion {
    stop: Arc<AtomicBool>,
    pinned: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}
impl Companion {
    pub fn pin(&self, on: bool) {
        self.pinned.store(on, Ordering::Release);
        self.worker.thread().unpark();
    }
}
impl Drop for Companion {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.worker.thread().unpark();
        EDGES.lock().unwrap_or_else(PoisonError::into_inner).retain(|t| t.id() != self.worker.thread().id());
    }
}

fn companion_visible(full: bool, cursor: bool, pinned: bool, bar: bool) -> bool {
    cursor && (!full || pinned || bar)
}

/// Foreground events wake this window. Pointer checks may change visibility,
/// but never reassert topmost while the same window stays visible.
pub fn accompany(hwnd: isize, fold: impl Fn() + Send + 'static) -> Option<Companion> {
    let stop = Arc::new(AtomicBool::new(false));
    let pinned = Arc::new(AtomicBool::new(false));
    let (end, pin) = (stop.clone(), pinned.clone());
    let worker = std::thread::Builder::new()
        .name("edge-window".into())
        .spawn(move || {
            let h = HWND(hwnd as _);
            let mut previous = HWND::default();
            let mut shown = true;
            let mut folded = false;
            let mut since = None;
            let mut taskbars = Vec::new();
            let mut check = Instant::now();
            while !end.load(Ordering::Acquire) {
                let Some((_, m)) = places(h) else { break };
                let screen = m.rcMonitor;
                let mut pointer = POINT::default();
                let mut cursor = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
                let mut bounds = RECT::default();
                // SAFETY: only system queries with initialized output buffers.
                let (front, visible, full, under) = unsafe {
                    let front = GetForegroundWindow();
                    let visible = GetCursorPos(&mut pointer).is_ok()
                        && GetCursorInfo(&mut cursor).is_ok()
                        && cursor.flags == CURSOR_SHOWING;
                    let full = front != h
                        && GetWindowRect(front, &mut bounds).is_ok()
                        && covers(screen, bounds, IsZoomed(front).as_bool());
                    (front, visible, full, GetAncestor(WindowFromPoint(pointer), GA_ROOT))
                };
                let mut bar = false;
                if full && visible && inside(pointer, screen) {
                    let shared = BARS_UP
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .iter()
                        .find(|b| b.origin == (screen.left, screen.top))
                        .map(|b| b.shown);
                    if let Some(up) = shared {
                        bar = up;
                    } else {
                        // Explorer controls the bottom bar itself, including when veil is off.
                        if Instant::now() >= check {
                            taskbars = bars();
                            check = Instant::now() + Duration::from_secs(2);
                        }
                        let at = taskbars
                            .iter()
                            .find_map(|&b| {
                                let (rect, info) = places(b)?;
                                (info.rcMonitor == screen).then(|| side(rect, screen))
                            })
                            .unwrap_or(Side::Bottom);
                        let edge = at_edge(pointer, screen, at);
                        let elapsed = if edge {
                            since.get_or_insert_with(Instant::now).elapsed()
                        } else {
                            since = None;
                            Duration::ZERO
                        };
                        bar = explorer_reveal(Turn::default(), edge, taskbars.contains(&under), visible, full, elapsed)
                            .shown;
                    }
                } else {
                    since = None;
                }
                let fixed = pin.load(Ordering::Acquire);
                let up = companion_visible(full, visible, fixed, bar);
                if end.load(Ordering::Acquire) {
                    break;
                }
                let fold_now = full && fixed && !bar;
                if fold_now && !folded {
                    fold();
                }
                folded = fold_now;
                if up && (!shown || front != previous) {
                    let _ = crate::overlay::show(hwnd);
                } else if !up && shown {
                    crate::overlay::hide(hwnd);
                }
                previous = front;
                shown = up;
                std::thread::park_timeout(if full || !visible { LOOK } else { 4 * LOOK });
            }
        })
        .ok()?;
    EDGES.lock().unwrap_or_else(PoisonError::into_inner).push(worker.thread().clone());
    Some(Companion { stop, pinned, worker })
}

fn covers(screen: RECT, window: RECT, maximized: bool) -> bool {
    !maximized
        && window.left <= screen.left
        && window.top <= screen.top
        && window.right >= screen.right
        && window.bottom >= screen.bottom
}

fn reveal(turn: Turn, requested: bool, held: bool, visible: bool) -> Turn {
    if !visible {
        return Turn::default();
    }
    if requested || held {
        return Turn { shown: true, count: 0 };
    }
    turn.next(false, false)
}

// Only used by companions when Explorer owns auto-hide.
fn explorer_reveal(turn: Turn, edge: bool, held: bool, visible: bool, full: bool, elapsed: Duration) -> Turn {
    if !visible {
        return Turn::default();
    }
    if held || edge && (!full || elapsed >= Duration::from_millis(300)) {
        return Turn { shown: true, count: 0 };
    }
    if full || !turn.shown {
        return Turn::default();
    }
    turn.next(false, false)
}

fn hide(s: &mut Seen, names: &mut Names, still: bool, (bar, screen, at): (RECT, RECT, Side)) {
    let mut p = POINT::default();
    // SAFETY: a live output; the handles are only asked about.
    let (front, under) = unsafe {
        if GetCursorPos(&mut p).is_err() {
            return;
        }
        (GetForegroundWindow(), GetAncestor(WindowFromPoint(p), GA_ROOT))
    };
    let here = inside(p, screen);
    let mut cursor = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    let mut bounds = RECT::default();
    // SAFETY: initialized output buffers, foreground handle used only for queries.
    let (visible, full) = unsafe {
        let visible = GetCursorInfo(&mut cursor).is_ok() && cursor.flags == CURSOR_SHOWING;
        let full = here
            && front != s.h
            && GetWindowRect(front, &mut bounds).is_ok()
            && covers(screen, bounds, IsZoomed(front).as_bool());
        (visible, full)
    };
    let held =
        here && (front == s.h || names.opens(front) || s.turn.shown && (inside(p, bar) || names.is_part(under, s.h)));
    let was = s.turn;
    {
        let mut state = BARS_UP.lock().unwrap_or_else(PoisonError::into_inner);
        let origin = (screen.left, screen.top);
        let index = match state.iter().position(|b| b.origin == origin) {
            Some(i) => i,
            None => {
                let next = state.len();
                state.push(BarState { origin, ..Default::default() });
                next
            }
        };
        let row = &mut state[index];
        s.turn = reveal(was, std::mem::take(&mut row.requested), held, visible);
        row.shown = s.turn.shown;
    }
    if s.turn.shown && (!was.shown || inside(p, bar) && under != s.h && full) {
        // SAFETY: raise Explorer's bar without moving it or taking focus.
        unsafe {
            let _ = SetWindowPos(s.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    if s.turn.shown != was.shown {
        fade(s, still || full || !visible, bar, screen, at);
    // SAFETY: only asks for the style.
    } else if !s.turn.shown && unsafe { GetWindowLongPtrW(s.h, GWL_EXSTYLE) } & CLEAR != CLEAR {
        veil(s.h, 0);
    }
}
fn fade(s: &mut Seen, still: bool, bar: RECT, screen: RECT, at: Side) {
    let show = s.turn.shown;
    let k = places(s.h).map_or(1.0, |(b, _)| f64::from(b.right - b.left) / 48.0);
    let mut to = |seen: u8| {
        veil(s.h, seen);
        publish(screen, visible(screen, bar, at, seen));
        if let Some(c) = s.clock.as_mut().filter(|c| c.ready()) {
            if seen == 0 {
                c.hide()
            } else {
                c.show(seen, k)
            }
        }
    };
    if !still {
        let start = std::time::Instant::now();
        loop {
            let part = start.elapsed().as_secs_f64() / 0.112;
            if part >= 1. {
                break;
            }
            let a = (255. * part * part * (3. - 2. * part)).round() as u8;
            to(if show { a } else { 255 - a });
            std::thread::sleep(Duration::from_millis(6));
        }
    }
    to(if show { 255 } else { 0 });
    crate::attachment::changed();
    s.sought = 0;
}
/// Keeps the clock over that of the taskbar while it can be seen.
fn clock(s: &mut Seen, bar: RECT, k: f64) {
    if !s.turn.shown {
        return;
    }
    if s.clock.is_none() {
        s.clock = Clock::new();
    }
    let Some(c) = s.clock.as_mut() else { return };
    if s.sought.is_multiple_of(SEEK) {
        c.locate(s.h, bar, k);
    }
    s.sought = s.sought.wrapping_add(1);
    // Something that fills the screen is in front of the taskbar.
    // SAFETY: only asks which window is there; ours lets everything through.
    let there = c.middle().is_some_and(|p| unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } == s.h);
    if !there {
        c.hide();
        return;
    }
    // It is translucent, so its colour goes with the window behind it.
    if s.sought % 6 == 1 {
        c.match_colours();
    }
    c.show(255, k);
}

/// Sets the room, and lets the windows that fill it do so again.
fn set_room(old: RECT, new: RECT, tell: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS) {
    let mut to = new;
    // SAFETY: a live record.
    if unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some((&raw mut to).cast()), tell) }.is_err() {
        return;
    }
    let mut both = (old, new);
    // SAFETY: the callback gets the live pair for the duration of this call.
    let _ = unsafe { EnumWindows(Some(widen), LPARAM(&raw mut both as isize)) };
}
unsafe extern "system" fn widen(h: HWND, both: LPARAM) -> BOOL {
    // SAFETY: the pair that `set_room` passes.
    let (old, free) = unsafe { *(both.0 as *const (RECT, RECT)) };
    let mut r = RECT::default();
    // SAFETY: a handle from the system, a live output, and a move that does not wait for the window's program.
    unsafe {
        if IsWindowVisible(h).as_bool() && IsZoomed(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
            if let Some(n) = widened(r, old, free) {
                let how = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(h, None, n.left, n.top, n.right - n.left, n.bottom - n.top, how);
            }
        }
    }
    BOOL(1)
}
/// A maximised window stands over the room by the same frame at all four sides.
fn widened(r: RECT, old: RECT, free: RECT) -> Option<RECT> {
    let frame = old.left - r.left;
    let same = old.top - r.top == frame && r.right - old.right == frame && r.bottom - old.bottom == frame;
    ((0..64).contains(&frame) && same).then_some(RECT {
        left: free.left - frame,
        top: free.top - frame,
        right: free.right + frame,
        bottom: free.bottom + frame,
    })
}

/// The program of a window, asked once for as long as the same window is looked at.
#[derive(Default)]
struct Names {
    front: (isize, bool),
    under: (isize, bool),
}
impl Names {
    /// Start, search, the calendar and the quick settings: programs of their own that belong to the taskbar.
    fn opens(&mut self, h: HWND) -> bool {
        if self.front.0 != h.0 as isize {
            const THEIRS: [&str; 4] =
                ["startmenuexperiencehost.exe", "searchhost.exe", "shellexperiencehost.exe", "shellhost.exe"];
            self.front = (h.0 as isize, program(h).is_some_and(|p| THEIRS.contains(&p.as_str())));
        }
        self.front.1
    }
    /// Previews, menus and the hidden icons, which belong to the same process as the taskbar.
    fn is_part(&mut self, h: HWND, bar: HWND) -> bool {
        if self.under.0 != h.0 as isize {
            const OTHERS: [&str; 4] = ["Progman", "WorkerW", "CabinetWClass", "ExploreWClass"];
            let mut class = [0; 64];
            // SAFETY: a buffer with its own length.
            unsafe { GetClassNameW(h, &mut class) };
            self.under = (h.0 as isize, process(h) == process(bar) && !OTHERS.contains(&wide(&class).as_str()));
        }
        self.under.1
    }
}
fn process(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: a live output; a window that is gone answers with zero.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}
fn program(h: HWND) -> Option<String> {
    let (mut path, mut n) = ([0; 1024], 1024);
    // SAFETY: a handle that may only ask, and a buffer of the size given.
    unsafe {
        let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process(h)).ok()?);
        QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?;
    }
    Some(wide(&path[..n as usize]).rsplit('\\').next()?.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: RECT = RECT { left: 0, top: 0, right: 2880, bottom: 1800 };
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    #[test]
    fn sides_and_room() {
        assert_eq!(side(r(0, 0, 96, 1800), SCREEN), Side::Left);
        assert_eq!(side(r(2784, 0, 2880, 1800), SCREEN), Side::Right);
        assert_eq!(side(r(0, 0, 2880, 96), SCREEN), Side::Top);
        assert_eq!(side(r(0, 1704, 2880, 1800), SCREEN), Side::Bottom);
        assert_eq!(freed(r(96, 0, 2880, 1800), SCREEN, Side::Left), SCREEN);
        // Somebody else's bar above keeps its place.
        assert_eq!(freed(r(96, 40, 2880, 1800), SCREEN, Side::Left), r(0, 40, 2880, 1800));
    }
    #[test]
    fn a_thin_one() {
        assert_eq!((thinned(96, Side::Left), thinned(96, Side::Right)), ((72, -10), (72, 14)));
        assert_eq!(part(r(0, 0, 96, 1800), Side::Left, true), r(0, 0, 72, 1800));
        assert_eq!(part(r(2784, 0, 2880, 1800), Side::Right, true), r(2808, 0, 2880, 1800));
        assert_eq!(part(r(0, 0, 2880, 96), Side::Top, true), r(0, 0, 2880, 96), "only an upright one");
        // Seen all the time, it takes only as much room as it is wide.
        let bar = part(r(0, 0, 96, 1800), Side::Left, true);
        assert_eq!(freed(r(96, 0, 2880, 1800), beside(SCREEN, bar, Side::Left), Side::Left), r(72, 0, 2880, 1800));
    }
    #[test]
    fn four_visible_edges() {
        let s = r(0, 0, 2560, 1080);
        let left = r(0, 0, 60, 1080);
        assert_eq!(visible(s, part(left, Side::Left, true), Side::Left, 255).left, 44);
        assert_eq!(visible(s, left, Side::Left, 0), s);
        assert_eq!(visible(s, part(left, Side::Left, false), Side::Left, 255).left, 60);
        assert_eq!(visible(s, part(r(2500, 0, 2560, 1080), Side::Right, true), Side::Right, 255).right, 2516);
        assert_eq!(visible(s, r(0, 0, 2560, 60), Side::Top, 255).top, 60);
        assert_eq!(visible(s, r(0, 1020, 2560, 1080), Side::Bottom, 255).bottom, 1020);
    }
    #[test]
    fn companions_only_cover_a_movie_when_invited() {
        assert!(companion_visible(false, true, false, false));
        assert!(!companion_visible(true, true, false, false));
        assert!(companion_visible(true, true, false, true));
        assert!(companion_visible(true, true, true, false));
        assert!(!companion_visible(true, false, true, true));
    }
    #[test]
    fn the_edge() {
        assert!(at_edge(POINT { x: 0, y: 900 }, SCREEN, Side::Left));
        assert!(!at_edge(POINT { x: 5, y: 900 }, SCREEN, Side::Left));
        assert!(!at_edge(POINT { x: -1, y: 900 }, SCREEN, Side::Left), "that is the screen beside it");
        assert!(at_edge(POINT { x: 2879, y: 9 }, SCREEN, Side::Right));
    }
    #[test]
    fn fullscreen_waits_only_on_its_own_screen_and_requires_a_pointer() {
        let start = Turn::default();
        assert!(!covers(SCREEN, SCREEN, true));
        assert!(covers(SCREEN, SCREEN, false));
        assert!(!covers(SCREEN, RECT { left: 1, ..SCREEN }, false));
        assert!(!reveal(start, false, false, true).shown);
        let shown = reveal(start, true, false, true);
        assert!(shown.shown);
        assert_eq!(reveal(shown, false, true, true), shown);
        assert!(!reveal(shown, true, true, false).shown);
        assert!(reveal(start, false, true, true).shown);
        let mut turn = shown;
        for n in 1..=AWAY {
            turn = reveal(turn, false, false, true);
            assert_eq!(turn.shown, n < AWAY);
        }
        let screen = crate::displays::rect(SCREEN);
        assert!(zone(screen, Side::Bottom, 1.).is_none());
        assert_eq!(zone(screen, Side::Top, 2.).unwrap().area.h, 1.);
        let left = RECT { left: -1920, right: 0, ..SCREEN };
        let point = POINT { x: -1920, y: 12 };
        assert!(at_edge(point, left, Side::Left));
        assert!(!at_edge(point, SCREEN, Side::Left));
    }
    #[test]
    fn comes_and_goes() {
        let t = Turn::default().next(true, false);
        assert!(!t.shown, "one look is a pointer passing by");
        assert!(!t.next(false, false).next(true, false).shown, "nor are two apart from each other");
        let t = t.next(true, false);
        assert!(t.shown);
        let mut gone = t;
        for i in 1..=AWAY {
            gone = gone.next(false, false);
            assert_eq!(gone.shown, i < AWAY);
        }
        // Coming back in time starts the count again.
        let back = t.next(false, false).next(false, false).next(false, true);
        assert_eq!(back, Turn { shown: true, count: 0 });
        assert!(Turn::default().next(false, true).shown, "Start opened by its key");
    }
    #[test]
    fn only_maximised_windows_follow() {
        let (old, free) = (r(96, 0, 2880, 1800), SCREEN);
        assert_eq!(widened(r(83, -13, 2893, 1813), old, free), Some(r(-13, -13, 2893, 1813)));
        assert_eq!(widened(r(300, 200, 900, 900), old, free), None);
    }
}
