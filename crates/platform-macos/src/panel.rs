//! The Slide Over surface: an NSPanel that can take the keyboard without activating our app, so the app the user was
//! working in stays frontmost. Movement is native Core Animation; the webview draws no frames for it.
//!
//! All functions must run on the main thread; the `MainThreadMarker` parameter enforces it.

use crate::blob::{self, Form};
use crate::displays::{from_appkit, to_appkit};
use crate::drip::{Glow, Skin, Way};
use crate::flow::{self, Source};
use crate::light::{Lamp, Root, Spec};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSClickGestureRecognizer, NSColor, NSEvent, NSEventMask, NSEventType, NSFloatingWindowLevel, NSGestureRecognizer,
    NSPanel, NSResponder, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, CAMediaTimingFunction, CAShapeLayer, CATransaction};
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PanelEvent {
    /// Another window took the keyboard, for example after a click outside.
    LostFocus,
    /// The user moved or resized the panel. Arrives many times during a drag.
    Moved(Rect),
    /// The pointer touched the thin strip at this edge of the screen.
    EdgeTouched(Edge),
    /// The same in the upper corner and at the middle of the upper edge.
    CornerTouched,
    TopTouched,
}

/// Outline of the panel. The window itself stays a rectangle; its layer is cut to this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Card,
    Circle,
    /// A quarter of a disc whose centre is the upper corner of the screen at this edge.
    Quarter(Edge),
    /// Grows out of the screen edge, like a bulge in its frame.
    Bulge(Edge),
    /// A whole panel that hangs on the edge at the side.
    Sheet(Edge),
    /// A panel that hangs on the upper edge.
    Hang,
    /// A card that stands on the Dock.
    Rise,
}

/// Where a panel flows out of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum From {
    Edge(Edge),
    Air,
    /// A tile that unfolds, and the upper edge of the Dock it lies in.
    Tile(Rect, f64),
}

type Listener = std::rc::Rc<dyn Fn(PanelEvent)>;

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Panel,
    Edge(Edge),
    Corner,
}

struct WatcherState {
    listener: Listener,
    zone: Zone,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class adds no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WatcherState]
    struct Watcher;

    // SAFETY: no additional requirements.
    unsafe impl NSObjectProtocol for Watcher {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSWindowDelegate for Watcher {
        #[unsafe(method(windowDidResignKey:))]
        fn did_resign_key(&self, _n: &NSNotification) {
            if !LEAVING.get() {
                (self.ivars().listener)(PanelEvent::LostFocus);
            }
        }
        #[unsafe(method(windowDidMove:))]
        fn did_move(&self, _n: &NSNotification) {
            // Our own show and hide animations move the window too; only a drag by the user counts.
            if DRAGGING.with(Cell::get) {
                if let Some(f) = frame(self.mtm()) {
                    (self.ivars().listener)(PanelEvent::Moved(f));
                }
            }
        }
        #[unsafe(method(windowWillResize:toSize:))]
        fn will_resize(&self, _window: &NSWindow, mut size: NSSize) -> NSSize {
            if self.ivars().zone == Zone::Panel {
                if let Some((min,max)) = WIDTH_RANGE.get() {
                    size.width = size.width.clamp(min,max);
                }
            }
            size
        }
        /// A card follows a resize by itself; the outline of what hangs on the frame is drawn anew.
        #[unsafe(method(windowDidResize:))]
        fn did_resize(&self, _n: &NSNotification) {
            let Some(w) = window().filter(|w| w.inLiveResize()) else { return };
            let shape = CUT.with_borrow(|c| c.as_ref().map(|c| c.shape));
            if let (Some(shape @ Shape::Sheet(_)), Some(content)) = (shape, w.contentView()) {
                cut(&content, shape, w.frame().size);
            }
        }
        #[unsafe(method(windowDidEndLiveResize:))]
        fn did_end_resize(&self, _n: &NSNotification) {
            if let Some(f) = frame(self.mtm()) {
                (self.ivars().listener)(PanelEvent::Moved(f));
            }
        }
    }

    impl Watcher {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _r: &NSGestureRecognizer) {
            let w = self.ivars();
            match w.zone {
                Zone::Edge(e) => (w.listener)(PanelEvent::EdgeTouched(e)),
                Zone::Corner => (w.listener)(PanelEvent::CornerTouched),
                Zone::Panel => {}
            }
        }
    }
);

impl Watcher {
    fn new(mtm: MainThreadMarker, listener: Listener, zone: Zone) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WatcherState { listener, zone });
        // SAFETY: NSObject's plain initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: only the two key-window queries are overridden; the class adds no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct KeyablePanel;

    impl KeyablePanel {
        // A borderless window refuses the keyboard unless it says otherwise.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }
    }
);

