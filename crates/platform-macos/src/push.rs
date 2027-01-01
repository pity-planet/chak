//! The edges of the screen, for the pointer. Touching one shows a small bulge there and nothing else; what waits behind
//! it comes when the pointer is pushed against the edge once more. Whoever only throws the pointer into a corner of a
//! window never meets it. The pointer cannot go further than the edge, but the mouse still tells how far it is moved.
//!
//! Only movement is watched, never a click or a key, and only as long as some edge has something to offer.

use crate::blob::{follow, Arm, Body, Side, Stage, CALM, LIVELY};
use crate::displays::from_appkit;
use crate::light::Hue;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSEventMask, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Side(Edge),
    Top,
    Bottom,
    /// The upper corner at this side, below the menu bar.
    Corner(Edge),
}
impl Place {
    /// How much of a movement goes into the edge. Down and right count up.
    fn into(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Side(Edge::Left) => -x,
            Self::Side(Edge::Right) => x,
            Self::Top => -y,
            Self::Bottom => y,
            Self::Corner(Edge::Left) => -x - y,
            Self::Corner(Edge::Right) => x - y,
        }
    }
}

/// A stretch of an edge that has something to offer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub screen: Rect,
    pub area: Rect,
    pub place: Place,
    /// It takes a second push. In the full screen of another app it always does.
    pub second: bool,
    /// Whether it is there in full screen at all.
    pub in_full: bool,
}

