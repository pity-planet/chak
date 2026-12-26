//! A drop that gathers at the frame of the screen, falls off it and becomes a window, and the way back. For windows that
//! stand free: the settings, the card that stays on top, the ring of tools. While it is on its way the drop hangs on a
//! neck that gets thinner until it breaks. What a window of ours shows can be seen in the drop from early on; another
//! window takes the place of the drop when it has arrived. A change of mind on the way turns the same drop around.

use crate::blob::{self, follow, pace, quietly, Form, Outline};
use crate::light::{Hue, Lamp, Root, Spec};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPanel, NSResponder, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_core_graphics::{CGColor, CGMutablePath};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CACurrentMediaTime, CALayer, CAShapeLayer};
use ol_core::window::Rect;
use std::cell::{Cell, RefCell};
use std::f64::consts::FRAC_PI_2;
use std::ffi::c_void;
use std::rc::Rc;

/// The side of the screen a drop falls from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The drop: from and to along the side, its near and its far end away from it, and how round it is, from 0, as round
/// as the window, to 1, as round as it can be.
pub(crate) type Drop = [f64; 5];
type Springs = [(f64, f64); 5];

/// First it gathers, then it goes: the end in front ahead, the rest behind, and it stays round until it is nearly there.
const GATHER: Springs = [(260.0, 27.0), (260.0, 27.0), (190.0, 24.0), (260.0, 25.0), (260.0, 27.0)];
const GO: Springs = [(185.0, 26.0), (185.0, 26.0), (142.0, 22.4), (230.0, 28.5), (128.0, 21.8)];
const BACK: Springs = [(330.0, 35.0), (330.0, 35.0), (400.0, 38.0), (300.0, 34.0), (420.0, 40.0)];
const HOME: Springs = [(420.0, 40.0); 5];
/// Seconds until the gathered drop goes, until it covers a window that cannot be cut, and until one that comes back is
/// taken in.
const TURN: f64 = 0.13;
const COVER: f64 = 0.07;
const TAKEN: f64 = 0.21;

