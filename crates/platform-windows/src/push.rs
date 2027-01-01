//! The edges of the screens, for the pointer. Touching one shows a small bulge there and nothing else; what waits behind
//! it comes when the pointer is pushed against the edge once more. Whoever only throws the pointer into a corner of a
//! window never meets it. The rules are those of `push.rs` on the Mac.
//!
//! Only where the pointer is gets looked at, a few times a second. How far the mouse is moved into an edge the system
//! tells no one who only asks for the place, so its movements are listened to, but just while the pointer is at an edge.

use ol_core::window::{Edge, Rect};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Side(Edge),
    Top,
    /// The upper corner at this side.
    Corner(Edge),
}
impl Place {
    /// How much of a movement goes into the edge. Down and right count up.
    fn into(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Side(Edge::Left) => -x,
            Self::Side(Edge::Right) => x,
            Self::Top => -y,
            Self::Corner(Edge::Left) => -x - y,
            Self::Corner(Edge::Right) => x - y,
        }
    }
}
/// A stretch of an edge that has something to offer, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub screen: Rect,
    pub area: Rect,
    pub place: Place,
    pub scale: f64,
    /// It takes a second push. In the full screen of another app it always does.
    pub second: bool,
    /// It takes a click instead.
    pub click: bool,
    /// Whether it is there in full screen at all.
    pub in_full: bool,
}
/// Which function an edge belongs to; each sets its own and leaves the others alone.
#[derive(Debug, Clone, Copy)]
pub enum Owner {
    Sides,
    Top,
    Corner,
    Computer,
    Taskbar,
}
/// What is to be done, and what the bulge shows: where along the edge, and how much of the push is done.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Said {
    Near { along: f64, share: f64 },
    Open,
    Gone,
}
pub type Listener = Arc<dyn Fn(Zone, Said) + Send + Sync>;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// The movement that brought the pointer to the edge is over after this long without a word.
const PAUSE: Duration = ms(110);
/// So far it has to be pushed, in points of the pointer. One jerk alone counts for no more than `JERK`.
const WAY: f64 = 46.0;
const JERK: f64 = 24.0;
static EFFORT: AtomicU64 = AtomicU64::new(3);

pub fn set_effort(level: u8) {
    EFFORT.store(u64::from(level.clamp(1, 5)), Ordering::Relaxed);
}

fn limits(level: u64) -> (f64, f64) {
    let way = [18., 30., WAY, 70., 100.][level.clamp(1, 5) as usize - 1];
    (way, way * JERK / WAY)
}

fn crossing_force(force: f64, way: f64) -> f64 {
    force.clamp(way + 12., 240.)
}

#[test]
fn five_efforts_and_a_stronger_crossing() {
    for (i, w) in [18., 30., 46., 70., 100.].into_iter().enumerate() {
        let (way, jerk) = limits(i as u64 + 1);
        assert_eq!(w, way);
        assert!(jerk < way && 2. * jerk >= way);
        assert!(crossing_force(18., way) > way);
        assert_eq!(crossing_force(180., way), 180.);
    }
    assert_eq!(limits(3), (WAY, JERK));
    assert_eq!(limits(0), limits(1));
    assert_eq!(limits(9), limits(5));
}
/// A push that was given up counts for nothing after this.
const FORGET: Duration = ms(1500);
/// Away from the edge by this much and back in time is a second push, too.
const OFF: f64 = 10.0;
const BACK: Duration = ms(900);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Told {
    Nothing,
    /// The pointer is there, and so much of the push is done.
    Near(f64),
    Open,
    Gone,
}
/// What the pointer does at one edge.
#[derive(Debug, Default)]
struct Push {
    inside: bool,
    /// It has opened and does nothing more until the pointer leaves.
    open: bool,
    /// The movement that brought it here is over.
    calm: bool,
    way: f64,
    last: Duration,
    /// When it left the edge, and how far it has got since.
    left: Option<Duration>,
    far: f64,
}
impl Push {
    /// `away` is the distance from the place, nothing when the pointer is there; `into` what was moved into the edge.
    fn feed(&mut self, at: Duration, away: f64, into: f64, second: bool) -> Told {
        if away > 0.0 {
            self.far = self.far.max(away);
            if !std::mem::take(&mut self.inside) {
                return Told::Nothing;
            }
            self.left = (!self.open).then_some(at);
            self.far = away;
            self.open = false;
            return Told::Gone;
        }
        if !std::mem::replace(&mut self.inside, true) {
            let again = self.left.take().is_some_and(|l| at.saturating_sub(l) <= BACK) && self.far >= OFF;
            (self.calm, self.way, self.last) = (false, 0.0, at);
            self.open = again || !second;
            return if self.open { Told::Open } else { Told::Near(0.0) };
        }
        if self.open {
            return Told::Nothing;
        }
        let quiet = at.saturating_sub(self.last);
        self.last = at;
        if quiet > FORGET {
            self.way = 0.0;
        }
        if quiet > PAUSE || into < -0.5 {
            self.calm = true;
        }
        let (way, jerk) = limits(EFFORT.load(Ordering::Relaxed));
        if self.calm {
            self.way = (self.way + into.clamp(-jerk, jerk)).max(0.0);
        }
        if self.way >= way {
            self.open = true;
            return Told::Open;
        }
        Told::Near(self.way / way)
    }
}
fn away(area: &Rect, x: f64, y: f64) -> f64 {
    let past = |v: f64, from: f64, long: f64| (from - v).max(v - from - long).max(0.0);
    past(x, area.x, area.w).hypot(past(y, area.y, area.h))
}