struct Panel {
    window: Retained<KeyablePanel>,
    content: Retained<NSView>,
    _watcher: Retained<Watcher>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static STRIP: ZoneSlot = const { RefCell::new(Vec::new()) };
    static CORNER: ZoneSlot = const { RefCell::new(Vec::new()) };
    static PREVIEW: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
    /// Raised by every show and hide, so an older animation's completion does nothing.
    static CUT: RefCell<Option<Cut>> = const { RefCell::new(None) };
    /// On its way back into the edge, still to be seen.
    static SPEED: Cell<f64> = const { Cell::new(1.0) };
    static LOOK: Cell<Look> = const { Cell::new(Look { ground: [0.0; 3], glow: None }) };
    static LEAVING: Cell<bool> = const { Cell::new(false) };
    static TURN: Cell<u64> = const { Cell::new(0) };
    static WIDTH_RANGE: Cell<Option<(f64,f64)>> = const { Cell::new(None) };
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    /// Listens to the pointer while the panel hangs on it.
    static CARRY: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

fn window() -> Option<Retained<KeyablePanel>> {
    PANEL.with_borrow(|p| p.as_ref().map(|p| p.window.clone()))
}

fn next_turn() -> u64 {
    drop_monitor();
    DRAGGING.with(|d| d.set(false));
    TURN.with(|t| {
        t.set(t.get() + 1);
        t.get()
    })
}

/// Moves an existing webview into the panel. The view keeps working; only its window changes.
///
/// # Safety
/// `view` must point to a live `NSView`.
pub unsafe fn install(mtm: MainThreadMarker, view: *mut std::ffi::c_void, min: (f64, f64), listener: Listener) -> bool {
    // SAFETY: guaranteed by the caller.
    let Some(view) = (unsafe { Retained::retain(view.cast::<NSView>()) }) else { return false };
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(384.0, 600.0));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel | NSWindowStyleMask::Resizable;
    // SAFETY: the designated initialiser with plain values.
    let panel: Retained<KeyablePanel> = unsafe {
        msg_send![KeyablePanel::alloc(mtm), initWithContentRect: rect, styleMask: style,
            backing: NSBackingStoreType::Buffered, defer: true]
    };
    // SAFETY: we hold the only strong reference, so AppKit must not release it on close.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setLevel(NSFloatingWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setCanHide(false);
    panel.setHidesOnDeactivate(false);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setMinSize(NSSize::new(min.0.min(40.0), min.1.min(120.0)));
    let watcher = Watcher::new(mtm, listener, Zone::Panel);
    panel.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
    if let Some(content) = panel.contentView() {
        content.setWantsLayer(true);
        if let Some(layer) = content.layer() {
            blob::smooth_corners(&layer, flow::RADIUS);
            layer.setMasksToBounds(true);
        }
        view.removeFromSuperview();
        view.setFrame(content.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&view);
    }
    PANEL.with_borrow_mut(|p| *p = Some(Panel { window: panel, content: view, _watcher: watcher }));
    true
}

fn shift(bounds: &mut [f64; 5], old: NSPoint, new: NSPoint) {
    for i in [0, 2] {
        bounds[i] += old.x - new.x;
        bounds[i + 1] += old.y - new.y;
    }
}
#[test]
fn ring_keeps_its_place_and_radius() {
    let mut bounds = flow::whole(Shape::Circle, NSSize::new(300., 300.));
    shift(&mut bounds, NSPoint::new(620., 200.), NSPoint::new(500., 40.));
    assert_eq!(bounds, [120., 160., 420., 460., 150.]);
}
/// The outline of the panel and how it is changing.
struct Cut {
    /// The light in the drop, behind the page.
    lamp: Option<Lamp>,
    form: Form<5>,
    mask: Retained<CAShapeLayer>,
    shape: Shape,
    size: NSSize,
    from: Source,
}

/// Cuts the panel to a shape, at rest.
fn cut(content: &NSView, shape: Shape, size: NSSize) {
    let Some(layer) = content.layer() else { return };
    let from = match shape {
        Shape::Quarter(e) | Shape::Bulge(e) | Shape::Sheet(e) => Source::Edge(e),
        _ => Source::Air,
    };
    CUT.with_borrow_mut(|c| {
        if let Some(c) = c {
            c.dark()
        }
    });
    let c = Cut::new(&layer, shape, size, from);
    c.form.go(&[&c.mask], ([0.0; 5], [0.0; 5]), flow::whole(shape, size), None, |m| flow::outline(shape, size, m));
    c.rest(&layer);
    CUT.set(Some(c));
}

