//! A black shape that grows out of the frame of the screen as if the frame were liquid: a body along the edge, an arm
//! that reaches out of it, hollow where they meet. A change moves the few measures of the body on springs, and every
//! moment on the way is a whole, clean form of its own. All of them are worked out beforehand and handed over at once,
//! so the window server shows them without this app drawing a single frame. A change of mind on the way goes on with
//! the speed the shape has.

use crate::light::{Hue, Lamp, Root, Spec};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSFont, NSFontWeight, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
    NSImage, NSImageSymbolConfiguration, NSPanel, NSPasteboardWriting, NSResponder, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_graphics::{CGMutablePath, CGPath};
use objc2_foundation::{
    NSArray, NSNumber, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL,
};
use objc2_quartz_core::{
    kCAAlignmentCenter, kCAAlignmentLeft, kCAAlignmentRight, kCAAnimationDiscrete, kCACornerCurveContinuous,
    kCAFillModeBackwards, kCATruncationEnd, CABasicAnimation, CACurrentMediaTime, CAKeyframeAnimation, CALayer,
    CAMediaTiming, CAMediaTimingFunction, CAShapeLayer, CASpringAnimation, CATextLayer, CATransaction,
};
use ol_core::window::Rect;
use std::cell::{Cell, RefCell};

/// The edge of the screen a shape hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
}

/// Reaches out of the body. With no reach it lies hidden in the body's side and waits there for its next appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arm {
    pub at: f64,
    pub thick: f64,
    pub reach: f64,
}

/// Lengths along the edge and away from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub from: f64,
    pub to: f64,
    pub depth: f64,
    pub arm: Arm,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Move([f64; 2]),
    Line([f64; 2]),
    Curve([f64; 2], [f64; 2], [f64; 2]),
}

/// A quarter of a circle as one curve.
const ROUND: f64 = 0.5523;
/// The one curve of the app: every corner and every hollow has this radius, at the ends of the Dock as on a card on it.
pub const CORNER: f64 = 20.0;
/// A corner of the system does not begin as a circle: its curve grows from nothing and falls to nothing again, and
/// reaches this much further along both sides.
const SOFT: f64 = 0.528_665;
/// Room beside a form for the whole curve of its hollow.
pub const END: f64 = 31.0;
/// Forms a second.
const RATE: f64 = 120.0;

/// The outline as (along, away) from the edge. The steps are the same in number and kind for every body.
fn outline(b: &Body) -> [Step; 16] {
    let (w, e) = (b.depth, b.arm.reach.max(0.0));
    let length = (b.to - b.from).max(0.0);
    // Corner and hollow share the side while it is short.
    let f = CORNER.min(w * 0.5);
    let r = CORNER.min(w * 0.5).min(length / 2.0);
    let (mut b0, mut b1) = (b.arm.at - b.arm.thick / 2.0, b.arm.at + b.arm.thick / 2.0);
    let hollow = CORNER.min(e * 0.5);
    let br = CORNER.min(e * 0.5).min(b.arm.thick / 2.0);
    // An arm close to an end takes the end along: the corner and the hollow between them shrink with the room there is,
    // until one straight side is left. The further the arm is out, the more so; one still inside changes nothing.
    let inside = 1.0 - (e / (2.0 * CORNER)).min(1.0);
    let left = |room: f64| (room.max(0.0) / (r + hollow).max(1e-6)).min(1.0).max(inside);
    let (k0, k1) = (left(b0 - b.from), left(b.to - b1));
    let (r0, h0, r1, h1) = (r * k0, hollow * k0, r * k1, hollow * k1);
    b0 = b0.max(b.from + r0 + h0);
    b1 = b1.min(b.to - r1 - h1);
    let k = 1.0 - ROUND;
    use Step::{Curve, Line, Move};
    [
        Move([b.from - f, 0.0]),
        Curve([b.from - f * k, 0.0], [b.from, f * k], [b.from, f]),
        Line([b.from, w - r0]),
        Curve([b.from, w - r0 * k], [b.from + r0 * k, w], [b.from + r0, w]),
        Line([b0 - h0, w]),
        Curve([b0 - h0 * k, w], [b0, w + h0 * k], [b0, w + h0]),
        Line([b0, w + e - br]),
        Curve([b0, w + e - br * k], [b0 + br * k, w + e], [b0 + br, w + e]),
        Line([b1 - br, w + e]),
        Curve([b1 - br * k, w + e], [b1, w + e - br * k], [b1, w + e - br]),
        Line([b1, w + h1]),
        Curve([b1, w + h1 * k], [b1 + h1 * k, w], [b1 + h1, w]),
        Line([b.to - r1, w]),
        Curve([b.to - r1 * k, w], [b.to, w - r1 * k], [b.to, w - r1]),
        Line([b.to, f]),
        Curve([b.to, f * k], [b.to + f * k, 0.0], [b.to + f, 0.0]),
    ]
}