/// Which function an edge belongs to; each sets its own and leaves the others alone.
#[derive(Debug, Clone, Copy)]
pub enum Owner {
    Sides,
    Top,
    Corner,
    Dock,
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// The movement that brought the pointer to the edge is over after this long without a word.
const PAUSE: Duration = ms(110);
static EFFORT: AtomicU8 = AtomicU8::new(3);
pub fn set_effort(level: u8) {
    EFFORT.store(level.clamp(1, 5), Ordering::Relaxed);
}
fn distance(level: u8) -> f64 {
    [18., 30., 46., 70., 100.][usize::from(level - 1)]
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
        let way = distance(EFFORT.load(Ordering::Relaxed));
        let jerk = way * 24. / 46.;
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

type Call = Rc<dyn Fn(Place)>;
struct Watched {
    zone: Zone,
    call: Call,
    push: RefCell<Push>,
}

/// The bulge under the pointer. There is one at each side and above; below, the Dock itself is the answer.
struct Nub {
    stage: Stage,
    side: Side,
    last: Cell<Instant>,
    out: Cell<bool>,
}
const LONG: f64 = 180.0;
const DEEP: f64 = 44.0;
fn body(p: Option<f64>) -> Body {
    let (half, depth) = p.map_or((20.0, 0.0), |p| (26.0 + 16.0 * p, 7.0 + 15.0 * p));
    let middle = LONG / 2.0;
    Body { from: middle - half, to: middle + half, depth, arm: Arm { at: middle, thick: 10.0, reach: 0.0 } }
}
impl Nub {
    fn new(m: MainThreadMarker, side: Side) -> Rc<Self> {
        let size = if side == Side::Top { (LONG, DEEP) } else { (DEEP, LONG) };
        let stage = Stage::new(m, side, size, body(None), Hue::Sky);
        stage.let_through();
        Rc::new(Self { stage, side, last: Cell::new(Instant::now()), out: Cell::new(false) })
    }
    fn show(self: &Rc<Self>, m: MainThreadMarker, screen: &Rect, along: f64, share: f64, reduce: bool) {
        self.last.set(Instant::now());
        self.stage.set_reduce(crate::panel::reduced(reduce));
        if !self.out.replace(true) {
            let size = if self.side == Side::Top { (LONG, DEEP) } else { (DEEP, LONG) };
            self.stage.arrange(m, screen, along, size);
            self.stage.order(true);
            let me = Rc::downgrade(self);
            follow(move || {
                let Some(n) = me.upgrade() else { return false };
                let quiet = n.last.get().elapsed();
                if n.out.get() && quiet < FORGET {
                    return true;
                }
                if n.out.replace(false) {
                    n.last.set(Instant::now());
                    n.stage.bend(body(None), CALM);
                    n.stage.shine(LONG / 2.0, -10.0, 0.0, (40.0, 40.0));
                    return true;
                }
                if quiet < ms(600) {
                    return true;
                }
                n.stage.order(false);
                false
            });
        }
        let to = body(Some(share));
        self.stage.bend(to, LIVELY);
        self.stage.shine(LONG / 2.0, to.depth * 0.3, 0.34 + 0.5 * share, (54.0, 30.0));
    }
    fn go(&self) {
        // The clock above does the rest.
        if self.out.get() {
            self.last.set(Instant::now().checked_sub(FORGET).unwrap_or_else(Instant::now));
        }
    }
}

thread_local! {
    static ZONES: RefCell<[Vec<Rc<Watched>>; 4]> = const { RefCell::new([Vec::new(), Vec::new(), Vec::new(), Vec::new()]) };
    static MOUSE: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
    static NUBS: RefCell<[Option<Rc<Nub>>; 3]> = const { RefCell::new([None, None, None]) };
    static BEGAN: Instant = Instant::now();
    static REDUCE: Cell<bool> = const { Cell::new(false) };
}

fn nub(m: MainThreadMarker, place: Place) -> Option<Rc<Nub>> {
    let side = match place {
        Place::Side(Edge::Left) | Place::Corner(Edge::Left) => Side::Left,
        Place::Side(Edge::Right) | Place::Corner(Edge::Right) => Side::Right,
        Place::Top => Side::Top,
        Place::Bottom => return None,
    };
    Some(NUBS.with_borrow_mut(|n| n[side as usize].get_or_insert_with(|| Nub::new(m, side)).clone()))
}

fn moved(m: MainThreadMarker, e: &NSEvent) {
    let p = from_appkit(NSRect::new(NSEvent::mouseLocation(), NSSize::ZERO), m);
    let at = BEGAN.with(Instant::elapsed);
    let (dx, dy) = (e.deltaX(), e.deltaY());
    crate::control::push::moved(p.x, p.y, dx, dy, at);
    let all: Vec<_> = ZONES.with_borrow(|z| z.iter().flatten().cloned().collect());
    for w in all {
        let z = &w.zone;
        let near = away(&z.area, p.x, p.y);
        let mut push = w.push.borrow_mut();
        if near > 0.0 && !push.inside {
            push.feed(at, near, 0.0, true);
            continue;
        }
        // Asked only at the edge, where it matters.
        let full = !push.inside && crate::spaces::is_full();
        if full && !z.in_full {
            continue;
        }
        let told = push.feed(at, near, z.place.into(dx, dy), z.second || full);
        drop(push);
        match told {
            Told::Nothing => {}
            Told::Near(share) => {
                let along = if z.place == Place::Top { p.x } else { p.y };
                let room = |v: f64, from: f64, long: f64| v.clamp(from + 60.0, from + long - 60.0);
                let s = &z.screen;
                let along = if z.place == Place::Top { room(along, s.x, s.w) } else { room(along, s.y, s.h) };
                if let Some(n) = nub(m, z.place) {
                    n.show(m, s, along, share, REDUCE.with(Cell::get));
                }
            }
            Told::Open => {
                if let Some(n) = nub(m, z.place) {
                    n.go();
                }
                if z.second || full {
                    crate::actions::knock(true);
                }
                (w.call)(z.place);
            }
            Told::Gone => {
                if let Some(n) = nub(m, z.place) {
                    n.go();
                }
            }
        }
    }
}

/// Replaces what an owner offers. An empty list ends it, and with the last one nothing is watched any more.
pub fn set(m: MainThreadMarker, owner: Owner, zones: &[Zone], call: Call) {
    let new = zones.iter().map(|z| Rc::new(Watched { zone: *z, call: call.clone(), push: RefCell::default() }));
    ZONES.with_borrow_mut(|z| z[owner as usize] = new.collect());
    monitor(m);
}
pub(crate) fn monitor(m: MainThreadMarker) {
    let any = crate::control::push::enabled() || ZONES.with_borrow(|z| z.iter().any(|z| !z.is_empty()));
    MOUSE.with_borrow_mut(|all| {
        if !any {
            for monitor in all.drain(..) {
                // SAFETY: both tokens came from NSEvent below.
                unsafe { NSEvent::removeMonitor(&monitor) };
            }
            NUBS.with_borrow_mut(|n| {
                n.iter_mut().filter_map(Option::take).for_each(|n| n.stage.order(false));
            });
        } else if all.is_empty() {
            let mask = NSEventMask::MouseMoved;
            // SAFETY: AppKit hands over live events for the length of the call.
            let global = RcBlock::new(move |e: NonNull<NSEvent>| moved(m, unsafe { e.as_ref() }));
            let local = RcBlock::new(move |e: NonNull<NSEvent>| {
                // SAFETY: as above.
                moved(m, unsafe { e.as_ref() });
                e.as_ptr()
            });
            all.extend(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global));
            // SAFETY: the event is returned unchanged.
            all.extend(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) });
        }
    });
}
pub fn set_reduce(_: MainThreadMarker, on: bool) {
    REDUCE.with(|r| r.set(on));
}

/// The screen the Dock is on, and the stretch of the edge it sits at. Thinner than a point of text, so nothing beside
/// it is hard to reach.
pub(crate) fn dock(m: MainThreadMarker, side: Option<crate::dock::Side>, in_full: bool, call: impl Fn() + 'static) {
    use crate::dock::Side;
    let screen = NSScreen::screens(m).firstObject().map(|s| s.frame().size);
    let zone = side.zip(screen).map(|(side, s)| {
        let (area, place) = match side {
            Side::Left => (Rect::new(0.0, 60.0, 2.0, s.height - 120.0), Place::Side(Edge::Left)),
            Side::Right => (Rect::new(s.width - 2.0, 60.0, 2.0, s.height - 120.0), Place::Side(Edge::Right)),
            Side::Bottom => (Rect::new(60.0, s.height - 2.0, s.width - 120.0, 2.0), Place::Bottom),
        };
        // Like the Dock of the system: at once, and in full screen only when it is pushed for.
        Zone { screen: Rect::new(0.0, 0.0, s.width, s.height), area, place, second: false, in_full }
    });
    set(m, Owner::Dock, zone.as_slice(), Rc::new(move |_| call()));
}