fn seed(at: f64) -> Drop {
    [at - 24.0, at + 24.0, -20.0, 1.0, 1.0]
}
fn gathered(at: f64, gap: f64) -> Drop {
    // One that stays on the edge does not let go of it first.
    [at - 27.0, at + 27.0, 4.0_f64.min(gap - 2.0), 54.0_f64.min(34.0 + gap * 0.5), 1.0]
}
/// The corner of a drop in points.
pub(crate) fn corner(d: &Drop, radius: f64) -> f64 {
    let most = ((d[1] - d[0]).min(d[3] - d[2]) / 2.0).max(0.0);
    let least = radius.min(most);
    least + (most - least) * d[4].clamp(0.0, 1.0)
}
fn smooth(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

pub(crate) type P = (f64, f64);
/// Where a piece of the outline begins, and curves of two handles and an end each.
pub(crate) type Piece = (P, Vec<[P; 3]>);

/// What joins the drop to the side, as (along, away): two hollows while it hangs there, a neck that gets thinner as it
/// leaves. It runs into the drop and into the side without a bend. At `snap` it breaks, and both ends are drawn back.
/// `root` is where it stands on the side.
pub(crate) fn neck(d: &Drop, radius: f64, at: f64, snap: f64, root: &Cell<f64>) -> Vec<Piece> {
    let [a0, a1, near, far, _] = *d;
    let (middle, half) = ((a0 + a1) / 2.0, ((a1 - a0) / 2.0).max(0.0));
    if far <= 0.5 || half < 1.0 {
        return Vec::new();
    }
    let r = corner(d, radius).max(0.01);
    let flat = half - r;
    let k = ((near - 2.0) / snap).max(0.0);
    if k >= 1.0 {
        let (over, on) = (k - 1.0, root.get());
        let mut both = Vec::new();
        let mut tip = |x: f64, wide: f64, foot: f64, top: f64| {
            both.push((
                (x - wide, foot),
                vec![
                    [(x - wide * 0.45, foot), (x - wide * 0.42, top), (x, top)],
                    [(x + wide * 0.42, top), (x + wide * 0.45, foot), (x + wide, foot)],
                ],
            ));
        };
        let left = 10.0 * (1.0 - over * 2.2);
        if left > 0.2 {
            tip(on, 21.0, 0.0, left);
        }
        // The drop has one as well, on its own round side.
        let left = 9.0 * (1.0 - over * 2.6);
        if left > 0.2 {
            let wide = 15.0_f64.min(half * 0.7);
            let sag = (wide - flat).max(0.0).min(r);
            tip(middle, wide, near + r - (r * r - sag * sag).sqrt() + 0.3, near - left);
        }
        return both;
    }
    let gone = 1.0 - (1.0 - k).powi(3);
    let mix = |a: f64, b: f64| a + (b - a) * gone;
    // How far from the middle it takes hold of the drop, along the outline: on its flanks at first, near the middle at
    // the end. From there the place, and the way the outline runs outwards.
    let hold = mix(flat + r * FRAC_PI_2, 11.0_f64.min(half * 0.6));
    let turn = ((hold - flat) / r).clamp(0.0, FRAC_PI_2);
    let (sin, cos) = turn.sin_cos();
    let b = if hold <= flat { hold } else { flat + r * sin };
    let y = (near + r * (1.0 - cos)).max(15.0_f64.min(far * 0.55) * (1.0 - gone));
    let foot = mix(half + 16.0, 13.0);
    let waist = b * (1.0 - k).powf(0.85);
    // Both handles together decide how thin it is in the middle.
    let reach = ((4.0 * (foot + b) - 8.0 * waist) / 3.0).max(6.0);
    let mut h1 = reach / (1.0 + cos);
    if sin > 1e-3 {
        h1 = h1.clamp(y * 0.35 * sin, (y * 0.8 / sin).max(y * 0.35));
    }
    let h0 = (reach - h1 * cos).max(4.0);
    let on = middle + (at - middle) * 0.25 * smooth(k * 2.0);
    root.set(on);
    let (p, q) = ((middle - b, y), (middle + b, y));
    let line = |k: f64| (p.0 + (q.0 - p.0) * k, y);
    vec![(
        (on - foot, 0.0),
        vec![
            [(on - foot + h0, 0.0), (p.0 + h1 * cos, y - h1 * sin), p],
            [line(1.0 / 3.0), line(2.0 / 3.0), q],
            [(q.0 - h1 * cos, y - h1 * sin), (on + foot - h0, 0.0), (on + foot, 0.0)],
        ],
    )]
}

/// Turns (along, away) into points of the overlay, which counts from the upper left.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub side: Side,
    /// The side of the screen in the overlay.
    pub line: f64,
}
impl Place {
    fn at(self, (along, away): P) -> NSPoint {
        match self.side {
            Side::Top => NSPoint::new(along, self.line + away),
            Side::Bottom => NSPoint::new(along, self.line - away),
            Side::Left => NSPoint::new(self.line + away, along),
            Side::Right => NSPoint::new(self.line - away, along),
        }
    }
    /// A window as a drop at rest.
    pub(crate) fn drop(self, r: &Rect) -> Drop {
        match self.side {
            Side::Top => [r.x, r.x + r.w, r.y - self.line, r.y + r.h - self.line, 0.0],
            Side::Bottom => [r.x, r.x + r.w, self.line - r.y - r.h, self.line - r.y, 0.0],
            Side::Left => [r.y, r.y + r.h, r.x - self.line, r.x + r.w - self.line, 0.0],
            Side::Right => [r.y, r.y + r.h, self.line - r.x - r.w, self.line - r.x, 0.0],
        }
    }
    pub(crate) fn body(self, d: &Drop) -> NSRect {
        let (p, q) = (self.at((d[0], d[2])), self.at((d[1].max(d[0] + 1.0), d[3].max(d[2] + 1.0))));
        NSRect::new(NSPoint::new(p.x.min(q.x), p.y.min(q.y)), NSSize::new((p.x - q.x).abs(), (p.y - q.y).abs()))
    }
    pub(crate) fn neck(self, pieces: Vec<Piece>) -> Outline {
        let path = CGMutablePath::new();
        let t = std::ptr::null();
        for (start, curves) in pieces {
            // SAFETY: a live path and no transform.
            unsafe {
                let s = self.at(start);
                CGMutablePath::move_to_point(Some(&path), t, s.x, s.y);
                for c in curves {
                    let [a, b, e] = c.map(|p| self.at(p));
                    CGMutablePath::add_curve_to_point(Some(&path), t, a.x, a.y, b.x, b.y, e.x, e.y);
                }
                CGMutablePath::close_subpath(Some(&path));
            }
        }
        path
    }
}
/// The light in the drop, in parts of the window it becomes: where the light of that window is too.
#[derive(Debug, Clone, Copy)]
pub struct Glow {
    pub hue: Hue,
    pub at: P,
    pub reach: P,
    pub rest: f64,
}