fn end_of(s: &Step) -> [f64; 2] {
    match *s {
        Step::Move(p) | Step::Line(p) | Step::Curve(_, _, p) => p,
    }
}
/// Gives the quarters of circles in an outline of straight pieces and quarters the curve of the system, as far as the
/// straight pieces beside them have room. `ends` is the room beyond both ends. What is as round as it can be, like a
/// drop, stays so.
fn soften(steps: &[Step], ends: f64) -> Vec<Step> {
    // Along the side before the corner, and along the one after it, in radii: as a circle, and as the system does it.
    const CIRCLE: [[f64; 2]; 10] = [
        [1.0, 0.0],
        [0.8697, 0.0],
        [0.7407, 0.0254],
        [0.6202, 0.0749],
        [0.3728, 0.1765],
        [0.1765, 0.3728],
        [0.0749, 0.6202],
        [0.0254, 0.7407],
        [0.0, 0.8697],
        [0.0, 1.0],
    ];
    const SYSTEM: [[f64; 2]; 10] = [
        [1.0 + SOFT, 0.0],
        [1.088_493, 0.0],
        [0.868_407, 0.0],
        [0.631_494, 0.074_911],
        [0.372_824, 0.169_06],
        [0.169_06, 0.372_824],
        [0.074_911, 0.631_494],
        [0.0, 0.868_407],
        [0.0, 1.088_493],
        [0.0, 1.0 + SOFT],
    ];
    let straight = |i: usize| match steps.get(i) {
        Some(Step::Line(p)) => {
            let from = end_of(&steps[i - 1]);
            (p[0] - from[0]).hypot(p[1] - from[1]) / 2.0
        }
        _ => 0.0,
    };
    let mut out: Vec<Step> = Vec::with_capacity(steps.len() * 3);
    for (i, s) in steps.iter().enumerate() {
        let Step::Curve(a, _, p) = *s else {
            out.push(*s);
            continue;
        };
        let from = end_of(&steps[i - 1]);
        let r = (p[0] - from[0]).abs();
        if r < 0.05 || (p[1] - from[1]).abs() < 0.05 {
            out.push(Step::Line(p));
            continue;
        }
        let before = if i == 1 { ends } else { straight(i - 1) };
        let after = if i + 1 == steps.len() { ends } else { straight(i + 1) };
        let k = (before.min(after) / (SOFT * r)).clamp(0.0, 1.0);
        let tip = if (a[1] - from[1]).abs() < 1e-9 { [p[0], from[1]] } else { [from[0], p[1]] };
        let at = |n: usize| {
            let [x, y] = [0, 1].map(|j| CIRCLE[n][j] + (SYSTEM[n][j] - CIRCLE[n][j]) * k);
            [0, 1].map(|j| tip[j] + (from[j] - tip[j]) * x + (p[j] - tip[j]) * y)
        };
        match out.last_mut() {
            Some(Step::Move(q) | Step::Line(q)) => *q = at(0),
            _ => out.push(Step::Line(at(0))),
        }
        out.extend([1, 4, 7].map(|n| Step::Curve(at(n), at(n + 1), at(n + 2))));
    }
    out
}

/// What hangs on a side or stands on one: from, to, how deep, and how much of a drop it still is, from 1 to 0. A drop is
/// as round and as hollow as it can be. `room` is how long the side is.
pub fn hung(from: f64, to: f64, depth: f64, drop: f64, room: f64, place: impl Fn(f64, f64) -> NSPoint) -> Outline {
    let (to, w, drop) = (to.max(from + 1.0), depth.max(0.0), drop.clamp(0.0, 1.0));
    let most = w.min((to - from) / 2.0);
    let beside = from.min(room - to).max(0.0);
    let mut r = (CORNER + (most - CORNER).max(0.0) * drop).min(most);
    let mut f = (CORNER + (0.9 * w - CORNER).clamp(0.0, 70.0) * drop).min(w).min(beside);
    let over = (r + f) / w.max(0.01);
    if over > 1.0 {
        (r, f) = (r / over, f / over);
    }
    let k = 1.0 - ROUND;
    use Step::{Curve, Line, Move};
    let steps = [
        Move([from - f, 0.0]),
        Curve([from - f * k, 0.0], [from, f * k], [from, f]),
        Line([from, w - r]),
        Curve([from, w - r * k], [from + r * k, w], [from + r, w]),
        Line([to - r, w]),
        Curve([to - r * k, w], [to, w - r * k], [to, w - r]),
        Line([to, f]),
        Curve([to, f * k], [to + f * k, 0.0], [to + f, 0.0]),
    ];
    trace(&soften(&steps, beside - f), place)
}
/// A window that stands free, with the same corners.
pub fn card(rect: NSRect, radius: f64) -> Outline {
    let (x0, y0, w, h) = (rect.origin.x, rect.origin.y, rect.size.width, rect.size.height);
    let (x1, y1) = (x0 + w, y0 + h);
    let r = radius.clamp(0.0, (w.min(h) / 2.0).max(0.0));
    let (k, m) = (1.0 - ROUND, x0 + w / 2.0);
    use Step::{Curve, Line, Move};
    // Begins in the middle of a side, so that every corner has a straight piece before and after it.
    let steps = [
        Move([m, y0]),
        Line([x1 - r, y0]),
        Curve([x1 - r * k, y0], [x1, y0 + r * k], [x1, y0 + r]),
        Line([x1, y1 - r]),
        Curve([x1, y1 - r * k], [x1 - r * k, y1], [x1 - r, y1]),
        Line([x0 + r, y1]),
        Curve([x0 + r * k, y1], [x0, y1 - r * k], [x0, y1 - r]),
        Line([x0, y0 + r]),
        Curve([x0, y0 + r * k], [x0 + r * k, y0], [x0 + r, y0]),
        Line([m, y0]),
    ];
    trace(&soften(&steps, 0.0), NSPoint::new)
}

const PARTS: usize = 6;
impl Body {
    fn parts(&self) -> [f64; PARTS] {
        [self.from, self.to, self.depth, self.arm.at, self.arm.thick, self.arm.reach]
    }
    fn of(p: [f64; PARTS]) -> Self {
        // A spring that swings through must not turn the shape inside out.
        let arm = Arm { at: p[3], thick: p[4].max(0.0), reach: p[5].max(0.0) };
        Self { from: p[0], to: p[1].max(p[0]), depth: p[2].max(0.0), arm }
    }
}

/// Where a spring let go at `x` with speed `v` is after `t` seconds on its way to `to`, and how fast.
fn swing((stiff, damp): (f64, f64), t: f64, x: f64, v: f64, to: f64) -> (f64, f64) {
    let own = stiff.sqrt();
    let z = (damp / (2.0 * own)).min(0.999);
    let (wave, y, fade) = (own * (1.0 - z * z).sqrt(), x - to, (-z * own * t).exp());
    let (s, c) = (wave * t).sin_cos();
    let place = fade * (y * c + (v + z * own * y) / wave * s);
    (to + place, fade * (v * c - (z * own * v + stiff * y) / wave * s))
}

/// A change on its way: where from, how fast at the start, and since when in the time of the layer. Every measure has
/// a spring of its own, so one side can run ahead and the rest follow.
#[derive(Debug, Clone, Copy)]
pub struct Move<const N: usize> {
    from: [f64; N],
    speed: [f64; N],
    to: [f64; N],
    since: f64,
    springs: [(f64, f64); N],
}
impl<const N: usize> Move<N> {
    fn at(&self, t: f64) -> ([f64; N], [f64; N]) {
        let (mut x, mut v) = (self.to, [0.0; N]);
        for i in 0..N {
            (x[i], v[i]) = swing(self.springs[i], t.max(0.0), self.from[i], self.speed[i], self.to[i]);
        }
        (x, v)
    }
    /// Until nothing of it can be seen any more.
    pub fn seconds(&self) -> f64 {
        let one = |(stiff, damp): (f64, f64)| {
            let own = stiff.sqrt();
            7.0 / (own * (damp / (2.0 * own)).min(0.999))
        };
        self.springs.iter().map(|s| one(*s)).fold(0.0, f64::max)
    }
}