impl Cut {
    fn new(layer: &CALayer, shape: Shape, size: NSSize, from: Source) -> Self {
        let mask = CAShapeLayer::new();
        mask.setFrame(NSRect::new(NSPoint::ZERO, size));
        // SAFETY: the mask is a fresh layer that belongs to no other one.
        unsafe { layer.setMask(Some(&mask)) };
        layer.setCornerRadius(0.0);
        Self { lamp: None, form: Form::new(flow::seed(shape, size, from)), mask, shape, size, from }
    }
    /// Lights the drop of something that hangs on a side. The light comes from there when it opens.
    fn light(&mut self, layer: &CALayer, opening: bool) {
        let Some(g) = LOOK.with(Cell::get).glow else { return };
        let (w, h) = (self.size.width, self.size.height);
        let (root, start) = match self.shape {
            Shape::Sheet(Edge::Left) => (Root::Left, (-30.0, h / 2.0)),
            Shape::Sheet(Edge::Right) => (Root::Right, (w + 30.0, h / 2.0)),
            Shape::Hang => (Root::Top, (w / 2.0, -30.0)),
            _ => return,
        };
        let home = Spec {
            hue: g.hue,
            at: (w * g.at.0, h * g.at.1),
            reach: (w * g.reach.0, h * g.reach.1),
            rest: g.rest,
            full: 0.9,
            root,
        };
        let edge = Spec { at: start, reach: (120.0, 110.0), rest: 0.5, ..home };
        let lamp = self.lamp.take().unwrap_or_else(|| {
            let lamp = Lamp::new((w, h), if opening { edge } else { home });
            blob::quietly(|| layer.insertSublayer_atIndex(&lamp.layer, 0));
            lamp
        });
        lamp.aim(if opening { home } else { edge });
        self.lamp = Some(lamp);
    }
    fn dark(&mut self) {
        if let Some(l) = self.lamp.take() {
            blob::quietly(|| l.layer.removeFromSuperlayer());
        }
    }
    /// A card can be resized by hand; a round corner follows that by itself, a mask would not.
    fn rest(&self, layer: &CALayer) {
        if self.shape == Shape::Card {
            // SAFETY: only takes the mask away.
            unsafe { layer.setMask(None) };
            blob::smooth_corners(layer, flow::RADIUS);
        }
    }
    fn send(&self, opening: bool) -> f64 {
        let (shape, size) = (self.shape, self.size);
        let to = if opening { flow::whole(shape, size) } else { flow::seed(shape, size, self.from) };
        let springs = flow::springs(shape, self.from, opening);
        let now = self.form.now(&self.mask);
        self.form.go(&[&self.mask], now, to, Some(springs), |m| flow::outline(shape, size, m))
    }
}

/// Also while it is still on its way as a drop.
pub fn is_visible(_mtm: MainThreadMarker) -> bool {
    crate::drip::coming(KEY) || window().is_some_and(|w| w.isVisible())
}
pub fn closing(_: MainThreadMarker) -> bool {
    LEAVING.get()
}
/// Everything the panel does by itself so many times slower, to look at a movement.
#[cfg(feature = "probe")]
pub fn slow(_: MainThreadMarker, speed: f64) {
    SPEED.with(|s| s.set(speed));
    if let Some(l) = window().and_then(|w| w.contentView()).and_then(|v| v.layer()) {
        blob::pace(&l, speed as f32);
    }
}
/// Whether the system shows itself dark.
pub fn is_dark(mtm: MainThreadMarker) -> bool {
    // SAFETY: both answer to these since macOS 10.14, and the name is a string.
    unsafe {
        let look: Option<Retained<AnyObject>> = msg_send![&*NSApplication::sharedApplication(mtm), effectiveAppearance];
        let name: Option<Retained<NSString>> = look.and_then(|l| msg_send![&*l, name]);
        name.is_some_and(|n| n.to_string().contains("Dark"))
    }
}
pub fn main_thread() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}
/// Whether the pointer is on the panel or within `margin` points of it.
pub fn near_pointer(_mtm: MainThreadMarker, margin: f64) -> bool {
    let p = NSEvent::mouseLocation();
    window().is_some_and(|w| {
        let f = w.frame();
        (f.origin.x - margin..=f.origin.x + f.size.width + margin).contains(&p.x)
            && (f.origin.y - margin..=f.origin.y + f.size.height + margin).contains(&p.y)
    })
}
pub fn has_keyboard(_mtm: MainThreadMarker) -> bool {
    window().is_some_and(|w| w.isKeyWindow())
}
pub fn frame(mtm: MainThreadMarker) -> Option<Rect> {
    window().map(|w| from_appkit(w.frame(), mtm))
}

pub fn width_range(_: MainThreadMarker, range: Option<(f64, f64)>) {
    WIDTH_RANGE.set(range);
}

pub fn resize(m: MainThreadMarker, edge: Option<Edge>, width: f64, area: Rect) {
    let Some(w) = window().filter(|w| w.isVisible()) else { return };
    let mut r = from_appkit(w.frame(), m);
    let width = width.min(area.w);
    if edge == Some(Edge::Right) {
        r.x += r.w - width;
    } else if edge.is_none() {
        r.x = r.x.clamp(area.x, area.x + (area.w - width));
    }
    r.w = width;
    w.setFrame_display(to_appkit(&r, m), true);
    if let (Some(e), Some(content)) = (edge, w.contentView()) {
        cut(&content, Shape::Sheet(e), w.frame().size);
    }
}

