//! Two small windows that hold a webview: the Dock with tiles, a black form that hangs on the lower edge of the screen
//! like everything else the app shows, and a single card that stays on top while the user works. They join every
//! desktop and never take the keyboard.

use crate::blob::{self, Form, Motion, CORNER, END};
use crate::displays::{from_appkit, to_appkit};
use crate::drip::{self, Glow, Skin, Way};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSPanel, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{ns_string, NSNumber, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CAAutoresizingMask, CALayer, CAShapeLayer};
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glass {
    Shelf,
    Card,
}

thread_local! {
    static PANELS: RefCell<[Option<Retained<NSPanel>>; 2]> = const { RefCell::new([None, None]) };
}
/// Just above the level of the system Dock.
const LEVEL: isize = 21;
const RADIUS: f64 = CORNER;

/// # Safety
/// `view` must point to a live `WKWebView`.
pub unsafe fn install(m: MainThreadMarker, view: *mut std::ffi::c_void, which: Glass) -> bool {
    // SAFETY: guaranteed by the caller; a WKWebView is an NSView.
    let Some(view) = (unsafe { Retained::retain(view.cast::<NSView>()) }) else { return false };
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 66.0));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(m),
        rect,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        true,
    );
    // SAFETY: released by us, not by AppKit.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setLevel(LEVEL);
    // Over a film the Dock comes only when it is called from there, see `push`; a card was put there to be seen.
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | if which == Glass::Shelf {
                NSWindowCollectionBehavior::Stationary
            } else {
                NSWindowCollectionBehavior::empty()
            },
    );
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(which == Glass::Card);
    let glass = NSView::initWithFrame(NSView::alloc(m), rect);
    glass.setWantsLayer(true);
    if let Some(l) = glass.layer() {
        if which == Glass::Shelf {
            form(&l, rect.size);
        } else {
            l.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
            blob::smooth_corners(&l, RADIUS);
            l.setMasksToBounds(true);
        }
    }
    view.removeFromSuperview();
    // The hollows at both ends of the Dock belong to the form, not to the page.
    let inner = if which == Glass::Shelf {
        NSRect::new(NSPoint::new(END, 0.0), NSSize::new(rect.size.width - 2.0 * END, rect.size.height))
    } else {
        glass.bounds()
    };
    view.setFrame(inner);
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    // Lets the form show through the page. If a later WebKit drops the key, the page simply stays opaque.
    // SAFETY: a boolean key every WKWebView has answered since macOS 10.12.
    unsafe {
        let off: &AnyObject = &NSNumber::new_bool(false);
        let _: () = msg_send![&*view, setValue: off, forKey: ns_string!("drawsBackground")];
    }
    glass.addSubview(&view);
    panel.setContentView(Some(&glass));
    PANELS.with_borrow_mut(|p| p[which as usize] = Some(panel));
    true
}

/// The outline of the Dock in three pieces: an end with its hollow at each side, and what is between them. The layers
/// keep to their sides when the window gets wider, so the form follows any change of the window by itself.
fn form(root: &CALayer, size: NSSize) {
    let name = ns_string!("form");
    // SAFETY: only reads the layers there are.
    let old: Vec<_> = unsafe { root.sublayers() }.map(|l| l.to_vec()).unwrap_or_default();
    for l in old.iter().filter(|l| l.name().is_some_and(|n| n.isEqualToString(name))) {
        l.removeFromSuperlayer();
    }
    let (w, h, end) = (size.width, size.height, END + 2.0 * CORNER);
    let black = NSColor::blackColor().CGColor();
    for side in [-1.0, 1.0] {
        let piece = CAShapeLayer::new();
        piece.setName(Some(name));
        piece.setFrame(NSRect::new(NSPoint::new(if side < 0.0 { 0.0 } else { w - end }, 0.0), NSSize::new(end, h)));
        // Half of a form that is long enough; the other half falls outside the piece and is cut off by its mask.
        let place = |along, away| NSPoint::new(if side < 0.0 { along } else { end - along }, away);
        piece.setPath(Some(&blob::hung(END, 400.0, h, 0.0, 800.0, place)));
        piece.setFillColor(Some(&black));
        piece.setMasksToBounds(true);
        piece.setAutoresizingMask(if side < 0.0 {
            CAAutoresizingMask::LayerMaxXMargin
        } else {
            CAAutoresizingMask::LayerMinXMargin
        });
        root.insertSublayer_atIndex(&piece, 0);
    }
    let middle = CALayer::new();
    middle.setName(Some(name));
    middle.setFrame(NSRect::new(NSPoint::new(end - 0.5, 0.0), NSSize::new(w - 2.0 * end + 1.0, h)));
    middle.setBackgroundColor(Some(&black));
    middle.setAutoresizingMask(CAAutoresizingMask::LayerWidthSizable);
    root.insertSublayer_atIndex(&middle, 0);
}