pub type Outline = objc2_core_foundation::CFRetained<CGMutablePath>;

/// One form of a layer and the way it takes to the next.
pub struct Form<const N: usize> {
    at: Cell<[f64; N]>,
    moving: Cell<Option<Move<N>>>,
}
impl<const N: usize> Form<N> {
    pub const fn new(at: [f64; N]) -> Self {
        Self { at: Cell::new(at), moving: Cell::new(None) }
    }
    pub fn set(&self, at: [f64; N]) {
        self.at.set(at);
        self.moving.set(None);
    }
    pub fn moving(&self, l: &CALayer) -> bool {
        let now = l.convertTime_fromLayer(CACurrentMediaTime(), None);
        self.moving.get().is_some_and(|m| now - m.since < m.seconds())
    }
    /// The measures this moment and how fast they change, also in the middle of a move.
    pub fn now(&self, l: &CALayer) -> ([f64; N], [f64; N]) {
        let now = l.convertTime_fromLayer(CACurrentMediaTime(), None);
        match self.moving.get().filter(|m| now - m.since < m.seconds()) {
            Some(m) => m.at(now - m.since),
            None => (self.at.get(), [0.0; N]),
        }
    }
    /// Sends the layers to `to` on springs, from `start` with its speed, or there at once without springs. All forms on
    /// the way are drawn here and now and handed over together. Answers how long it takes.
    pub fn go(
        &self,
        layers: &[&CAShapeLayer],
        (from, speed): ([f64; N], [f64; N]),
        to: [f64; N],
        springs: Option<[(f64, f64); N]>,
        draw: impl Fn([f64; N]) -> Outline,
    ) -> f64 {
        let key = NSString::from_str("path");
        let Some(first) = layers.first() else { return 0.0 };
        self.at.set(to);
        self.moving.set(None);
        quietly(|| {
            let end = draw(to);
            for l in layers {
                l.setPath(Some(&end));
                l.removeAnimationForKey(&key);
            }
        });
        let Some(springs) = springs else { return 0.0 };
        let since = first.convertTime_fromLayer(CACurrentMediaTime(), None);
        let m = Move { from, speed, to, since, springs };
        self.moving.set(Some(m));
        let n = (m.seconds() * RATE).ceil() as usize;
        let forms: Vec<Retained<AnyObject>> = (0..=n)
            .map(|i| {
                let path = draw(m.at(i as f64 / RATE).0);
                let path: &CGPath = &path;
                let object: &AnyObject = path.as_ref();
                object.retain()
            })
            .collect();
        let a = CAKeyframeAnimation::animationWithKeyPath(Some(&key));
        a.setBeginTime(since);
        // SAFETY: paths are what this key takes; the mode is a constant of the framework.
        unsafe {
            a.setValues(Some(&NSArray::from_retained_slice(&forms)));
            a.setCalculationMode(kCAAnimationDiscrete);
        }
        a.setDuration((n + 1) as f64 / RATE);
        // The first picture may be of a moment just before the beginning.
        // SAFETY: a constant of the framework.
        a.setFillMode(unsafe { kCAFillModeBackwards });
        for l in layers {
            l.addAnimation_forKey(&a, Some(&key));
        }
        m.seconds()
    }
}

/// The outline as a path, for a layer where `place` turns (along, away) into points.
pub fn draw(b: &Body, place: impl Fn(f64, f64) -> NSPoint) -> Outline {
    trace(&soften(&outline(b), END - CORNER), place)
}
fn trace(steps: &[Step], place: impl Fn(f64, f64) -> NSPoint) -> Outline {
    let path = CGMutablePath::new();
    let none = std::ptr::null();
    let at = |p: [f64; 2]| place(p[0], p[1]);
    // SAFETY: a live path and no transform.
    unsafe {
        let mut last = [0.0; 2];
        for s in steps {
            match *s {
                Step::Move(p) => {
                    let p = at(p);
                    CGMutablePath::move_to_point(Some(&path), none, p.x, p.y);
                }
                // A straight piece is a curve too. The system hands out half-way forms made of curves only, and
                // two outlines bend into each other cleanly only when piece meets like piece.
                Step::Line(p) => {
                    let third = |k: f64| at([last[0] + (p[0] - last[0]) * k, last[1] + (p[1] - last[1]) * k]);
                    let (a, b, c) = (third(1.0 / 3.0), third(2.0 / 3.0), at(p));
                    CGMutablePath::add_curve_to_point(Some(&path), none, a.x, a.y, b.x, b.y, c.x, c.y);
                }
                Step::Curve(a, b, c) => {
                    let (a, b, c) = (at(a), at(b), at(c));
                    CGMutablePath::add_curve_to_point(Some(&path), none, a.x, a.y, b.x, b.y, c.x, c.y);
                }
            }
            last = end_of(s);
        }
        CGMutablePath::close_subpath(Some(&path));
    }
    path
}

/// Whether a point (along, away) lies on the body or its arm, with a margin around them.
pub fn covers(b: &Body, along: f64, away: f64, margin: f64) -> bool {
    let within = |v: f64, a: f64, z: f64| (a - margin..=z + margin).contains(&v);
    let arm = b.arm.reach > 0.0
        && within(along, b.arm.at - b.arm.thick / 2.0, b.arm.at + b.arm.thick / 2.0)
        && within(away, 0.0, b.depth + b.arm.reach);
    arm || (within(along, b.from, b.to) && within(away, 0.0, b.depth))
}

/// What is done when something happens, once somebody has said what.
type Call<F> = RefCell<Option<Box<F>>>;
type Pulled = dyn Fn(&BlobView, &NSEvent);

/// How a change is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// Stiffness and damping of the spring.
    Spring(f64, f64),
}
/// Comes with a breath of overshoot, about a third of a second.
pub const LIVELY: Motion = Motion::Spring(300.0, 25.0);
/// Goes without one.
pub const CALM: Motion = Motion::Spring(210.0, 28.0);