type Set = (Vec<Zone>, Option<Listener>);
static ZONES: Mutex<[Set; 5]> = Mutex::new([const { (Vec::new(), None) }; 5]);
static TURN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// What the mouse was moved since it was last asked for.
    static MOVED: Cell<(f64, f64, bool)> = const { Cell::new((0.0, 0.0, false)) };
}
fn pointer() -> Option<POINT> {
    let mut p = POINT::default();
    // SAFETY: a live output.
    unsafe { GetCursorPos(&mut p) }.ok().map(|()| p)
}
/// Before the pointer is stopped by the edge this still knows where the mouse wanted to have it.
extern "system" fn on_move(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && w.0 as u32 == WM_MOUSEMOVE {
        // SAFETY: valid for the length of the call, as the system promises for this hook.
        let to = unsafe { (*(l.0 as *const MSLLHOOKSTRUCT)).pt };
        if let Some(from) = pointer() {
            MOVED.set({
                let (x, y, _) = MOVED.get();
                (x + f64::from(to.x - from.x), y + f64::from(to.y - from.y), true)
            });
        }
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Replaces what an owner offers. An empty list ends it, and with the last one nothing is watched any more.
pub fn set(owner: Owner, zones: Vec<Zone>, tell: Listener) {
    let (any, turn) = {
        let mut all = ZONES.lock().unwrap_or_else(PoisonError::into_inner);
        all[owner as usize] = (zones, Some(tell));
        (all.iter().any(|z| !z.0.is_empty()), TURN.fetch_add(1, Ordering::SeqCst) + 1)
    };
    if any {
        let _ = std::thread::Builder::new().name("push".into()).spawn(move || watch(turn));
    }
}
/// A visible control takes its own stretch. Further motion starts a fresh push
/// for the panel or a fresh pressure measurement for another computer.
#[derive(Debug, PartialEq, Eq)]
enum First {
    Control,
    Taskbar,
    Further,
    Other,
}
fn first(control: bool, hidden_bar: bool) -> First {
    if control {
        First::Control
    } else if hidden_bar {
        First::Taskbar
    } else {
        First::Further
    }
}

fn cursor_visible() -> bool {
    let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: initialized output with its size.
    unsafe { GetCursorInfo(&mut info).is_ok() && info.flags == CURSOR_SHOWING }
}

fn control_at(p: POINT) -> bool {
    // Rim, Meter and attached tiles have their own hit regions. The Nub passes clicks through.
    // SAFETY: query only the window hit by this point.
    unsafe {
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == std::process::id() && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize == 0
    }
}

fn watch(turn: u64) {
    // Wait for the previous owner to remove its hook before installing another.
    static PUMP: Mutex<()> = Mutex::new(());
    let _pump = PUMP.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all: Vec<(Zone, Listener, Push, bool)> = {
        let zones = ZONES.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entries = Vec::new();
        for (i, (zones, listener)) in zones.iter().enumerate() {
            let Some(listener) = listener else { continue };
            for zone in zones {
                entries.push((*zone, listener.clone(), Push::default(), i == Owner::Taskbar as usize));
            }
        }
        entries
    };
    let mut pressure = Pressure::default();
    let mut edge = None;
    let began = Instant::now();
    let mut hook: Option<HHOOK> = None;
    while TURN.load(Ordering::SeqCst) == turn {
        std::thread::sleep(if hook.is_some() { ms(3) } else { ms(40) });
        if TURN.load(Ordering::SeqCst) != turn {
            break;
        }
        // The movements arrive while this thread takes its messages.
        crate::overlay::drain();
        let Some(p) = pointer().filter(|_| !crate::shot::busy()) else { continue };
        if TURN.load(Ordering::SeqCst) != turn {
            break;
        }
        let pressed = crate::overlay::pressed();
        let (dx, dy, moved) = MOVED.replace((0.0, 0.0, false));
        let (x, y, at) = (f64::from(p.x), f64::from(p.y), began.elapsed());
        let mut inside = false;
        let bar = all.iter().find(|(z, _, _, bar)| *bar && away(&z.area, x, y) == 0.);
        let route = if let Some((z, _, _, _)) = bar {
            first(!cursor_visible() || control_at(p), !crate::veil::shown(z.screen))
        } else {
            First::Other
        };
        if pressed || crate::drive::is_on() || matches!(route, First::Control | First::Taskbar) {
            edge = None;
        } else {
            if let Some((seam, at_edge, scale, force, callback)) = crossing(p, dx, dy) {
                inside = true;
                if edge != Some(seam) {
                    pressure = Pressure::default();
                    edge = Some(seam);
                }
                if moved && pressure.cross(at, at_edge / scale, force) {
                    pressure = Pressure::default();
                    callback(seam.side, fraction(p, seam.side));
                }
            } else {
                edge = None;
            }
        }
        for (z, tell, push, taskbar) in &mut all {
            let near = away(&z.area, x, y) / z.scale;
            if near == 0. && (route == First::Control || *taskbar != (route == First::Taskbar)) {
                if push.inside && !push.open {
                    tell(*z, Said::Gone);
                }
                *push = Push::default();
                continue;
            }
            if near > 0.0 && !push.inside {
                push.feed(at, near, 0.0, true);
                continue;
            }
            if z.click && route != First::Further && push.inside && near == 0.0 {
                inside = true;
                if pressed && !std::mem::replace(&mut push.open, true) {
                    tell(*z, Said::Open);
                }
                continue;
            }
            // Nothing new to be told.
            if near == 0.0 && push.inside && !moved {
                inside = true;
                continue;
            }
            // Asked only at the edge, where it matters. Something that is dragged or drawn there is not a push.
            if !push.inside && pressed {
                continue;
            }
            let full = !*taskbar && !push.inside && crate::dock::full();
            if full && !z.in_full {
                continue;
            }
            let told = push.feed(
                at,
                near,
                z.place.into(dx, dy) / z.scale,
                z.second || z.click || full || route == First::Further,
            );
            inside |= push.inside;
            match told {
                Told::Nothing => {}
                Told::Near(share) => {
                    let (v, from, long) = match z.place {
                        Place::Top => (x, z.screen.x, z.screen.w),
                        _ => (y, z.screen.y, z.screen.h),
                    };
                    let room = 60.0 * z.scale;
                    tell(*z, Said::Near { along: v.clamp(from + room, (from + long - room).max(from + room)), share });
                }
                Told::Open => tell(*z, Said::Open),
                Told::Gone => tell(*z, Said::Gone),
            }
        }
        if inside != hook.is_some() {
            // SAFETY: a static function on the queue of this thread, which takes it away again.
            unsafe {
                if let Some(h) = hook.take() {
                    let _ = UnhookWindowsHookEx(h);
                } else {
                    let module = GetModuleHandleW(None).unwrap_or_default();
                    hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_move), Some(module.into()), 0).ok();
                }
            }
        }
    }
    if let Some(h) = hook {
        // SAFETY: set by this thread.
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seam {
    pub side: u8,
    pub origin: (i32, i32),
    pub start: u16,
    pub end: u16,
}
impl Seam {
    pub(crate) fn drop_here(self, p: POINT) -> bool {
        self.contains(p) && edge_of(p, self.side).is_some()
    }
    fn contains(self, p: POINT) -> bool {
        let Some((r, _)) = monitor(p) else { return false };
        (r.x as i32, r.y as i32) == self.origin && (self.start..=self.end).contains(&fraction(p, self.side))
    }
}
pub type Cross = Arc<dyn Fn(u8, u16) + Send + Sync>;
type Neighbour = (Seam, f64, Cross);
static OTHER: Mutex<Vec<Neighbour>> = Mutex::new(Vec::new());

/// Reuse the existing hook and message pump, including when ordinary edges are off.
pub fn neighbours(peers: Vec<(Seam, u8, Cross)>) {
    let mut other = OTHER.lock().unwrap_or_else(PoisonError::into_inner);
    let same = peers.len() == other.len() && peers.iter().zip(other.iter()).all(|(a, b)| a.0 == b.0);
    *other = peers.into_iter().map(|(side, force, f)| (side, f64::from(force), f)).collect();
    if same {
        return;
    }
    let active = !other.is_empty();
    drop(other);
    let zones = if active {
        crate::displays::list()
            .unwrap_or_default()
            .into_iter()
            .map(|d| Zone {
                screen: d.frame,
                area: Rect { w: 0., h: 0., ..d.frame },
                place: Place::Top,
                scale: d.scale,
                second: true,
                click: false,
                in_full: true,
            })
            .collect()
    } else {
        Vec::new()
    };
    set(Owner::Computer, zones, Arc::new(|_, _| {}));
}

// Directions run clockwise from the left. Use physical monitor bounds, excluding
// internal seams, and report the fraction independently of the other computer's DPI.
fn monitor(p: POINT) -> Option<(ol_core::window::Rect, f64)> {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    // SAFETY: a copied screen point.
    let h = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) };
    if h.is_invalid() {
        return None;
    }
    crate::displays::info(h).map(|d| (d.frame, d.scale.max(1.)))
}
fn edge_of(p: POINT, side: u8) -> Option<f64> {
    let (r, scale) = monitor(p)?;
    let (x, y) = (f64::from(p.x), f64::from(p.y));
    let outside = match side {
        1 if x <= r.x => POINT { x: p.x - 1, ..p },
        2 if y <= r.y => POINT { y: p.y - 1, ..p },
        3 if x >= r.x + r.w - 1. => POINT { x: p.x + 1, ..p },
        4 if y >= r.y + r.h - 1. => POINT { y: p.y + 1, ..p },
        _ => return None,
    };
    monitor(outside).is_none().then_some(scale)
}
fn fraction(p: POINT, side: u8) -> u16 {
    let Some((r, _)) = monitor(p) else { return 32768 };
    let (v, start, len) = if side % 2 == 1 { (p.y, r.y, r.h) } else { (p.x, r.x, r.w) };
    opposite(f64::from(v), start, len, 0., 65536.) as u16
}
fn signed(side: u8, dx: f64, dy: f64) -> f64 {
    match side {
        1 => -dx,
        2 => -dy,
        3 => dx,
        4 => dy,
        _ => 0.,
    }
}
fn crossing(p: POINT, dx: f64, dy: f64) -> Option<(Seam, f64, f64, f64, Cross)> {
    let other = OTHER.lock().unwrap_or_else(PoisonError::into_inner);
    if other.is_empty() || crate::adapter::locked() {
        return None;
    }
    let (side, strength, cb) = other
        .iter()
        .filter(|(s, ..)| edge_of(p, s.side).is_some() && s.contains(p))
        .max_by(|a, b| signed(a.0.side, dx, dy).total_cmp(&signed(b.0.side, dx, dy)))?;
    Some((*side, signed(side.side, dx, dy), edge_of(p, side.side)?, *strength, cb.clone()))
}