/// Everything about one way: the screen, where the drop hangs, what it becomes.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    pub screen: Rect,
    pub side: Side,
    /// Where along the side, in points of all screens.
    pub at: f64,
    pub window: Rect,
    pub radius: f64,
    pub ground: [f64; 3],
    /// A window without a light in it has none on its way either.
    pub glow: Option<Glow>,
    /// The level the drop goes at.
    pub level: isize,
    /// Which window it is.
    pub key: isize,
}

/// A window of ours that can be cut to the drop: itself, the layer that holds everything, and the page in it.
pub struct Skin {
    pub window: Retained<NSWindow>,
    pub root: Retained<CALayer>,
    pub page: Retained<CALayer>,
    /// How far the window reaches beyond what it becomes at both ends of its side: room for the hollows of one that hangs
    /// on the edge.
    pub inset: f64,
    /// Its own black behind the page, out of the way while the drop is seen there.
    pub back: Option<Retained<CALayer>>,
}

/// The side a window is nearest to, and the place across from its middle.
pub fn nearest(screen: &Rect, window: &Rect) -> (Side, f64) {
    let (x, y) = (window.x + window.w / 2.0, window.y + window.h / 2.0);
    let all = [
        (window.x - screen.x, Side::Left, y),
        (screen.x + screen.w - window.x - window.w, Side::Right, y),
        (window.y - screen.y, Side::Top, x),
        (screen.y + screen.h - window.y - window.h, Side::Bottom, x),
    ];
    let best = all.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    best.map_or((Side::Right, y), |b| (b.1, b.2))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Gather,
    Go,
    /// Another window is there, the drop fades off it.
    Fade,
    /// The drop comes up over another window before that one is taken away.
    Cover,
    Back,
    Home,
    Over,
}
type Call = Box<dyn Fn()>;

/// One drop on its way. The drop and its neck are there twice, as the black of the form and as the mask of its light.
struct Run {
    way: Way,
    window: Retained<NSPanel>,
    holder: Retained<CALayer>,
    bodies: [Retained<CAShapeLayer>; 2],
    necks: [Retained<CAShapeLayer>; 2],
    form: Form<5>,
    thread: Form<5>,
    root: Rc<Cell<f64>>,
    lamp: Option<Lamp>,
    place: Place,
    at: f64,
    snap: f64,
    /// The window it becomes, in the overlay, and as a drop at rest.
    frame: Rect,
    home: Drop,
    skin: Option<(Skin, Retained<CAShapeLayer>, Form<5>)>,
    /// The ground of that window. It is taken away on the way, so that the light of the drop is seen behind the page.
    under: RefCell<Option<Retained<CGColor>>>,
    step: Cell<Step>,
    since: Cell<f64>,
    show: RefCell<Option<Call>>,
    settled: RefCell<Option<Call>>,
    gone: RefCell<Option<Call>>,
}

thread_local! {
    static SPEED: Cell<f32> = const { Cell::new(1.0) };
    static RUNS: RefCell<Vec<Rc<Run>>> = const { RefCell::new(Vec::new()) };
}
fn running(key: isize) -> Option<Rc<Run>> {
    RUNS.with_borrow(|r| r.iter().find(|r| r.way.key == key).cloned())
}