struct ViewState {
    click: Call<dyn Fn(f64, f64)>,
    enter: Call<dyn Fn()>,
    /// Pulled away with the button down. A shape that can be is pressed only when the button comes up again.
    pull: Call<Pulled>,
    /// Let go of what was pulled: whether somebody took it.
    dropped: Call<dyn Fn(bool)>,
    down: Cell<Option<NSPoint>>,
    /// What a screen reader says of it, and what its press does. Nameless shapes are only an extra for the eye.
    name: RefCell<String>,
    press: Call<dyn Fn()>,
}

define_class!(
    // SAFETY: NSView is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ViewState]
    struct BlobView;

    impl BlobView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        /// Counted from the top, like the layers in it.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            !self.ivars().name.borrow().is_empty()
        }
        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().name.borrow()))
        }
        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXButton"))
        }
        #[unsafe(method(accessibilityPerformPress))]
        fn perform_press(&self) -> bool {
            self.ivars().press.borrow().as_ref().map(|f| f()).is_some()
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            if self.ivars().pull.borrow().is_some() {
                self.ivars().down.set(Some(p));
                return;
            }
            self.clicked(p);
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _e: &NSEvent) {
            if let Some(p) = self.ivars().down.take() {
                self.clicked(p);
            }
        }
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            let Some(from) = self.ivars().down.get() else { return };
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            if (p.x - from.x).hypot(p.y - from.y) > 4.0 {
                self.ivars().down.set(None);
                if let Some(f) = self.ivars().pull.borrow().as_ref() {
                    f(self, e);
                }
            }
        }
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _e: &NSEvent) {
            if let Some(f) = self.ivars().enter.borrow().as_ref() {
                f();
            }
        }
    }

    // SAFETY: no additional requirements.
    unsafe impl NSObjectProtocol for BlobView {}
    // SAFETY: the signatures match the protocol.
    unsafe impl NSDraggingSource for BlobView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(&self, _s: &NSDraggingSession, _c: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _s: &NSDraggingSession, _p: NSPoint, o: NSDragOperation) {
            if let Some(f) = self.ivars().dropped.borrow().as_ref() {
                f(o != NSDragOperation::None);
            }
        }
    }
);