#[derive(Default)]
pub struct ReturnEdge {
    side: u8,
    pressure: Pressure,
    began: Option<Instant>,
}
impl ReturnEdge {
    pub fn arrive(&mut self, side: u8, along: u16) -> bool {
        let Some(p) = pointer() else { return false };
        let Some((r, _)) = monitor(p) else { return false };
        self.arrive_on(r, side, along)
    }
    pub fn arrive_on(&mut self, r: Rect, side: u8, along: u16) -> bool {
        let x = opposite(f64::from(along), 0., 65536., r.x, r.w) as i32;
        let y = opposite(f64::from(along), 0., 65536., r.y, r.h) as i32;
        let at = match side {
            1 => ((r.x + r.w) as i32 - 1, y),
            2 => (x, (r.y + r.h) as i32 - 1),
            3 => (r.x as i32, y),
            4 => (x, r.y as i32),
            _ => return false,
        };
        self.side = (side + 1) % 4 + 1;
        self.began = Some(Instant::now());
        // SAFETY: a point on this display.
        unsafe { SetCursorPos(at.0, at.1).is_ok() }
    }
    pub fn leaving(&mut self, x: i32, y: i32) -> Option<((i32, i32), u8, u16)> {
        let p = pointer()?;
        let (r, _) = monitor(p)?;
        let side = (1..=4)
            .filter(|&side| edge_of(p, side).is_some())
            .max_by(|&a, &b| signed(a, x.into(), y.into()).total_cmp(&signed(b, x.into(), y.into())));
        let Some(side) = side else {
            self.pressure = Pressure::default();
            return None;
        };
        if side != self.side {
            self.side = side;
            self.pressure = Pressure::default();
        }
        self.back(x, y).then(|| ((r.x as i32, r.y as i32), side, fraction(p, side)))
    }
    pub fn back(&mut self, x: i32, y: i32) -> bool {
        let Some(begin) = self.began else { return false };
        let into = signed(self.side, f64::from(x), f64::from(y));
        if pointer().and_then(|p| edge_of(p, self.side)).is_none() {
            self.pressure = Pressure::default();
            return false;
        }
        self.pressure.cross(begin.elapsed(), into, WAY)
    }
}