pub(crate) fn reduced(app_setting: bool) -> bool {
    app_setting || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

pub(crate) fn animate(w: &NSWindow, to: NSRect, alpha: f64, seconds: f64, curve: [f32; 4], done: impl Fn() + 'static) {
    let changes = RcBlock::new({
        let w: Retained<NSWindow> = w.into();
        move |ctx: std::ptr::NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes the live current context for the duration of this block.
            let ctx = unsafe { ctx.as_ref() };
            ctx.setDuration(seconds);
            ctx.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
                curve[0], curve[1], curve[2], curve[3],
            )));
            let a = w.animator();
            a.setFrame_display(to, true);
            a.setAlphaValue(alpha);
        }
    });
    let done = RcBlock::new(done);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
}

/// How the panel looks before the page on it can be seen: the colour of the drop and the light in it, if it has one, at
/// the place where the page has its own.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub ground: [f64; 3],
    pub glow: Option<Glow>,
}

/// `from` is where it flows out of. Goes on from the present form when it is just going away.
pub fn show(
    mtm: MainThreadMarker,
    target: Rect,
    from: From,
    take_keyboard: bool,
    reduce: bool,
    shape: Shape,
    look: Look,
) {
    LOOK.with(|l| l.set(look));
    let ground = look.ground;
    // What stands free falls off the edge as a drop, and shows itself in it.
    let up = window().is_some_and(|w| w.isVisible());
    let falls = matches!(shape, Shape::Circle | Shape::Card) && !reduced(reduce);
    let turns = crate::drip::on_its_way(KEY) == Some(target);
    if let Some(way) = way(mtm, target, shape).filter(|_| falls && (!up || turns)) {
        next_turn();
        let size = NSSize::new(target.w, target.h);
        crate::drip::come(
            mtm,
            way,
            skin(),
            reduce,
            move || put(mtm, target, from, take_keyboard, reduce, shape, ground, true),
            move || {
                if let Some(w) = window() {
                    if let Some(frame) = w.contentView() {
                        cut(&frame, shape, size);
                    }
                    w.invalidateShadow();
                }
            },
        );
        return;
    }
    crate::drip::stop(KEY);
    put(mtm, target, from, take_keyboard, reduce, shape, ground, false);
}

/// The panel, as `drip` knows it.
const KEY: isize = 1;
fn skin() -> Option<Skin> {
    PANEL.with_borrow(|p| {
        let p = p.as_ref()?;
        let window: Retained<NSWindow> = Retained::into_super(Retained::into_super(p.window.clone()));
        Some(Skin { root: window.contentView()?.layer()?, page: p.content.layer()?, inset: 0.0, back: None, window })
    })
}
/// The way between the nearest edge and a panel that stands free.
fn way(mtm: MainThreadMarker, target: Rect, shape: Shape) -> Option<Way> {
    let (x, y) = (target.x + target.w / 2.0, target.y + target.h / 2.0);
    let screen = NSScreen::screens(mtm)
        .iter()
        .map(|s| from_appkit(s.frame(), mtm))
        .find(|f| (f.x..f.x + f.w).contains(&x) && (f.y..f.y + f.h).contains(&y))?;
    let (side, at) = crate::drip::nearest(&screen, &target);
    let Look { ground, glow } = LOOK.with(Cell::get);
    let radius = if shape == Shape::Circle { target.w / 2.0 } else { flow::RADIUS };
    Some(Way { screen, side, at, window: target, radius, ground, glow, level: NSFloatingWindowLevel, key: KEY })
}