impl BlobView {
    fn clicked(&self, p: NSPoint) {
        if let Some(f) = self.ivars().click.borrow().as_ref() {
            f(p.x, p.y);
        }
    }
    fn new(m: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let state = ViewState {
            click: RefCell::new(None),
            enter: RefCell::new(None),
            pull: RefCell::new(None),
            dropped: RefCell::new(None),
            down: Cell::new(None),
            name: RefCell::default(),
            press: RefCell::new(None),
        };
        let this = Self::alloc(m).set_ivars(state);
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// Something pulled out of a shape: a file, and how it looks under the pointer.
pub struct Pull {
    pub path: String,
    pub image: Retained<NSImage>,
    pub size: (f64, f64),
}

/// A window at the edge with one shape in it, and a layer above the shape for what is written on it.
pub struct Stage {
    window: Retained<NSPanel>,
    view: Retained<BlobView>,
    /// As large as the stage can get; the window shows all of it or only the middle at the edge.
    holder: Retained<CALayer>,
    shape: Retained<CAShapeLayer>,
    /// The same form again: it keeps the light inside.
    mask: Retained<CAShapeLayer>,
    /// And once more, for shapes that keep their words inside.
    clip: RefCell<Option<Retained<CAShapeLayer>>>,
    light: std::rc::Rc<Lamp>,
    pub content: Retained<CALayer>,
    side: Side,
    size: (f64, f64),
    body: Cell<Body>,
    form: Form<PARTS>,
    reduce: Cell<bool>,
    scale: f64,
}

impl Stage {
    pub fn new(m: MainThreadMarker, side: Side, size: (f64, f64), body: Body, hue: Hue) -> Self {
        let rect = NSRect::new(NSPoint::ZERO, NSSize::new(size.0, size.1));
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(m),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            true,
        );
        // SAFETY: released by us, not by AppKit.
        unsafe { window.setReleasedWhenClosed(false) };
        // Above the menu bar, as the frame of the screen would be.
        window.setLevel(26);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setHidesOnDeactivate(false);
        window.setCanHide(false);
        window.setOpaque(false);
        window.setHasShadow(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        let view = BlobView::new(m, rect);
        let root = CALayer::new();
        root.setGeometryFlipped(true);
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        window.setContentView(Some(&view));
        let (holder, shape, content) = (CALayer::new(), CAShapeLayer::new(), CALayer::new());
        shape.setFillColor(Some(&NSColor::blackColor().CGColor()));
        root.addSublayer(&holder);
        holder.addSublayer(&shape);
        let root_side = match side {
            Side::Left => Root::Left,
            Side::Right => Root::Right,
            Side::Top => Root::Top,
        };
        // Dark, and just outside the edge the shape hangs on.
        let at = match side {
            Side::Left => (-20.0, size.1 / 2.0),
            Side::Right => (size.0 + 20.0, size.1 / 2.0),
            Side::Top => (size.0 / 2.0, -20.0),
        };
        let spec = Spec { hue, at, reach: (120.0, 120.0), rest: 0.0, full: 0.98, root: root_side };
        let light = std::rc::Rc::new(Lamp::new(size, spec));
        let (glow, mask) = (CALayer::new(), CAShapeLayer::new());
        glow.setFrame(rect);
        mask.setFrame(rect);
        // SAFETY: the mask belongs to no other layer.
        unsafe { glow.setMask(Some(&mask)) };
        holder.addSublayer(&glow);
        glow.addSublayer(&light.layer);
        holder.addSublayer(&content);
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = &view;
        // SAFETY: the owner answers mouseEntered: and lives as long as its own tracking area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                <NSTrackingArea as objc2::AnyThread>::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        let scale = objc2_app_kit::NSScreen::mainScreen(m).map_or(2.0, |s| s.backingScaleFactor());
        shape.setContentsScale(scale);
        let stage = Self {
            window,
            view,
            holder,
            shape,
            mask,
            clip: RefCell::new(None),
            light,
            content,
            side,
            size,
            body: Cell::new(body),
            form: Form::new(body.parts()),
            reduce: Cell::new(false),
            scale,
        };
        for l in [&stage.shape, &stage.mask] {
            l.setPath(Some(&stage.path(&body)));
        }
        stage
    }
    pub fn on_click(&self, f: impl Fn(f64, f64) + 'static) {
        *self.view.ivars().click.borrow_mut() = Some(Box::new(f));
    }
    /// Lets a file be pulled out of the shape, with a picture of it under the pointer. `dropped` says whether somebody
    /// took it.
    pub fn on_pull(&self, file: impl Fn() -> Option<Pull> + 'static, dropped: impl Fn(bool) + 'static) {
        *self.view.ivars().dropped.borrow_mut() = Some(Box::new(dropped));
        *self.view.ivars().pull.borrow_mut() = Some(Box::new(move |view, event| {
            let Some(p) = file() else { return };
            let url = NSURL::fileURLWithPath(&NSString::from_str(&p.path));
            let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*url);
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
            let at = view.convertPoint_fromView(event.locationInWindow(), None);
            let (w, h) = p.size;
            let frame = NSRect::new(NSPoint::new(at.x - w / 2.0, at.y - h / 2.0), NSSize::new(w, h));
            let image: &AnyObject = &p.image;
            // SAFETY: an NSImage is what the contents of a dragged picture can be.
            unsafe { item.setDraggingFrame_contents(frame, Some(image)) };
            let source: &ProtocolObject<dyn NSDraggingSource> = ProtocolObject::from_ref(view);
            view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&[item]), event, source);
        }));
    }
    /// Told once when the shape is taken hold of and moved with the button down. That is no click then.
    pub fn on_grab(&self, f: impl Fn() + 'static) {
        *self.view.ivars().pull.borrow_mut() = Some(Box::new(move |_, _| f()));
    }
    pub fn on_enter(&self, f: impl Fn() + 'static) {
        *self.view.ivars().enter.borrow_mut() = Some(Box::new(f));
    }
    /// Keeps what is written inside the form, so that nothing shows where the form has not come yet. Not for shapes
    /// with something beside them.
    pub fn clip(&self) {
        let l = CAShapeLayer::new();
        l.setFrame(self.shape.frame());
        l.setPath(Some(&self.path(&self.body.get())));
        // SAFETY: the mask is a fresh layer that belongs to no other one.
        unsafe { self.content.setMask(Some(&l)) };
        *self.clip.borrow_mut() = Some(l);
    }
    fn send(&self, spec: Spec) {
        if self.light.aim(spec) {
            let light = std::rc::Rc::downgrade(&self.light);
            follow(move || light.upgrade().is_some_and(|l| l.tick()));
        }
    }
    /// Lets the pointer through to what lies below.
    pub fn let_through(&self) {
        self.window.setIgnoresMouseEvents(true);
    }
    /// Names the shape for a screen reader.
    pub fn name(&self, text: &str) {
        *self.view.ivars().name.borrow_mut() = text.to_owned();
    }
    pub fn on_press(&self, f: impl Fn() + 'static) {
        *self.view.ivars().press.borrow_mut() = Some(Box::new(f));
    }
    /// Whether the pointer rests on the shape.
    pub fn touched(&self) -> bool {
        let (x, y) = self.pointer();
        let (along, away) = self.place(x, y);
        covers(&self.body.get(), along, away, 6.0)
    }
    /// A point of the stage on the screen, counted from its upper left.
    #[cfg(feature = "probe")]
    pub fn on_screen(&self, p: NSPoint) -> (f64, f64) {
        let (f, o) = (self.window.frame(), self.holder.frame().origin);
        let place =
            NSRect::new(NSPoint::new(f.origin.x + o.x + p.x, f.origin.y + f.size.height - o.y - p.y), NSSize::ZERO);
        let r = MainThreadMarker::new().map(|m| crate::displays::from_appkit(place, m));
        r.map_or((0.0, 0.0), |r| (r.x, r.y))
    }
    #[cfg(feature = "probe")]
    pub fn frame(&self, m: MainThreadMarker) -> Rect {
        crate::displays::from_appkit(self.window.frame(), m)
    }
    pub fn set_lit(&self, on: bool) {
        quietly(|| self.light.layer.setHidden(!on));
    }
    pub fn set_reduce(&self, on: bool) {
        self.reduce.set(on);
        self.light.set_reduce(on);
    }
    pub fn body(&self) -> Body {
        self.body.get()
    }

    /// From (along, away) to the layer's own points, counted from the upper left.
    pub fn point(&self, along: f64, away: f64) -> NSPoint {
        match self.side {
            Side::Right => NSPoint::new(self.size.0 - away, along),
            Side::Left => NSPoint::new(away, along),
            Side::Top => NSPoint::new(along, away),
        }
    }
    /// The way back, from a point of the whole stage.
    pub fn place(&self, x: f64, y: f64) -> (f64, f64) {
        match self.side {
            Side::Right => (y, self.size.0 - x),
            Side::Left => (y, x),
            Side::Top => (x, y),
        }
    }
    /// A rectangle whose nearer side is `away` from the edge.
    pub fn rect(&self, along: f64, away: f64, length: f64, depth: f64) -> NSRect {
        let (a, b) = (self.point(along, away), self.point(along + length, away + depth));
        NSRect::new(NSPoint::new(a.x.min(b.x), a.y.min(b.y)), NSSize::new((a.x - b.x).abs(), (a.y - b.y).abs()))
    }

    /// Puts the window where `screen` ends. `shown` is the part of the stage around its middle that is needed; the
    /// rest would only lie over other windows.
    pub fn arrange(&self, m: MainThreadMarker, screen: &Rect, middle: f64, shown: (f64, f64)) {
        let half = if self.side == Side::Top { self.size.0 } else { self.size.1 } / 2.0;
        self.arrange_at(m, screen, middle, shown, half);
    }
    /// The same with another point of the stage than its middle, `along` the edge, in the middle of the window.
    pub fn arrange_at(&self, m: MainThreadMarker, screen: &Rect, middle: f64, shown: (f64, f64), along: f64) {
        let (w, h) = shown;
        let (x, y) = match self.side {
            Side::Right => (screen.x + screen.w - w, middle - h / 2.0),
            Side::Left => (screen.x, middle - h / 2.0),
            Side::Top => (middle - w / 2.0, screen.y),
        };
        let frame = crate::displays::to_appkit(&Rect::new(x, y, w, h), m);
        let (dx, dy) = match self.side {
            Side::Right => (w - self.size.0, h / 2.0 - along),
            Side::Left => (0.0, h / 2.0 - along),
            Side::Top => (w / 2.0 - along, 0.0),
        };
        quietly(|| {
            let size = NSSize::new(self.size.0, self.size.1);
            self.holder.setFrame(NSRect::new(NSPoint::new(dx, dy), size));
            self.shape.setFrame(NSRect::new(NSPoint::ZERO, size));
            self.content.setFrame(NSRect::new(NSPoint::ZERO, size));
            if let Some(c) = self.clip.borrow().as_ref() {
                c.setFrame(NSRect::new(NSPoint::ZERO, size));
            }
            self.window.setFrame_display(frame, true);
        });
    }
    pub fn order(&self, front: bool) {
        if front {
            self.window.orderFrontRegardless();
        } else {
            self.window.orderOut(None);
        }
    }
    pub fn is_visible(&self) -> bool {
        self.window.isVisible()
    }
    pub fn slow(&self, speed: f32) {
        pace(&self.holder, speed);
    }
    pub fn number(&self) -> isize {
        self.window.windowNumber()
    }
    /// The pointer in points of the whole stage, wherever on the screen it is.
    pub fn pointer(&self) -> (f64, f64) {
        let (p, f) = (NSEvent::mouseLocation(), self.window.frame());
        let origin = self.holder.frame().origin;
        (p.x - f.origin.x - origin.x, f.origin.y + f.size.height - p.y - origin.y)
    }
    /// From a point in the window, as clicks tell it.
    pub fn inside(&self, x: f64, y: f64) -> (f64, f64) {
        let o = self.holder.frame().origin;
        (x - o.x, y - o.y)
    }

    fn path(&self, b: &Body) -> Outline {
        draw(b, |along, away| self.point(along, away))
    }

    /// Bends the shape into another, starting from what is on the screen this moment, also in the middle of a move.
    pub fn bend(&self, to: Body, how: Motion) {
        self.body.set(to);
        let (mut x, mut v) = self.form.now(&self.shape);
        if x[5] < 0.5 && to.arm.reach > 0.0 {
            // An arm that is out of sight first goes, unseen, to where it will come out.
            (x[3], x[4], v[3], v[4]) = (to.arm.at, to.arm.thick * 0.45, 0.0, 0.0);
        }
        let springs = match how {
            Motion::Spring(stiff, damp) if !self.reduce.get() => Some([(stiff, damp); PARTS]),
            Motion::Spring(..) => None,
        };
        let clip = self.clip.borrow();
        let mut layers = vec![&*self.shape, &*self.mask];
        layers.extend(clip.as_deref());
        self.form.go(&layers, (x, v), to.parts(), springs, |p| self.path(&Body::of(p)));
    }

    /// Sends the light in the shape to where the shape is going. `rest` is how bright it stays there, on the ladder; on
    /// the way it is brighter, and all of it is drawn out along the way.
    pub fn shine(&self, along: f64, away: f64, rest: f64, reach: (f64, f64)) {
        let p = self.point(along, away);
        self.send(Spec { at: (p.x, p.y), reach, rest, ..self.light.spec() });
    }

    // ---- what is written on the shape

    pub fn text(
        &self,
        s: &str,
        size: f64,
        weight: Weight,
        alpha: f64,
        frame: NSRect,
        align: Align,
    ) -> Retained<CATextLayer> {
        let l = CATextLayer::new();
        // SAFETY: a string is what the layer takes; the weights and alignments are constants of the frameworks.
        unsafe {
            l.setString(Some(&NSString::from_str(s)));
            let weight: NSFontWeight = match weight {
                Weight::Regular => NSFontWeightRegular,
                Weight::Medium => NSFontWeightMedium,
                Weight::Bold => NSFontWeightSemibold,
            };
            let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, weight);
            let font: &AnyObject = &font;
            let _: () = msg_send![&*l, setFont: font];
            l.setAlignmentMode(match align {
                Align::Left => kCAAlignmentLeft,
                Align::Center => kCAAlignmentCenter,
                Align::Right => kCAAlignmentRight,
            });
            l.setTruncationMode(kCATruncationEnd);
        }
        l.setFontSize(size);
        l.setForegroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, alpha).CGColor()));
        l.setContentsScale(self.scale);
        l.setFrame(frame);
        l
    }
    /// A symbol of the system in white.
    pub fn symbol(&self, name: &str, size: f64, center: NSPoint) -> Retained<CALayer> {
        let l = CALayer::new();
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None);
        // SAFETY: a constant of the framework.
        let weight = unsafe { NSFontWeightMedium };
        let look = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight)
            .configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationWithHierarchicalColor(
                &NSColor::whiteColor(),
            ));
        if let Some(i) = image.and_then(|i| i.imageWithSymbolConfiguration(&look)) {
            self.picture(&l, &i);
            let s = i.size();
            l.setFrame(centered(center, s.width, s.height));
        }
        l
    }
    /// One of our pixel icons.
    pub fn icon(&self, name: &str, size: f64, center: NSPoint) -> Retained<CALayer> {
        crate::pix::icon(name, size, center, self.scale)
    }
    /// Figures in dots, like the large ones on the pages.
    pub fn dots(&self, text: &str, height: f64, at: NSPoint) -> Retained<CALayer> {
        crate::pix::dots(text, height, at, self.scale)
    }
    pub fn picture(&self, l: &CALayer, image: &NSImage) {
        let contents = image.layerContentsForContentsScale(self.scale);
        // SAFETY: made by the image for exactly this use.
        unsafe { l.setContents(Some(&contents)) };
        l.setContentsScale(self.scale);
    }
    pub fn arc(&self, center: NSPoint, radius: f64, width: f64, color: &NSColor) -> Retained<CAShapeLayer> {
        use std::f64::consts::PI;
        let (path, l) = (CGMutablePath::new(), CAShapeLayer::new());
        let r = radius + width;
        // SAFETY: a live path and no transform. Growing angles go clockwise on a layer that counts from the top.
        unsafe {
            CGMutablePath::add_arc(Some(&path), std::ptr::null(), r, r, radius, -PI / 2.0, 1.5 * PI, false);
        }
        l.setFrame(centered(center, 2.0 * r, 2.0 * r));
        l.setPath(Some(&path));
        l.setFillColor(None);
        l.setStrokeColor(Some(&color.CGColor()));
        l.setLineWidth(width);
        // SAFETY: a constant of the framework.
        l.setLineCap(unsafe { objc2_quartz_core::kCALineCapRound });
        l.setContentsScale(self.scale);
        l
    }
    pub fn plate(&self, frame: NSRect, radius: f64, alpha: f64) -> Retained<CALayer> {
        let l = CALayer::new();
        l.setFrame(frame);
        l.setCornerRadius(radius);
        l.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, alpha).CGColor()));
        l
    }

    /// Lets a layer arrive a little later than the shape: fading in while it slides or grows into place.
    pub fn arrive(&self, l: &CALayer, delay: f64, from_scale: f64) {
        if self.reduce.get() {
            return;
        }
        if from_scale < 1.0 {
            animate(l, "transform.scale", from_scale, 1.0, LIVELY, delay);
        }
        ease(l, "opacity", 0.0, 1.0, 0.2, delay);
    }
    pub fn leave(&self, l: &CALayer, seconds: f64, to_scale: f64) {
        // SAFETY: only read, and at once.
        let shown = unsafe { l.presentationLayer() }.map_or(1.0, |p| f64::from(p.opacity()));
        quietly(|| l.setOpacity(0.0));
        if self.reduce.get() {
            return;
        }
        if to_scale < 1.0 {
            ease(l, "transform.scale", 1.0, to_scale, seconds, 0.0);
        }
        ease(l, "opacity", shown, 0.0, seconds, 0.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub fn centered(c: NSPoint, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(c.x - w / 2.0, c.y - h / 2.0), NSSize::new(w, h))
}

/// Another speed for all that moves in a layer. Its own clock goes on from where it is, so nothing jumps.
pub fn pace(l: &CALayer, speed: f32) {
    let now = l.convertTime_fromLayer(CACurrentMediaTime(), None);
    l.setSpeed(speed);
    l.setTimeOffset(now);
    l.setBeginTime(CACurrentMediaTime());
}

/// Changes layers without the little fades Core Animation adds by itself.
pub fn quietly(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

fn spring(key: &str, stiff: f64, damp: f64) -> Retained<CASpringAnimation> {
    let a = CASpringAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    a.setMass(1.0);
    a.setStiffness(stiff);
    a.setDamping(damp);
    a.setDuration(a.settlingDuration());
    a
}
fn late(l: &CALayer, a: &CABasicAnimation, delay: f64) {
    if delay > 0.0 {
        // In the time of the layer, which may be running slower.
        a.setBeginTime(l.convertTime_fromLayer(CACurrentMediaTime(), None) + delay);
        // SAFETY: a constant of the framework.
        a.setFillMode(unsafe { kCAFillModeBackwards });
    }
}
/// A number of a layer on a spring. The layer itself already has the new value.
pub fn animate(l: &CALayer, key: &str, from: f64, to: f64, how: Motion, delay: f64) {
    let Motion::Spring(stiff, damp) = how;
    let a = spring(key, stiff, damp);
    late(l, &a, delay);
    run(l, key, &a, from, to);
}
pub fn ease(l: &CALayer, key: &str, from: f64, to: f64, seconds: f64, delay: f64) {
    let a = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    a.setDuration(seconds);
    a.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(0.2, 0.7, 0.2, 1.0)));
    late(l, &a, delay);
    run(l, key, &a, from, to);
}
/// Lets a layer of a view grow or shrink around a point of it. The layer itself stays as it is; afterwards it is whole.
pub fn swell(l: &CALayer, from: f64, to: f64, at: NSPoint, how: Motion) {
    // Layers of views hang on their lower left corner, so the way of that corner makes up for it.
    animate(l, "transform.scale.x", from, to, how, 0.0);
    animate(l, "transform.scale.y", from, to, how, 0.0);
    animate(l, "transform.translation.x", (1.0 - from) * at.x, (1.0 - to) * at.x, how, 0.0);
    animate(l, "transform.translation.y", (1.0 - from) * at.y, (1.0 - to) * at.y, how, 0.0);
}