impl Run {
    fn new(m: MainThreadMarker, way: Way, skin: Option<Skin>) -> Self {
        // Large enough for the window, the side and everything the drop does between them.
        let (s, r) = (&way.screen, &way.window);
        let (mut x0, mut y0, mut x1, mut y1) = (r.x - 40.0, r.y - 40.0, r.x + r.w + 40.0, r.y + r.h + 40.0);
        match way.side {
            Side::Top | Side::Bottom => (x0, x1) = (x0.min(way.at - 100.0), x1.max(way.at + 100.0)),
            Side::Left | Side::Right => (y0, y1) = (y0.min(way.at - 100.0), y1.max(way.at + 100.0)),
        }
        match way.side {
            Side::Top => y0 = s.y,
            Side::Bottom => y1 = s.y + s.h,
            Side::Left => x0 = s.x,
            Side::Right => x1 = s.x + s.w,
        }
        let all = Rect::new(x0, y0, x1 - x0, y1 - y0);
        let (window, holder) = overlay(m, &all, way.level);
        let bounds = holder.bounds();
        let [red, green, blue] = way.ground;
        let ground = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0).CGColor();
        let piece = || {
            let l = CAShapeLayer::new();
            l.setFrame(bounds);
            l.setFillColor(Some(&ground));
            l
        };
        let (bodies, necks) = ([piece(), piece()], [piece(), piece()]);
        let line = match way.side {
            Side::Top | Side::Left => 0.0,
            Side::Bottom => all.h,
            Side::Right => all.w,
        };
        let place = Place { side: way.side, line };
        let at = match way.side {
            Side::Top | Side::Bottom => way.at - all.x,
            Side::Left | Side::Right => way.at - all.y,
        };
        let frame = Rect::new(r.x - all.x, r.y - all.y, r.w, r.h);
        let home = place.drop(&frame);
        let lamp = way.glow.map(|g| {
            let start = place.at((at, -30.0));
            let spec = Spec {
                hue: g.hue,
                at: (start.x, start.y),
                reach: (r.w * g.reach.0, r.h * g.reach.1),
                rest: 0.0,
                full: 0.95,
                root: Root::None,
            };
            Lamp::new((all.w, all.h), spec)
        });
        let (glow, mask) = (CALayer::new(), CALayer::new());
        quietly(|| {
            for l in [&glow, &mask] {
                l.setFrame(bounds);
            }
            for l in [&bodies[0], &necks[0]] {
                holder.addSublayer(l);
            }
            for l in [&bodies[1], &necks[1]] {
                mask.addSublayer(l);
            }
            if let Some(lamp) = &lamp {
                glow.addSublayer(&lamp.layer);
                // SAFETY: the mask belongs to no other layer.
                unsafe { glow.setMask(Some(&mask)) };
                holder.addSublayer(&glow);
            }
        });
        if (speed() - 1.0).abs() > 1e-3 {
            pace(&holder, speed());
        }
        let skin = skin.map(|s| {
            let mask = CAShapeLayer::new();
            mask.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(r.w, r.h + 2.0 * s.inset)));
            (s, mask, Form::new(home))
        });
        Self {
            way,
            window,
            holder,
            bodies,
            necks,
            form: Form::new(seed(at)),
            thread: Form::new(seed(at)),
            root: Rc::new(Cell::new(at)),
            lamp,
            place,
            at,
            // Early enough for both ends to be drawn back by the time the drop arrives.
            snap: (home[2] * 0.6).clamp(9.0, 90.0),
            frame,
            home,
            skin,
            under: RefCell::new(None),
            step: Cell::new(Step::Over),
            since: Cell::new(0.0),
            show: RefCell::new(None),
            settled: RefCell::new(None),
            gone: RefCell::new(None),
        }
    }
    fn time(&self) -> f64 {
        self.holder.convertTime_fromLayer(CACurrentMediaTime(), None)
    }
    fn begin(&self, step: Step) {
        self.step.set(step);
        self.since.set(self.time());
    }
    fn send(&self, to: Drop, springs: Option<Springs>) {
        let (place, radius, at, snap) = (self.place, self.way.radius, self.at, self.snap);
        let now = self.form.now(&self.bodies[0]);
        self.form.go(&[&self.bodies[0], &self.bodies[1]], now, to, springs, |d| {
            blob::card(place.body(&d), corner(&d, radius))
        });
        // The end is drawn first; where the neck stands is known again only from the beginning on.
        let (root, first, ended) = (&self.root, self.root.get(), Cell::new(false));
        self.thread.go(&[&self.necks[0], &self.necks[1]], now, to, springs, |d| {
            let pieces = neck(&d, radius, at, snap, root);
            if !ended.replace(true) {
                root.set(first);
            }
            place.neck(pieces)
        });
        if let Some((s, mask, form)) = &self.skin {
            // The same drop as the window sees it, which counts from its own lower left.
            let (r, inset) = (self.frame, s.inset);
            form.go(&[mask], now, to, springs, |d| {
                let b = place.body(&d);
                let origin = NSPoint::new(b.origin.x - r.x, inset + r.h - (b.origin.y - r.y) - b.size.height);
                blob::card(NSRect::new(origin, b.size), corner(&d, radius))
            });
        }
    }
    /// How far the drop still is from where it goes, in points.
    fn left(&self) -> f64 {
        let (now, speed) = self.form.now(&self.bodies[0]);
        let most = (self.home[1] - self.home[0]).min(self.home[3] - self.home[2]) / 2.0;
        let round = (now[4] - self.home[4]).abs() * (most - self.way.radius).max(0.0) * 0.3;
        (0..4).map(|i| (now[i] - self.home[i]).abs() + speed[i].abs() * 0.02).fold(round, f64::max)
    }
    /// The light at the place of the window's own light, or at the drop's while that hangs on the side.
    fn shine(&self, there: bool) {
        let (Some(lamp), Some(g)) = (&self.lamp, self.way.glow) else { return };
        let r = &self.frame;
        lamp.aim(if there {
            Spec {
                at: (r.x + r.w * g.at.0, r.y + r.h * g.at.1),
                reach: (r.w * g.reach.0, r.h * g.reach.1),
                rest: g.rest,
                ..lamp.spec()
            }
        } else {
            let p = self.place.at((self.at, 22.0));
            Spec { at: (p.x, p.y), reach: (95.0, 85.0), rest: 0.55, ..lamp.spec() }
        });
    }
    fn call(what: &RefCell<Option<Call>>) {
        let call = what.borrow_mut().take();
        if let Some(call) = call {
            call();
        }
    }
    /// Lets go of the side and becomes the window.
    fn leave(&self) {
        self.begin(Step::Go);
        if let Some((s, mask, _)) = &self.skin {
            Self::call(&self.show);
            self.cut(s, mask);
            s.page.removeAllAnimations();
            // Not before the light of the drop has come to where the light of the page is.
            blob::ease(&s.page, "opacity", 0.0, 1.0, 0.26, 0.11);
        }
        self.send(self.home, Some(GO));
        self.shine(true);
    }
    /// Shrinks, runs back to the side and hangs there for a moment.
    fn back(&self) {
        self.begin(Step::Back);
        self.send(gathered(self.at, self.home[2]), Some(BACK));
        self.shine(false);
        if let Some((s, ..)) = &self.skin {
            // Stays away until the window comes again; the drop goes back empty.
            blob::vanish(&s.page, 0.1, 0.6);
        }
    }
    fn end(&self) {
        self.step.set(Step::Over);
        self.window.orderOut(None);
    }
    /// The window is seen only where the drop is, over the drop and its light.
    fn cut(&self, s: &Skin, mask: &CAShapeLayer) {
        if self.under.borrow().is_none() {
            self.under.replace(s.root.backgroundColor());
        }
        quietly(|| {
            s.root.setBackgroundColor(None);
            // The page may be black beside a round window; there the drop is seen.
            s.root.setCornerRadius(if s.inset > 0.0 { 0.0 } else { self.way.radius });
            if let Some(b) = &s.back {
                b.setHidden(true);
            }
            s.root.setMasksToBounds(true);
            // SAFETY: the mask belongs to no other layer.
            unsafe { s.root.setMask(Some(mask)) };
            pace(&s.root, speed());
        });
        self.window.orderWindow_relativeTo(NSWindowOrderingMode::Below, s.window.windowNumber());
    }
    fn uncut(&self) {
        if let Some((s, ..)) = &self.skin {
            quietly(|| {
                if let Some(c) = self.under.take() {
                    s.root.setBackgroundColor(Some(&c));
                }
                if let Some(b) = &s.back {
                    b.setHidden(false);
                }
                // SAFETY: only takes the mask away.
                unsafe { s.root.setMask(None) };
                pace(&s.root, 1.0);
            });
        }
    }
    fn tick(&self) -> bool {
        if let Some(l) = &self.lamp {
            l.tick();
        }
        let t = self.time() - self.since.get();
        match self.step.get() {
            Step::Gather if t > TURN => self.leave(),
            Step::Go if self.skin.is_some() => {
                if t > 0.2 && self.left() < 0.3 {
                    self.uncut();
                    self.end();
                    Self::call(&self.settled);
                }
            }
            Step::Go if self.left() < 4.0 + 0.006 * self.frame.w.max(self.frame.h) => {
                self.begin(Step::Fade);
                Self::call(&self.show);
                let seconds = 0.15 / f64::from(speed());
                let w = &self.window;
                crate::panel::animate(w, w.frame(), 0.0, seconds, [0.4, 0.0, 0.6, 1.0], || {});
            }
            Step::Fade if t > 0.2 => self.end(),
            Step::Cover if t > COVER => {
                Self::call(&self.gone);
                self.back();
            }
            Step::Back if t > TAKEN => {
                self.begin(Step::Home);
                self.send(seed(self.at), Some(HOME));
                if let Some(l) = &self.lamp {
                    let to = self.place.at((self.at, -60.0));
                    l.aim(Spec { at: (to.x, to.y), rest: 0.0, ..l.spec() });
                }
            }
            Step::Home if t > 0.3 => {
                self.uncut();
                self.end();
                Self::call(&self.gone);
            }
            _ => {}
        }
        if let Some((s, ..)) = self.skin.as_ref().filter(|_| self.step.get() != Step::Over) {
            // The shadow follows the outline, which AppKit only looks at when told.
            s.window.invalidateShadow();
        }
        self.step.get() != Step::Over
    }
}
fn start(run: Rc<Run>) {
    let key = run.way.key;
    RUNS.with_borrow_mut(|r| {
        r.retain(|r| r.way.key != key);
        r.push(run.clone());
    });
    follow(move || {
        let on = run.tick();
        if !on {
            RUNS.with_borrow_mut(|r| r.retain(|r| !Rc::ptr_eq(r, &run)));
        }
        on
    });
}