#[allow(clippy::too_many_arguments)]
fn put(
    mtm: MainThreadMarker,
    target: Rect,
    from: From,
    take_keyboard: bool,
    reduce: bool,
    shape: Shape,
    ground: [f64; 3],
    at_once: bool,
) {
    let Some((w, content)) = PANEL.with_borrow(|p| p.as_ref().map(|p| (p.window.clone(), p.content.clone()))) else {
        return;
    };
    let turn = next_turn();
    let to = to_appkit(&target, mtm);
    let reduce = reduced(reduce);
    let from = match from {
        From::Edge(e) => Source::Edge(e),
        From::Air => Source::Air,
        From::Tile(r, dock) => {
            // As wide as the tile below it, inside the window with its hollows, and hardly over the Dock yet.
            let (end, base) = (flow::END, target.y + target.h - dock);
            let from = (r.x - target.x).clamp(end, (target.w - end - 40.0).max(end));
            let to = (r.x + r.w - target.x).clamp(from + 40.0, (target.w - end).max(from + 40.0));
            Source::Spot([from, to, base, 1.0, 0.0])
        }
    };
    w.setLevel(match shape {
        // Hangs on the frame of the screen itself, over the menu bar.
        Shape::Hang => 26,
        // Beside a Dock that hides at the same side, which would come out over it. As the sign for the keys.
        Shape::Bulge(_) | Shape::Sheet(_) | Shape::Quarter(_) => 26,
        // Just above the Dock it stands on.
        Shape::Rise => 22,
        _ => NSFloatingWindowLevel,
    });
    let Some((frame, layer)) = w.contentView().and_then(|f| f.layer().map(|l| (f, l))) else { return };
    // The same drop, still on its way back: it turns around.
    let returning = LEAVING.replace(false)
        && w.isVisible()
        && CUT.with_borrow(|c| c.as_ref().is_some_and(|c| c.shape == shape && c.size == to.size));
    // On its way to the other edge it is still on screen, but nobody sees it.
    let unseen = !w.isVisible() || w.alphaValue() <= 0.0;
    let old = w.frame();
    let ring = if reduce || at_once || unseen {
        None
    } else {
        CUT.with_borrow(|c| {
            let c = c.as_ref()?;
            if !matches!((c.shape, shape), (Shape::Circle, Shape::Card) | (Shape::Card, Shape::Circle)) {
                return None;
            }
            let mut now = c.form.now(&c.mask);
            if shape == Shape::Card {
                shift(&mut now.0, old.origin, to.origin);
            }
            Some(now)
        })
    };
    let flows = !reduce && !at_once && (returning || unseen || ring.is_some());
    let [r, g, b] = ground;
    layer.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).CGColor()));
    if !flows {
        cut(&frame, shape, to.size);
    }
    if at_once || reduce {
        if let Some(page) = content.layer() {
            page.removeAllAnimations();
        }
    }
    let shrinking = ring.is_some() && shape == Shape::Circle;
    let size = if shrinking { old.size } else { to.size };
    if shrinking {
        content.setFrame(NSRect::new(NSPoint::new(to.origin.x - old.origin.x, to.origin.y - old.origin.y), to.size));
    } else if ring.is_some() {
        w.setFrame_display(to, false);
        content.setFrame(frame.bounds());
    } else if unseen {
        w.setAlphaValue(0.0);
        w.setFrame_display(to, false);
    }
    let mut seconds = 0.0;
    if flows {
        CUT.with_borrow_mut(|c| {
            if !returning {
                if let Some(c) = c {
                    c.dark();
                }
                *c = Some(Cut::new(&layer, shape, size, from));
            }
            if let Some(c) = c {
                seconds = if let Some(now) = ring {
                    let mut end = flow::whole(shape, to.size);
                    if shrinking {
                        shift(&mut end, to.origin, old.origin);
                    }
                    c.form.go(&[&c.mask], now, end, Some(flow::springs(shape, from, true)), |m| {
                        flow::outline(shape, size, m)
                    })
                } else {
                    c.send(true)
                };
                c.light(&layer, true);
            }
        });
        if let Some(page) = content.layer().filter(|_| ring.is_none()) {
            // First the drop, then what is written on it.
            let shown = if returning { blob::opacity(&page) } else { 0.0 };
            page.removeAllAnimations();
            blob::ease(
                &page,
                "opacity",
                shown,
                1.0,
                0.24,
                if returning {
                    0.0
                } else if shape == Shape::Rise {
                    0.07
                } else {
                    0.1
                },
            );
            if let Some(aside) = flow::beside(shape, to.size) {
                blob::ride(&page, aside, NSPoint::ZERO, blob::Motion::Spring(250.0, 29.0));
            }
            if let Some((small, at)) = flow::page(shape, to.size, from) {
                blob::swell(&page, small, 1.0, at, blob::Motion::Spring(230.0, 27.0));
            }
        }
    }
    if unseen && !reduce {
        if w.isVisible() {
            // The new form has to be there before anybody sees it.
            CATransaction::flush();
        }
        w.setAlphaValue(1.0);
    }
    if take_keyboard {
        w.makeKeyAndOrderFront(None);
        w.makeFirstResponder(Some(&content));
    } else {
        w.orderFrontRegardless();
    }
    if at_once {
        w.setAlphaValue(1.0);
        w.invalidateShadow();
        return;
    }
    if returning {
        // It had begun to fade.
        animate(&w, to, 1.0, 0.12, [0.2, 0.78, 0.2, 1.0], || {});
    }
    if !flows {
        let shown = w.clone();
        let seconds = if reduce { 0.08 } else { 0.26 };
        // The shadow follows the outline, which AppKit only looks at when told.
        animate(&w, to, 1.0, seconds, [0.2, 0.78, 0.2, 1.0], move || shown.invalidateShadow());
        return;
    }
    let start = std::time::Instant::now();
    let seconds = seconds / SPEED.with(Cell::get);
    blob::follow(move || {
        if TURN.with(Cell::get) != turn {
            return false;
        }
        w.invalidateShadow();
        CUT.with_borrow(|c| c.as_ref().and_then(|c| c.lamp.as_ref()).map(Lamp::tick));
        if start.elapsed().as_secs_f64() < seconds {
            return true;
        }
        if shrinking {
            w.setFrame_display(to, false);
            content.setFrame(frame.bounds());
            cut(&frame, shape, to.size);
        }
        CUT.with_borrow_mut(|c| {
            if let Some(c) = c {
                c.rest(&layer);
                // The page has its own light at the same place by now.
                c.dark();
            }
        });
        w.invalidateShadow();
        false
    });
}

/// `done` runs once the panel is really off screen, and not at all if it was shown again meanwhile.
pub fn hide(mtm: MainThreadMarker, reduce: bool, done: impl Fn() + 'static) {
    leave(mtm, reduce, move |w| {
        LEAVING.set(true);
        w.orderOut(None);
        LEAVING.set(false);
        done();
    });
}