fn panel(which: Glass) -> Option<Retained<NSPanel>> {
    PANELS.with_borrow(|p| p[which as usize].clone())
}

/// The outline of the Dock while it comes and goes: from, to, height, and how much of a drop it still is.
struct Rising {
    form: Form<4>,
    mask: Retained<CAShapeLayer>,
}
thread_local! {
    static RISING: RefCell<Option<Rising>> = const { RefCell::new(None) };
    static TURN: Cell<u64> = const { Cell::new(0) };
    static HUE: Cell<Option<Hue>> = const { Cell::new(None) };
    /// The side the card hangs on, and its black form there.
    static HANGS: Cell<Option<Edge>> = const { Cell::new(None) };
    static HUNG: RefCell<Option<Retained<CAShapeLayer>>> = const { RefCell::new(None) };
}
fn turn() -> u64 {
    TURN.with(|t| {
        t.set(t.get() + 1);
        t.get()
    })
}
/// Lets the Dock swell out of the lower edge or sink into it. Answers how long that takes.
fn rise(p: &NSPanel, up: bool) -> f64 {
    let size = p.frame().size;
    let Some((root, page)) = p.contentView().and_then(|v| {
        let page = v.subviews().firstObject()?.layer()?;
        Some((v.layer()?, page))
    }) else {
        return 0.0;
    };
    let (small, whole) =
        ([size.width / 2.0 - 70.0, size.width / 2.0 + 70.0, 0.0, 1.0], [END, size.width - END, size.height, 0.0]);
    RISING.with_borrow_mut(|r| {
        // One that is still on its way turns around where it is.
        let shown = if r.is_some() { blob::opacity(&page) } else { 0.0 };
        let r = r.get_or_insert_with(|| {
            let mask = CAShapeLayer::new();
            mask.setFrame(NSRect::new(NSPoint::ZERO, size));
            // SAFETY: the mask is a fresh layer that belongs to no other one.
            unsafe { root.setMask(Some(&mask)) };
            blob::pace(&root, drip::speed());
            Rising { form: Form::new(if up { small } else { whole }), mask }
        });
        let mut now = r.form.now(&r.mask);
        // It may have got another width meanwhile; it stands around the same middle.
        let wider = (size.width - r.mask.frame().size.width) / 2.0;
        if wider.abs() > 0.1 {
            now.0[0] += wider;
            now.0[1] += wider;
            blob::quietly(|| r.mask.setFrame(NSRect::new(NSPoint::ZERO, size)));
        }
        let springs =
            if up { [(160.0, 24.5), (160.0, 24.5), (260.0, 27.0), (120.0, 21.0)] } else { [(420.0, 40.0); 4] };
        let foot = NSPoint::new(page.bounds().size.width / 2.0, 0.0);
        if up {
            page.removeAllAnimations();
            blob::ease(&page, "opacity", shown, 1.0, 0.22, if shown > 0.0 { 0.0 } else { 0.08 });
            blob::swell(&page, 0.86, 1.0, foot, Motion::Spring(230.0, 25.0));
        } else {
            blob::vanish(&page, 0.1, 0.5);
        }
        r.form.go(&[&r.mask], now, if up { whole } else { small }, Some(springs), |m| {
            blob::hung(m[0], m[1], m[2], m[3], size.width, NSPoint::new)
        }) / f64::from(drip::speed())
    })
}
fn settle(p: &NSPanel) {
    RISING.set(None);
    if let Some(l) = p.contentView().and_then(|v| v.layer()) {
        // SAFETY: only takes the mask away.
        unsafe { l.setMask(None) };
        blob::pace(&l, 1.0);
    }
}