define_class!(
    // SAFETY: NSPanel is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Loose;

    impl Loose {
        /// AppKit would push it out from under the menu bar, away from the window it belongs to.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

pub(crate) fn overlay(m: MainThreadMarker, frame: &Rect, level: isize) -> (Retained<NSPanel>, Retained<CALayer>) {
    let all = NSRect::new(NSPoint::ZERO, NSSize::new(frame.w, frame.h));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    // SAFETY: the designated initialiser with plain values.
    let window: Retained<Loose> = unsafe {
        msg_send![Loose::alloc(m), initWithContentRect: all, styleMask: style,
            backing: NSBackingStoreType::Buffered, defer: true]
    };
    let window: Retained<NSPanel> = Retained::into_super(window);
    // SAFETY: released by us, not by AppKit.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setLevel(level);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Transient
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    window.setIgnoresMouseEvents(true);
    window.setHidesOnDeactivate(false);
    window.setCanHide(false);
    window.setOpaque(false);
    window.setHasShadow(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    let view = NSView::initWithFrame(NSView::alloc(m), all);
    view.setWantsLayer(true);
    window.setContentView(Some(&view));
    let holder = CALayer::new();
    holder.setFrame(all);
    // Counted from the top. AppKit turns the layer of the view as it likes, so this is one below it.
    holder.setGeometryFlipped(true);
    if let Some(l) = view.layer() {
        l.addSublayer(&holder);
    }
    window.setFrame_display(crate::displays::to_appkit(frame, m), true);
    (window, holder)
}

/// Where a window goes that is on its way, or comes from.
pub fn on_its_way(key: isize) -> Option<Rect> {
    running(key).map(|r| r.way.window)
}
/// Whether a window is just coming but cannot be seen yet.
pub fn coming(key: isize) -> bool {
    running(key).is_some_and(|r| r.show.borrow().is_some() && matches!(r.step.get(), Step::Gather | Step::Go))
}
/// Ends the way of a window at once, without showing or hiding anything.
pub fn stop(key: isize) {
    if let Some(run) = running(key) {
        run.uncut();
        run.end();
        RUNS.with_borrow_mut(|r| r.retain(|r| !Rc::ptr_eq(r, &run)));
    }
}

/// A drop falls off the side and becomes the window. `show` puts the window there, uncut; `settled` is called when the
/// drop has arrived and the window stands for itself.
pub fn come(
    m: MainThreadMarker,
    way: Way,
    skin: Option<Skin>,
    reduce: bool,
    show: impl Fn() + 'static,
    settled: impl Fn() + 'static,
) {
    if crate::panel::reduced(reduce) {
        stop(way.key);
        show();
        settled();
        return;
    }
    let same = running(way.key).filter(|r| r.way.window == way.window && r.step.get() != Step::Over);
    if let Some(run) = same {
        run.gone.take();
        run.settled.replace(Some(Box::new(settled)));
        match run.step.get() {
            Step::Gather => drop(run.show.replace(Some(Box::new(show)))),
            Step::Back | Step::Home => {
                run.show.replace(Some(Box::new(show)));
                run.leave();
            }
            // Already on its way there.
            _ => {}
        }
        return;
    }
    stop(way.key);
    let run = Rc::new(Run::new(m, way, skin));
    run.show.replace(Some(Box::new(show)));
    run.settled.replace(Some(Box::new(settled)));
    run.send(seed(run.at), None);
    run.window.orderFrontRegardless();
    run.begin(Step::Gather);
    run.send(gathered(run.at, run.home[2]), Some(GATHER));
    run.shine(false);
    start(run);
}

/// The window becomes a drop again and is taken in by the side. `gone` takes the window away; while the window can be
/// cut that is at the end, else as soon as the drop covers it.
pub fn go(m: MainThreadMarker, way: Way, skin: Option<Skin>, reduce: bool, gone: impl Fn() + 'static) {
    if crate::panel::reduced(reduce) {
        stop(way.key);
        gone();
        return;
    }
    if let Some(run) = running(way.key) {
        match run.step.get() {
            Step::Gather => {
                // Called back before anything of the window was seen.
                run.show.take();
                gone();
                run.begin(Step::Home);
                run.send(seed(run.at), Some(HOME));
                return;
            }
            Step::Go if run.skin.is_some() || run.show.borrow().is_some() => {
                run.show.take();
                if run.skin.is_some() {
                    run.gone.replace(Some(Box::new(gone)));
                } else {
                    gone();
                }
                run.back();
                return;
            }
            Step::Back | Step::Home => {
                run.gone.replace(Some(Box::new(gone)));
                return;
            }
            _ => stop(way.key),
        }
    }
    let run = Rc::new(Run::new(m, way, skin));
    run.gone.replace(Some(Box::new(gone)));
    run.root.set((run.home[0] + run.home[1]) / 2.0);
    run.send(run.home, None);
    if let (Some(l), Some(g)) = (&run.lamp, way.glow) {
        // The light is there already.
        let r = &run.frame;
        l.put(Spec { at: (r.x + r.w * g.at.0, r.y + r.h * g.at.1), rest: g.rest, ..l.spec() });
    }
    if let Some((s, mask, _)) = &run.skin {
        run.window.orderFrontRegardless();
        run.cut(s, mask);
        run.back();
    } else {
        run.window.setAlphaValue(0.0);
        run.window.orderFrontRegardless();
        let w = &run.window;
        crate::panel::animate(w, w.frame(), 1.0, COVER / f64::from(speed()), [0.0, 0.0, 1.0, 1.0], || {});
        run.begin(Step::Cover);
    }
    start(run);
}

/// Lets an ordinary window come to where the user is, also next to an app in full screen, instead of taking the user to
/// the window.
///
/// # Safety
/// `window` is a live `NSWindow`.
pub unsafe fn come_along(_: MainThreadMarker, window: *mut c_void) {
    // SAFETY: the caller hands over a live window.
    let w: &NSWindow = unsafe { &*window.cast() };
    let mut b = w.collectionBehavior();
    b.remove(NSWindowCollectionBehavior::FullScreenPrimary | NSWindowCollectionBehavior::CanJoinAllSpaces);
    b.insert(NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary);
    w.setCollectionBehavior(b);
}
/// Shows a window and leaves the keyboard where it is.
///
/// # Safety
/// `window` is a live `NSWindow`.
#[cfg(feature = "probe")]
pub unsafe fn front(_: MainThreadMarker, window: *mut c_void) {
    // SAFETY: the caller hands over a live window.
    let w: &NSWindow = unsafe { &*window.cast() };
    w.orderFrontRegardless();
}

/// 1, except while a movement is looked at.
pub(crate) fn speed() -> f32 {
    SPEED.with(Cell::get)
}
#[cfg(feature = "probe")]
pub fn slow(_: MainThreadMarker, speed: f32) {
    SPEED.with(|s| s.set(speed));
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A drop of 80 by 50 that has come so far.
    fn hung(near: f64) -> Vec<Piece> {
        neck(&[60.0, 140.0, near, near + 50.0, 1.0], 12.0, 100.0, 100.0, &Cell::new(100.0))
    }
    fn on(s: P, [a, b, e]: [P; 3], t: f64) -> P {
        let u = 1.0 - t;
        let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (w0 * s.0 + w1 * a.0 + w2 * b.0 + w3 * e.0, w0 * s.1 + w1 * a.1 + w2 * b.1 + w3 * e.1)
    }
    /// Half of the narrowest width of the neck.
    fn waist(pieces: &[Piece]) -> f64 {
        let (s, c) = &pieces[0];
        (0..=40).map(|i| on(*s, c[0], f64::from(i) / 40.0)).map(|p| 100.0 - p.0).fold(f64::MAX, f64::min)
    }

    #[test]
    fn the_neck_gets_thinner_breaks_and_is_taken_in() {
        let mut last = f64::MAX;
        for i in 0..=39 {
            let n = hung(f64::from(i) * 2.5);
            assert_eq!((n.len(), n[0].1.len()), (1, 3));
            let w = waist(&n);
            assert!(w <= last + 0.6, "{i}: {w} after {last}");
            last = w;
        }
        assert!(last < 6.0, "thin before it breaks: {last}");
        // Broken: a rest at the side and one on the drop, both soon gone.
        assert_eq!(hung(104.0).len(), 2);
        assert!(hung(160.0).is_empty());
        // Nothing is drawn while the drop is still inside the side.
        assert!(neck(&[0.0, 30.0, -9.0, 0.0, 1.0], 9.0, 15.0, 20.0, &Cell::new(0.0)).is_empty());
    }
    #[test]
    fn it_runs_into_the_drop_and_the_side_without_a_bend() {
        for i in 1..39 {
            let near = f64::from(i) * 2.5;
            let n = hung(near);
            let (s, c) = &n[0];
            let [a, b, e] = c[0];
            // It leaves along the side.
            assert!(s.1 == 0.0 && a.1 == 0.0 && a.0 > s.0);
            // It arrives where the outline is, in the direction the outline has there: across the radius.
            let (cx, cy) = (60.0 + 25.0, near + 25.0);
            let (rx, ry) = (e.0 - cx, e.1 - cy);
            if e.0 < cx {
                assert!((rx.hypot(ry) - 25.0).abs() < 1.5, "{near}: {}", rx.hypot(ry));
                let (dx, dy) = (e.0 - b.0, e.1 - b.1);
                let bend = (rx * dx + ry * dy) / (rx.hypot(ry) * dx.hypot(dy));
                assert!(bend.abs() < 0.12, "{near}: {bend}");
            }
        }
    }
    #[test]
    fn a_window_falls_from_the_side_it_is_nearest_to() {
        let s = Rect::new(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(nearest(&s, &Rect::new(1060.0, 50.0, 200.0, 188.0)), (Side::Right, 144.0));
        assert_eq!(nearest(&s, &Rect::new(20.0, 300.0, 200.0, 188.0)), (Side::Left, 394.0));
        assert_eq!(nearest(&s, &Rect::new(500.0, 600.0, 200.0, 188.0)), (Side::Bottom, 600.0));
        // The same window seen from each side is the same rectangle.
        for (side, line) in [(Side::Left, 0.0), (Side::Right, 400.0), (Side::Top, 0.0), (Side::Bottom, 300.0)] {
            let p = Place { side, line };
            let b = p.body(&p.drop(&Rect::new(100.0, 20.0, 200.0, 60.0)));
            assert_eq!((b.origin.x, b.origin.y, b.size.width, b.size.height), (100.0, 20.0, 200.0, 60.0), "{side:?}");
        }
    }
    #[test]
    fn it_is_round_on_the_way_and_like_the_window_at_the_end() {
        assert_eq!(corner(&[0.0, 100.0, 0.0, 60.0, 1.0], 10.0), 30.0);
        assert_eq!(corner(&[0.0, 100.0, 0.0, 60.0, 0.0], 10.0), 10.0);
        assert_eq!(corner(&[0.0, 12.0, 0.0, 60.0, 0.0], 10.0), 6.0);
    }
}