/// The slider goes back into its edge and comes out of the other one. It stays on screen unseen in between, so that no
/// key pressed meanwhile ends up in another app. `between` is the moment for the page on it to change.
pub fn cross(
    mtm: MainThreadMarker,
    target: Rect,
    edge: Edge,
    take_keyboard: bool,
    reduce: bool,
    look: Look,
    between: impl Fn() + 'static,
) {
    leave(mtm, reduce, move |w| {
        w.setAlphaValue(0.0);
        // It is still that of the old form, and would be seen beside the new one for a moment.
        w.setHasShadow(false);
        between();
        show(mtm, target, From::Edge(edge), take_keyboard, reduce, Shape::Bulge(edge), look);
        let w: Retained<NSWindow> = w.into();
        blob::follow(move || {
            w.setHasShadow(true);
            false
        });
    });
}

/// Back to where the panel came from. `gone` runs once nothing of it can be seen any more, and not at all if it was
/// shown again meanwhile.
fn leave(mtm: MainThreadMarker, reduce: bool, gone: impl Fn(&NSWindow) + 'static) {
    let Some(w) = window().filter(|w| w.isVisible() || crate::drip::coming(KEY)) else { return };
    let turn = next_turn();
    let reduce = reduced(reduce);
    if !reduce {
        let shape = CUT.with_borrow(|c| c.as_ref().map(|c| c.shape));
        let free = shape.filter(|s| matches!(s, Shape::Circle | Shape::Card));
        // One that has not come yet goes back from where it is.
        let at = crate::drip::on_its_way(KEY).or_else(|| free.map(|_| from_appkit(w.frame(), mtm)));
        if let Some(way) = at.and_then(|at| way(mtm, at, free.unwrap_or_default())) {
            crate::drip::go(mtm, way, skin(), reduce, move || {
                if TURN.with(Cell::get) == turn {
                    gone(&w);
                }
            });
            return;
        }
    }
    let mut flowing = false;
    if !reduce {
        if let Some(layer) = w.contentView().and_then(|f| f.layer()) {
            // All in one go: a new outline without its way back would show nothing for a moment.
            let change = |c: &mut Option<Cut>| {
                let size = w.frame().size;
                let Some(old) = c.as_ref() else { return };
                let same = |a: f64, b: f64| (a - b).abs() < 1.0;
                let resized = !same(old.size.width, size.width) || !same(old.size.height, size.height);
                if resized || old.shape == Shape::Card {
                    // At rest a card has no mask, and it may have been resized since it opened.
                    let (shape, from) = (old.shape, old.from);
                    let new = Cut::new(&layer, shape, size, from);
                    let now = if old.form.moving(&old.mask) && !resized {
                        old.form.now(&old.mask)
                    } else {
                        (flow::whole(shape, size), [0.0; 5])
                    };
                    new.form.set(now.0);
                    if let Some(c) = c {
                        c.dark();
                    }
                    *c = Some(new);
                }
                if let Some(c) = c {
                    c.send(false);
                    c.light(&layer, false);
                    flowing = true;
                }
            };
            blob::quietly(|| CUT.with_borrow_mut(change));
        }
        if let Some(page) = PANEL.with_borrow(|p| p.as_ref().and_then(|p| p.content.layer())) {
            // Stays away until the panel comes again; the drop goes back empty.
            let spot = CUT.with_borrow(|c| c.as_ref().filter(|c| c.shape == Shape::Rise).map(|c| c.from));
            blob::vanish(&page, if spot.is_some() { 0.16 } else { 0.1 }, 0.5);
            let shape = CUT.with_borrow(|c| c.as_ref().map(|c| c.shape));
            if let Some(aside) = shape.and_then(|s| flow::beside(s, w.frame().size)) {
                blob::ride(&page, NSPoint::ZERO, aside, blob::Motion::Spring(520.0, 45.0));
            }
            if let Some((small, at)) = spot.and_then(|from| flow::page(Shape::Rise, w.frame().size, from)) {
                blob::swell(&page, 1.0, small, at, blob::Motion::Spring(330.0, 34.0));
            }
        }
    }
    LEAVING.set(true);
    let seconds = if reduce { 0.06 } else { 0.26 / SPEED.with(Cell::get) };
    // Seen until the drop is nearly back in the edge.
    let curve = if flowing { [0.9, 0.0, 1.0, 0.6] } else { [0.4, 0.0, 1.0, 1.0] };
    let closing = w.clone();
    let place = w.frame();
    if flowing {
        let w = w.clone();
        blob::follow(move || {
            let on = TURN.with(Cell::get) == turn && LEAVING.with(Cell::get);
            if on {
                w.invalidateShadow();
                CUT.with_borrow(|c| c.as_ref().and_then(|c| c.lamp.as_ref()).map(Lamp::tick));
            }
            on
        });
    }
    animate(&w, place, 0.0, seconds, curve, move || {
        if TURN.with(Cell::get) == turn {
            LEAVING.with(|l| l.set(false));
            CUT.with_borrow_mut(|c| {
                if let Some(c) = c {
                    c.dark();
                }
            });
            gone(&closing);
        }
    });
}
pub fn set_over_fullscreen(_mtm: MainThreadMarker, on: bool) {
    let mut behavior = NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::IgnoresCycle;
    behavior |=
        if on { NSWindowCollectionBehavior::FullScreenAuxiliary } else { NSWindowCollectionBehavior::FullScreenNone };
    if let Some(w) = window() {
        w.setCollectionBehavior(behavior);
    }
}