/// The hue of the light in the card, for its way in and out. `None` when it has no light.
pub fn tint(_: MainThreadMarker, hue: Option<Hue>) {
    HUE.with(|h| h.set(hue));
}
/// The card, as `drip` knows it.
const KEY: isize = 2;
fn skin(p: &Retained<NSPanel>) -> Option<Skin> {
    let window: Retained<NSWindow> = Retained::into_super(p.clone());
    let root = p.contentView()?;
    let page = root.subviews().firstObject()?.layer()?;
    let inset = if HANGS.with(Cell::get).is_some() { END } else { 0.0 };
    let back = HUNG.with_borrow(Clone::clone).map(Retained::into_super);
    Some(Skin { page, root: root.layer()?, inset, back, window })
}

/// Hangs the card on a side of the screen, or lets it stand free. On the side its window has room for the hollows above
/// and below. Answers the frame of the window for a card at `at`.
fn hang(p: &NSPanel, at: Rect, side: Option<Edge>, m: MainThreadMarker) -> NSRect {
    let was = HANGS.with(|h| h.replace(side));
    let room = if side.is_some() { END } else { 0.0 };
    let frame = to_appkit(&Rect::new(at.x, at.y - room, at.w, at.h + 2.0 * room), m);
    let Some((root, page)) = p.contentView().and_then(|v| Some((v.layer()?, v.subviews().firstObject()?))) else {
        return frame;
    };
    let size = frame.size;
    let same = was == side && HUNG.with_borrow(|h| h.as_ref().is_none_or(|h| h.frame().size == size));
    if same && p.frame().size == size {
        return frame;
    }
    p.setFrame_display(frame, false);
    blob::quietly(|| {
        if let Some(old) = HUNG.take() {
            old.removeFromSuperlayer();
        }
        page.setFrame(NSRect::new(NSPoint::new(0.0, room), NSSize::new(at.w, at.h)));
        let Some(side) = side else {
            root.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
            blob::smooth_corners(&root, RADIUS);
            return;
        };
        root.setBackgroundColor(None);
        root.setCornerRadius(0.0);
        let form = CAShapeLayer::new();
        form.setFrame(NSRect::new(NSPoint::ZERO, size));
        form.setFillColor(Some(&NSColor::blackColor().CGColor()));
        let place = |along, away| NSPoint::new(if side == Edge::Left { away } else { size.width - away }, along);
        form.setPath(Some(&blob::hung(END, size.height - END, size.width, 0.0, size.height, place)));
        root.insertSublayer_atIndex(&form, 0);
        HUNG.set(Some(form));
    });
    p.invalidateShadow();
    frame
}
/// The side of the screen a card touches.
fn side_of(m: MainThreadMarker, at: &Rect) -> Option<Edge> {
    let y = at.y + at.h / 2.0;
    NSScreen::screens(m).iter().map(|s| from_appkit(s.frame(), m)).find_map(|f| {
        if !(f.y..f.y + f.h).contains(&y) {
            return None;
        }
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        if near(at.x, f.x) {
            Some(Edge::Left)
        } else if near(at.x + at.w, f.x + f.w) {
            Some(Edge::Right)
        } else {
            None
        }
    })
}
/// Where the card itself is, without the room for its hollows.
fn card_at(p: &NSPanel, m: MainThreadMarker) -> Rect {
    let f = from_appkit(p.frame(), m);
    let room = if HANGS.with(Cell::get).is_some() { END } else { 0.0 };
    Rect::new(f.x, f.y + room, f.w, f.h - 2.0 * room)
}
/// The way between the nearest edge and the card.
fn way(m: MainThreadMarker, at: Rect) -> Option<Way> {
    let (x, y) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
    let screen = NSScreen::screens(m)
        .iter()
        .map(|s| from_appkit(s.frame(), m))
        .find(|f| (f.x..f.x + f.w).contains(&x) && (f.y..f.y + f.h).contains(&y))?;
    let (side, along) = drip::nearest(&screen, &at);
    // About where a card has its light, see Card.svelte.
    let glow = HUE.with(Cell::get).map(|hue| Glow { hue, at: (0.5, 0.5), reach: (1.02, 0.96), rest: 0.5 });
    let (ground, level) = ([0.0; 3], LEVEL);
    Some(Way { screen, side, at: along, window: at, radius: RADIUS, ground, glow, level, key: KEY })
}