/// Lets a layer of a view come from beside its place, or go there. The layer itself stays where it is.
pub fn ride(l: &CALayer, from: NSPoint, to: NSPoint, how: Motion) {
    animate(l, "transform.translation.x", from.x, to.x, how, 0.0);
    animate(l, "transform.translation.y", from.y, to.y, how, 0.0);
}

pub fn opacity(l: &CALayer) -> f64 {
    // SAFETY: only read, and at once.
    unsafe { l.presentationLayer() }.map_or_else(|| l.opacity(), |p| p.opacity()).into()
}
/// Fades a layer out for `seconds` and keeps it so for a while longer, without changing the layer itself.
pub fn vanish(l: &CALayer, seconds: f64, hold: f64) {
    let shown = opacity(l);
    l.removeAllAnimations();
    let a = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    let number = |v: f64| -> Retained<AnyObject> { NSNumber::new_f64(v).into() };
    let all = seconds + hold;
    // SAFETY: numbers are what this key takes.
    unsafe { a.setValues(Some(&NSArray::from_retained_slice(&[shown, 0.0, 0.0].map(number)))) };
    a.setKeyTimes(Some(&NSArray::from_retained_slice(&[0.0, seconds / all, 1.0].map(NSNumber::new_f64))));
    a.setDuration(all);
    l.addAnimation_forKey(&a, Some(&NSString::from_str("opacity")));
}
fn run(l: &CALayer, key: &str, a: &CABasicAnimation, from: f64, to: f64) {
    let (from, to) = (NSNumber::new_f64(from), NSNumber::new_f64(to));
    // SAFETY: numbers are what these keys take.
    unsafe {
        a.setFromValue(Some(&from));
        a.setToValue(Some(&to));
    }
    l.addAnimation_forKey(a, Some(&NSString::from_str(key)));
}