#[derive(Default)]
struct Pressure {
    last: Option<Duration>,
    distance: f64,
}
impl Pressure {
    fn cross(&mut self, now: Duration, into: f64, force: f64) -> bool {
        if self.last.replace(now).is_none_or(|t| now.saturating_sub(t) > PAUSE) || into < 0. {
            self.distance = 0.;
        }
        let (way, jerk) = limits(EFFORT.load(Ordering::Relaxed));
        let required = crossing_force(force, way);
        self.distance += into.clamp(0., jerk.min(required * JERK / WAY));
        into > 0. && self.distance >= required
    }
}
fn opposite(point: f64, start: f64, length: f64, remote: f64, pixels: f64) -> f64 {
    let ratio = ((point - start) / (length - 1.).max(1.)).clamp(0., 1.);
    remote + (ratio * (pixels - 1.).max(0.)).round()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taskbar_priority() {
        assert_eq!(first(true, true), First::Control);
        assert_eq!(first(true, false), First::Control);
        assert_eq!(first(false, true), First::Taskbar);
        assert_eq!(first(false, false), First::Further);
    }
    #[test]
    fn a_panel_needs_fresh_motion_after_the_bar_opens() {
        let mut bar = Push::default();
        let mut panel = Push::default();
        assert_eq!(bar.feed(at(0), 0., 0., true), Told::Near(0.));
        assert_eq!(bar.feed(at(200), 0., 23., true), Told::Near(0.5));
        assert_eq!(bar.feed(at(220), 0., 23., true), Told::Open);
        assert_eq!(panel.feed(at(300), 0., 50., true), Told::Near(0.));
        assert_eq!(panel.feed(at(500), 0., 23., true), Told::Near(0.5));
        assert_eq!(panel.feed(at(520), 0., 23., true), Told::Open);
    }
    fn at(n: u64) -> Duration {
        ms(n)
    }
    #[test]
    fn crossing_needs_continuous_motion() {
        let mut pressure = Pressure::default();
        for t in [0, 20, 40] {
            assert!(!pressure.cross(at(t), 100., 80.));
        }
        assert!(!pressure.cross(at(200), 20., 80.));
        assert!(!pressure.cross(at(210), 1., 80.));
        assert!(!pressure.cross(at(220), -1., 80.));
        assert!(!pressure.cross(at(230), 100., 80.));
        assert!((1..=40).any(|i| pressure.cross(at(230 + i), 10., 80.)));
        assert_eq!(opposite(150., 100., 101., -200., 401.), 0.);
        assert_eq!(opposite(-1., 0., 1., 300., 20.), 300.);
    }
    #[test]
    fn touching_shows_and_only_a_second_push_opens() {
        let mut p = Push::default();
        assert_eq!(p.feed(at(0), 0.0, 30.0, true), Told::Near(0.0));
        // Still the movement that brought it here.
        assert_eq!(p.feed(at(20), 0.0, 40.0, true), Told::Near(0.0));
        // After a rest it is pushed once more.
        assert_eq!(p.feed(at(200), 0.0, 23.0, true), Told::Near(0.5));
        assert_eq!(p.feed(at(220), 0.0, 23.0, true), Told::Open);
        assert_eq!(p.feed(at(240), 0.0, 23.0, true), Told::Nothing);
        assert_eq!(p.feed(at(260), 5.0, 0.0, true), Told::Gone);
    }
    #[test]
    fn away_and_back_is_a_second_push() {
        let mut p = Push::default();
        p.feed(at(0), 0.0, 0.0, true);
        assert_eq!(p.feed(at(100), 4.0, 0.0, true), Told::Gone);
        p.feed(at(150), 30.0, 0.0, true);
        assert_eq!(p.feed(at(400), 0.0, 9.0, true), Told::Open);
    }
    #[test]
    fn without_a_second_push_it_opens_at_once() {
        assert_eq!(Push::default().feed(at(0), 0.0, 0.0, false), Told::Open);
        assert_eq!(Place::Corner(Edge::Right).into(3.0, -4.0), 7.0);
    }
}