/// The place a pushed zone lies at, for the tests that play the pointer.
#[cfg(feature = "probe")]
pub fn pretend(_: MainThreadMarker, place: Place) {
    let w = ZONES.with_borrow(|z| z.iter().flatten().find(|w| w.zone.place == place).cloned());
    if let Some(w) = w {
        (w.call)(place);
    }
}
#[cfg(feature = "probe")]
pub fn bulge(m: MainThreadMarker, place: Place, screen: Rect, along: f64, share: f64) -> Option<isize> {
    let n = nub(m, place)?;
    n.show(m, &screen, along, share, false);
    Some(n.stage.number())
}

/// A point of AppKit as everything here counts, from the upper left of the first screen.
pub fn point(m: MainThreadMarker, p: NSPoint) -> (f64, f64) {
    let r = from_appkit(NSRect::new(p, NSSize::ZERO), m);
    (r.x, r.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Movements of 8 ms each: the distance from the edge, and what goes into it.
    fn play(p: &mut Push, from: u64, steps: &[(f64, f64)], second: bool) -> Vec<Told> {
        steps.iter().enumerate().map(|(i, (a, d))| p.feed(ms(from + 8 * i as u64), *a, *d, second)).collect()
    }
    fn opened(t: &[Told]) -> usize {
        t.iter().filter(|t| **t == Told::Open).count()
    }

    #[test]
    fn default_effort_preserves_the_original_distance() {
        assert_eq!((1..=5).map(distance).collect::<Vec<_>>(), [18., 30., 46., 70., 100.]);
    }
    #[test]
    fn throwing_the_pointer_at_the_edge_opens_nothing() {
        let mut p = Push::default();
        // 60 reports of a long hard movement that goes on against the edge.
        let mut all = vec![(200.0, 30.0), (90.0, 40.0)];
        all.extend([(0.0, 22.0); 60]);
        let told = play(&mut p, 1000, &all, true);
        assert_eq!(told[2], Told::Near(0.0));
        assert_eq!(opened(&told), 0);
    }
    #[test]
    fn a_second_push_opens_once() {
        let mut p = Push::default();
        play(&mut p, 1000, &[(50.0, 9.0), (0.0, 20.0), (0.0, 12.0)], true);
        let told = play(&mut p, 1300, &[(0.0, 14.0); 30], true);
        assert_eq!(opened(&told), 1);
        assert!(matches!(told[1], Told::Near(s) if s > 0.5 && s < 0.7), "{:?}", told[1]);
        // Not again before the pointer has left; then from the beginning.
        assert_eq!(opened(&play(&mut p, 2000, &[(0.0, 20.0); 20], true)), 0);
        assert_eq!(play(&mut p, 2300, &[(4.0, -4.0)], true), [Told::Gone]);
        assert_eq!(play(&mut p, 2320, &[(0.0, 4.0)], true), [Told::Near(0.0)]);
    }
    #[test]
    fn going_back_a_little_and_hitting_it_again_is_a_second_push_too() {
        let hit = |far: f64, late: u64| {
            let mut p = Push::default();
            play(&mut p, 1000, &[(50.0, 9.0), (0.0, 20.0), (far, -far)], true);
            opened(&play(&mut p, 1016 + late, &[(0.0, 20.0)], true))
        };
        assert_eq!([hit(12.0, 300), hit(4.0, 300), hit(12.0, 1200)], [1, 0, 0]);
    }
    #[test]
    fn along_the_edge_and_away_from_it_does_not_count() {
        let mut p = Push::default();
        play(&mut p, 1000, &[(50.0, 9.0), (0.0, 20.0)], true);
        assert_eq!(opened(&play(&mut p, 1300, &[(0.0, 0.0); 200], true)), 0);
        // One jerk is not a push, and a push that was given up is forgotten.
        assert_eq!(opened(&play(&mut p, 4000, &[(0.0, 300.0)], true)), 0);
        assert_eq!(opened(&play(&mut p, 6000, &[(0.0, 24.0)], true)), 0);
    }
    #[test]
    fn without_the_second_push_touching_is_enough() {
        let mut p = Push::default();
        assert_eq!(opened(&play(&mut p, 1000, &[(50.0, 9.0), (0.0, 20.0), (0.0, 20.0)], false)), 1);
    }
    #[test]
    fn every_edge_knows_its_way_in() {
        for (place, x, y) in [
            (Place::Side(Edge::Left), -5.0, 0.0),
            (Place::Side(Edge::Right), 5.0, 0.0),
            (Place::Top, 0.0, -5.0),
            (Place::Bottom, 0.0, 5.0),
            (Place::Corner(Edge::Right), 2.5, -2.5),
        ] {
            assert_eq!((place.into(x, y), place.into(-x, -y)), (5.0, -5.0));
        }
        assert_eq!(away(&Rect::new(10.0, 0.0, 5.0, 100.0), 7.0, 104.0), 5.0);
    }
}