/// Rounds a layer with the same curve as the outlines here.
pub fn smooth_corners(l: &CALayer, radius: f64) {
    l.setCornerRadius(radius);
    // SAFETY: a constant of the framework.
    l.setCornerCurve(unsafe { kCACornerCurveContinuous });
}

/// Calls `f` many times a second on the main thread until it says no. Only while something is out.
pub fn follow(f: impl Fn() -> bool + 'static) {
    every(1.0 / 60.0, f);
}
/// The same with a pace of its own, for what only looks where the pointer is.
pub fn every(seconds: f64, f: impl Fn() -> bool + 'static) {
    let block = RcBlock::new(move |t: std::ptr::NonNull<NSTimer>| {
        if !f() {
            // SAFETY: the timer that is calling.
            unsafe { t.as_ref() }.invalidate();
        }
    });
    // SAFETY: the block runs on this, the main, thread.
    unsafe {
        let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, true, &block);
        objc2_foundation::NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(reach: f64, at: f64) -> Body {
        Body { from: 100.0, to: 300.0, depth: 58.0, arm: Arm { at, thick: 74.0, reach } }
    }
    fn end(s: Step) -> [f64; 2] {
        match s {
            Step::Move(p) | Step::Line(p) | Step::Curve(_, _, p) => p,
        }
    }
    #[test]
    fn a_spring_arrives_and_keeps_its_speed() {
        let (x, v) = swing((300.0, 25.0), 0.0, 3.0, 40.0, 10.0);
        assert!((x - 3.0).abs() < 1e-9 && (v - 40.0).abs() < 1e-9);
        // The speed is the change of the place.
        let (a, _) = swing((300.0, 25.0), 0.1, 3.0, 40.0, 10.0);
        let (b, v) = swing((300.0, 25.0), 0.1001, 3.0, 40.0, 10.0);
        assert!(((b - a) / 0.0001 - v).abs() < 0.5);
        let (x, v) = swing((300.0, 25.0), 1.2, 3.0, 40.0, 10.0);
        assert!((x - 10.0).abs() < 0.01 && v.abs() < 0.1);
    }
    #[test]
    fn no_step_of_a_move_jumps() {
        // An arm that comes out beside the end of the body takes the corner along little by little.
        let mut last: Option<Vec<[f64; 2]>> = None;
        for i in 0..=340 {
            let points: Vec<_> = outline(&body(f64::from(i) * 0.5, 130.0)).into_iter().map(end).collect();
            if let Some(l) = last {
                for (a, b) in l.iter().zip(&points) {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 2.5, "at {i}: {a:?} {b:?}");
                }
            }
            last = Some(points);
        }
    }
    #[test]
    fn every_form_has_the_same_steps() {
        let kinds = |b: &Body| outline(b).map(|s| std::mem::discriminant(&s));
        let nub = Body { from: 180.0, to: 220.0, depth: 9.0, arm: Arm { at: 200.0, thick: 20.0, reach: 0.0 } };
        for b in [body(0.0, 200.0), body(168.0, 200.0), body(168.0, 120.0), body(168.0, 285.0), nub] {
            assert_eq!(kinds(&b), kinds(&nub));
            // Nothing leaves the edge backwards, nothing turns into nonsense.
            assert!(outline(&b).iter().all(|s| {
                let p = end(*s);
                p[1] >= 0.0 && p.iter().all(|v| v.is_finite())
            }));
        }
    }
    #[test]
    fn an_arm_at_the_end_takes_the_corner_along() {
        // In the middle there is a hollow on both sides, at the top one straight line.
        let mid = outline(&body(168.0, 200.0));
        assert_eq!((end(mid[2]), end(mid[4])), ([100.0, 38.0], [143.0, 58.0]));
        let top = outline(&body(168.0, 120.0));
        assert_eq!((end(top[2]), end(top[5]), end(top[7])[1]), ([100.0, 58.0], [100.0, 58.0], 226.0));
    }
    #[test]
    fn corners_have_the_curve_of_the_system_where_there_is_room() {
        let step = |x: f64, y: f64| [x, y];
        let long = [
            Step::Move(step(0.0, 0.0)),
            Step::Line(step(0.0, 80.0)),
            Step::Curve([0.0, 91.0], [9.0, 100.0], [20.0, 100.0]),
            Step::Line(step(100.0, 100.0)),
        ];
        let soft = soften(&long, 0.0);
        assert_eq!(soft.len(), 6);
        // It begins and ends further out, runs along the side there, and is no circle: flatter at both ends.
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        assert!(near(end(soft[1]), [0.0, 69.427]) && near(end(soft[4]), [30.573, 100.0]));
        let Step::Curve(a, b, _) = soft[2] else { panic!() };
        assert!(a[0] == 0.0 && b[0] == 0.0);
        // The middle of the corner stays where the circle has it, to a fraction of a point.
        let circle = 20.0 - 20.0 / 2.0_f64.sqrt();
        let (p, q) = (end(soft[2]), end(soft[3]));
        let Step::Curve(a, b, _) = soft[3] else { panic!() };
        let x = (p[0] + 3.0 * a[0] + 3.0 * b[0] + q[0]) / 8.0;
        assert!((x - circle).abs() < 0.4, "{x} {circle}");
        // Without a straight piece it is a quarter of a circle.
        let tight = soften(&[Step::Move([0.0, 0.0]), Step::Curve([0.0, 11.0], [9.0, 20.0], [20.0, 20.0])], 0.0);
        let Step::Curve(a, b, e) = tight[2] else { panic!() };
        let s = [end(tight[1]), a, b, e];
        for t in [0.2, 0.5, 0.8] {
            let u: f64 = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let [x, y] = [0, 1].map(|j| (0..4).map(|i| w[i] * s[i][j]).sum::<f64>());
            assert!(((x - 20.0).hypot(y) - 20.0).abs() < 0.02, "{t}");
        }
    }
    #[test]
    fn a_hidden_arm_leaves_the_side_straight() {
        for at in [120.0, 200.0, 285.0] {
            assert!(outline(&body(0.0, at))[4..=12].iter().all(|s| end(*s)[1] == 58.0));
        }
    }
    #[test]
    fn the_pointer_is_on_body_or_arm() {
        let b = body(168.0, 200.0);
        assert!(covers(&b, 110.0, 30.0, 0.0) && covers(&b, 200.0, 200.0, 0.0));
        assert!(!covers(&b, 110.0, 200.0, 0.0) && !covers(&b, 400.0, 10.0, 0.0));
        assert!(covers(&b, 305.0, 30.0, 8.0));
    }
}