/// The snap outline: a click-through window without content, created on first use and dropped when it goes away.
pub fn set_preview(mtm: MainThreadMarker, rect: Option<Rect>) {
    let Some(rect) = rect else {
        if let Some(old) = PREVIEW.with_borrow_mut(Option::take) {
            old.orderOut(None);
        }
        return;
    };
    let frame = to_appkit(&Rect::new(rect.x + 4.0, rect.y + 4.0, rect.w - 8.0, rect.h - 8.0), mtm);
    let w = PREVIEW.with_borrow_mut(|p| {
        p.get_or_insert_with(|| {
            let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
            let w = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            );
            // SAFETY: as for the main panel.
            unsafe { w.setReleasedWhenClosed(false) };
            w.setLevel(NSFloatingWindowLevel - 1);
            w.setIgnoresMouseEvents(true);
            w.setHidesOnDeactivate(false);
            w.setOpaque(false);
            w.setBackgroundColor(Some(&NSColor::clearColor()));
            if let Some(layer) = w.contentView().and_then(|v| {
                v.setWantsLayer(true);
                v.layer()
            }) {
                let accent = NSColor::controlAccentColor();
                layer.setCornerRadius(12.0);
                layer.setBorderWidth(3.0);
                layer.setBorderColor(Some(&accent.CGColor()));
                layer.setBackgroundColor(Some(&accent.colorWithAlphaComponent(0.18).CGColor()));
            }
            w
        })
        .clone()
    });
    w.setFrame_display(frame, true);
    w.orderFrontRegardless();
}

/// Starts a native window drag for the mouse press the webview just reported.
pub fn drag(mtm: MainThreadMarker) {
    if let (Some(w), Some(event)) = (window(), NSApplication::sharedApplication(mtm).currentEvent()) {
        DRAGGING.with(|d| d.set(true));
        w.performWindowDragWithEvent(&event);
    }
}

/// Whether the left mouse button is held right now.
pub fn button_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 == 1
}

/// Puts the panel, with a new size and outline, under the pointer and keeps it there until the button is let go.
/// The system's own window drag keeps the distance the pointer had when it took over, which a quick hand is far
/// past by then; a dial has to hang on the finger by its hub.
pub fn carry(size: f64, shape: Shape) {
    let Some(w) = window().filter(|w| w.isVisible()) else { return };
    next_turn();
    if let Some(frame) = w.contentView() {
        cut(&frame, shape, NSSize::new(size, size));
    }
    DRAGGING.with(|d| d.set(true));
    let follow = move |w: &NSWindow| {
        let p = NSEvent::mouseLocation();
        let at = NSPoint::new(p.x - size / 2.0, p.y - size / 2.0);
        w.setFrame_display(NSRect::new(at, NSSize::new(size, size)), true);
    };
    follow(&w);
    w.invalidateShadow();
    if !button_down() {
        return;
    }
    let mask = NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
    let block = RcBlock::new(move |e: NonNull<NSEvent>| -> *mut NSEvent {
        follow(&w);
        // SAFETY: valid for the duration of the block.
        if unsafe { e.as_ref() }.r#type() == NSEventType::LeftMouseUp {
            drop_monitor();
        }
        e.as_ptr()
    });
    // SAFETY: the block returns the event it was given.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
    CARRY.with_borrow_mut(|c| *c = monitor);
}

fn drop_monitor() {
    if let Some(old) = CARRY.with_borrow_mut(Option::take) {
        // SAFETY: the object came from the call above.
        unsafe { NSEvent::removeMonitor(&old) };
    }
}

/// Removes the panel at once, before it reappears somewhere else.
pub fn vanish(_mtm: MainThreadMarker) {
    LEAVING.set(true);
    next_turn();
    crate::drip::stop(KEY);
    if let Some(w) = window() {
        w.orderOut(None);
    }
    LEAVING.set(false);
}

pub fn remove(m: MainThreadMarker) {
    vanish(m);
    CUT.set(None);
    if let Some(p) = PANEL.take() {
        p.window.setDelegate(None);
        p.content.removeFromSuperview();
    }
}
type ZoneSlot = RefCell<Vec<(Retained<NSPanel>, Retained<Watcher>)>>;