/// Puts one of the two at its place. The Dock swells out of the lower edge, the card falls off the nearest one.
pub fn show(m: MainThreadMarker, which: Glass, at: Rect, reduce: bool) {
    let Some(p) = panel(which) else { return };
    let home = if which == Glass::Card { hang(&p, at, side_of(m, &at), m) } else { to_appkit(&at, m) };
    let still = crate::panel::reduced(reduce);
    // The turns are those of the Dock; the card has its own way of being called back.
    let now = if which == Glass::Shelf { turn() } else { 0 };
    if which == Glass::Card && (!p.isVisible() || drip::on_its_way(KEY) == Some(at)) {
        if let Some(w) = way(m, at) {
            let (skin, other) = (skin(&p), p.clone());
            let show = move || {
                p.setAlphaValue(1.0);
                p.setFrame_display(home, true);
                p.orderFrontRegardless();
            };
            drip::come(m, w, skin, reduce, show, move || other.invalidateShadow());
            return;
        }
    }
    if which == Glass::Card {
        drip::stop(KEY);
    }
    // Another height is another curve at the ends; the width follows by itself.
    if which == Glass::Shelf && (p.frame().size.height - home.size.height).abs() > 0.5 {
        p.setFrame_display(home, true);
        if let Some(l) = p.contentView().and_then(|v| v.layer()) {
            blob::quietly(|| form(&l, home.size));
        }
    }
    let leaving = which == Glass::Shelf && RISING.with_borrow(Option::is_some);
    if which == Glass::Shelf && !still && (!p.isVisible() || leaving) {
        p.setAlphaValue(1.0);
        p.setFrame_display(home, false);
        let seconds = rise(&p, true);
        p.orderFrontRegardless();
        let start = std::time::Instant::now();
        blob::follow(move || {
            if TURN.with(Cell::get) != now {
                return false;
            }
            if start.elapsed().as_secs_f64() < seconds {
                return true;
            }
            settle(&p);
            false
        });
        return;
    }
    if !p.isVisible() {
        p.setFrame_display(home, false);
        p.setAlphaValue(if still { 0.0 } else { 1.0 });
        p.orderFrontRegardless();
    }
    let seconds = if still { 0.08 } else { 0.22 };
    crate::panel::animate(&p, home, 1.0, seconds, [0.2, 0.78, 0.2, 1.0], || {});
}

pub fn remove(m: MainThreadMarker, which: Glass) {
    hide(m, which, true, true);
    if which == Glass::Card {
        HANGS.set(None);
        drip::stop(KEY);
    } else {
        turn();
        RISING.set(None);
    }
    if let Some(p) = PANELS.with_borrow_mut(|p| p[which as usize].take()) {
        if let Some(v) = p.contentView() {
            for child in v.subviews().iter() {
                child.removeFromSuperview();
            }
        }
    }
}
pub fn hide(m: MainThreadMarker, which: Glass, reduce: bool, at_once: bool) {
    let coming = which == Glass::Card && drip::coming(KEY);
    let Some(p) = panel(which).filter(|p| p.isVisible() || coming) else { return };
    let now = if which == Glass::Shelf { turn() } else { 0 };
    if at_once || crate::panel::reduced(reduce) {
        if which == Glass::Shelf {
            settle(&p);
        } else {
            drip::stop(KEY);
        }
        p.orderOut(None);
        return;
    }
    if which == Glass::Card {
        let at = drip::on_its_way(KEY).unwrap_or_else(|| card_at(&p, m));
        if let Some(w) = way(m, at) {
            drip::go(m, w, skin(&p), reduce, move || p.orderOut(None));
            return;
        }
        drip::stop(KEY);
    }
    rise(&p, false);
    let start = std::time::Instant::now();
    blob::follow(move || {
        if TURN.with(Cell::get) != now {
            return false;
        }
        if start.elapsed().as_secs_f64() < 0.3 / f64::from(drip::speed()) {
            return true;
        }
        p.orderOut(None);
        settle(&p);
        false
    });
}

pub fn is_visible(_m: MainThreadMarker, which: Glass) -> bool {
    panel(which).is_some_and(|p| p.isVisible())
}