/// Nearly invisible windows without a webview that only wait for a click. An empty list removes them.
fn set_strips(
    mtm: MainThreadMarker,
    slot: &'static std::thread::LocalKey<ZoneSlot>,
    zones: &[(Rect, Zone)],
    listener: &Listener,
) {
    for (old, _) in slot.with_borrow_mut(std::mem::take) {
        old.orderOut(None);
    }
    for (rect, zone) in zones {
        let strip = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            to_appkit(rect, mtm),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: as for the main panel.
        unsafe { strip.setReleasedWhenClosed(false) };
        strip.setLevel(21);
        strip.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        strip.setCanHide(false);
        strip.setHidesOnDeactivate(false);
        strip.setOpaque(false);
        // Fully clear windows get no mouse events.
        strip.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.02)));
        let watcher = Watcher::new(mtm, listener.clone(), *zone);
        if let Some(v) = strip.contentView() {
            // SAFETY: the action exists above; the watcher is kept beside the strip.
            let tap = unsafe {
                NSClickGestureRecognizer::initWithTarget_action(
                    NSClickGestureRecognizer::alloc(mtm),
                    Some(&watcher),
                    Some(sel!(clicked:)),
                )
            };
            v.addGestureRecognizer(&tap);
        }
        strip.orderFrontRegardless();
        slot.with_borrow_mut(|s| s.push((strip, watcher)));
    }
}

/// How the pointer calls what waits at an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calls {
    /// Touching is enough.
    Touch,
    /// It has to push against the edge once more.
    Push,
    Click,
}

fn pushed(place: crate::push::Place) -> PanelEvent {
    use crate::push::Place;
    match place {
        Place::Side(e) => PanelEvent::EdgeTouched(e),
        Place::Corner(_) => PanelEvent::CornerTouched,
        Place::Top | Place::Bottom => PanelEvent::TopTouched,
    }
}
fn watch(m: MainThreadMarker, owner: crate::push::Owner, zones: Vec<crate::push::Zone>, listener: &Listener) {
    let l = listener.clone();
    crate::push::set(m, owner, &zones, std::rc::Rc::new(move |p| l(pushed(p))));
}

/// What waits at the sides and above. At the sides the middle half only, so screen corners and scroll bars near them
/// stay free; above the middle third. `areas` have the screen they belong to first.
pub fn set_edges(
    m: MainThreadMarker,
    top: &[Rect],
    areas: &[(Rect, Rect, Edge)],
    how: Calls,
    in_full: bool,
    listener: Listener,
) {
    use crate::push::{Owner, Place, Zone as Stretch};
    let second = how != Calls::Touch;
    let above = |s: &Rect| Stretch { screen: *s, area: top_area(*s), place: Place::Top, second, in_full };
    watch(m, Owner::Top, top.iter().map(above).collect(), &listener);
    let click = how == Calls::Click;
    // A strip to click on has to be wide enough to hit.
    let w = if click { 6.0 } else { 2.0 };
    let place = |(screen, a, edge): &(Rect, Rect, Edge)| {
        let x = if *edge == Edge::Left { a.x } else { a.x + a.w - w };
        (*screen, Rect::new(x, a.y + a.h * 0.25, w, a.h * 0.5), *edge)
    };
    let all: Vec<_> = areas.iter().map(place).collect();
    let strips: Vec<_> = all.iter().filter(|_| click).map(|(_, r, e)| (*r, Zone::Edge(*e))).collect();
    set_strips(m, &STRIP, &strips, &listener);
    let side = |(screen, area, edge): &(Rect, Rect, Edge)| Stretch {
        screen: *screen,
        area: *area,
        place: Place::Side(*edge),
        second,
        in_full,
    };
    watch(m, Owner::Sides, all.iter().filter(|_| !click).map(side).collect(), &listener);
}

/// The upper corner, below the menu bar.
pub fn set_corner(m: MainThreadMarker, areas: &[(Rect, Rect, Edge)], how: Calls, in_full: bool, listener: Listener) {
    let click = how == Calls::Click;
    let side = if click { 12.0 } else { 6.0 };
    let place =
        |a: &Rect, edge: Edge| Rect::new(if edge == Edge::Left { a.x } else { a.x + a.w - side }, a.y, side, side);
    let strips: Vec<_> = areas.iter().filter(|_| click).map(|(_, a, e)| (place(a, *e), Zone::Corner)).collect();
    set_strips(m, &CORNER, &strips, &listener);
    let zone = |(screen, a, edge): &(Rect, Rect, Edge)| crate::push::Zone {
        screen: *screen,
        area: place(a, *edge),
        place: crate::push::Place::Corner(*edge),
        second: how == Calls::Push,
        in_full,
    };
    watch(m, crate::push::Owner::Corner, areas.iter().filter(|_| !click).map(zone).collect(), &listener);
}

pub use crate::windows::menu_open;

fn top_area(r: Rect) -> Rect {
    Rect::new(r.x + r.w / 3., r.y, r.w / 3., 2.)
}
#[test]
fn top_middle_third_on_another_display() {
    assert_eq!(top_area(Rect::new(-1200., -300., 1200., 900.)), Rect::new(-800., -300., 400., 2.));
}