/// The WKWebView lives inside the panel, inset by END from the left.
pub fn shelf_pointer(_m: MainThreadMarker) -> Option<(f64, f64)> {
    let frame = panel(Glass::Shelf)?.frame();
    let point = objc2_app_kit::NSEvent::mouseLocation();
    Some((point.x - frame.origin.x - END, frame.origin.y + frame.size.height - point.y))
}

/// Whether the pointer is on the shelf or just beside it, down to the edge of the screen.
pub fn near_pointer(_m: MainThreadMarker) -> bool {
    let p = objc2_app_kit::NSEvent::mouseLocation();
    panel(Glass::Shelf).is_some_and(|w| {
        let f = w.frame();
        (f.origin.x - 8.0..=f.origin.x + f.size.width + 8.0).contains(&p.x)
            && (f.origin.y - 8.0..=f.origin.y + f.size.height + 8.0).contains(&p.y)
    })
}

/// Follows the pointer until the button is let go. A card that hung on the side comes off it.
pub fn drag(m: MainThreadMarker, which: Glass) -> Option<Rect> {
    let p = panel(which)?;
    let event = objc2_app_kit::NSApplication::sharedApplication(m).currentEvent()?;
    if which == Glass::Card && HANGS.with(Cell::get).is_some() {
        let at = card_at(&p, m);
        hang(&p, at, None, m);
    }
    p.performWindowDragWithEvent(&event);
    frame(m, which)
}

pub fn frame(m: MainThreadMarker, which: Glass) -> Option<Rect> {
    let p = panel(which)?;
    Some(if which == Glass::Card { card_at(&p, m) } else { from_appkit(p.frame(), m) })
}

/// Listens at the lower edge of the screen while the shelf hides by itself. `None` stops listening.
pub fn edge(m: MainThreadMarker, in_full: bool, call: Option<std::sync::Arc<dyn Fn() + Send + Sync>>) {
    let side = call.is_some().then_some(crate::dock::Side::Bottom);
    crate::push::dock(m, side, in_full, move || {
        if let Some(c) = &call {
            c();
        }
    });
}

/// The window, for photographs.
#[cfg(feature = "probe")]
pub fn number() -> Option<isize> {
    panel(Glass::Shelf).map(|p| p.windowNumber())
}
use objc2_app_kit::{NSDragOperation, NSDraggingContext, NSDraggingSession, NSDraggingSource};
use objc2_foundation::{NSObject, NSObjectProtocol};
objc2::define_class!(
    // SAFETY: NSObject subclass with no additional state.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct TileDragSource;
    unsafe impl NSObjectProtocol for TileDragSource {}
    unsafe impl NSDraggingSource for TileDragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }
);

pub fn pull_file(m: MainThreadMarker, path: &str) -> Option<()> {
    use objc2::{runtime::ProtocolObject, AnyThread};
    use objc2_app_kit::{NSApplication, NSDraggingItem, NSWorkspace};
    use objc2_foundation::{NSArray, NSString, NSURL};
    let event = NSApplication::sharedApplication(m).currentEvent()?;
    let view = event.window(m)?.contentView()?;
    let path = NSString::from_str(path);
    let url = NSURL::fileURLWithPath(&path);
    let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
    let at = view.convertPoint_fromView(event.locationInWindow(), None);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    // SAFETY: NSImage is a supported dragging item image.
    unsafe {
        item.setDraggingFrame_contents(
            NSRect::new(NSPoint::new(at.x - 20., at.y - 20.), NSSize::new(40., 40.)),
            Some(&icon),
        )
    };
    thread_local! {static SOURCE:std::cell::OnceCell<Retained<TileDragSource>>=const {std::cell::OnceCell::new()};}
    SOURCE.with(|s| {
        // SAFETY: inherited NSObject initializer, no ivars.
        let source = s.get_or_init(|| unsafe { msg_send![TileDragSource::alloc(m), init] });
        view.beginDraggingSessionWithItems_event_source(
            &NSArray::from_retained_slice(&[item]),
            &event,
            ProtocolObject::from_ref(&**source),
        );
    });
    Some(())
}

/// Keyboard equivalent of dragging a file into another app.
pub fn copy_file(path: &str) -> bool {
    use objc2_foundation::{NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let Some(text) = url.absoluteString() else { return false };
    let board = crate::clipboard::board();
    board.clearContents();
    board.setString_forType(&text, ns_string!("public.file-url"))
}
