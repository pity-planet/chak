//! A picture layer between the wallpaper and the desktop icons. The wallpaper itself is never changed, so taking the
//! layer away is all it takes to restore the desktop. It ignores the mouse and never takes focus. Over the few parts of
//! it that can be touched lie clear windows just above the icons, so that a press there neither draws a frame on the
//! desktop nor sends the open windows away. Where a file lies on such a part, the file has the pointer.

use crate::displays::{from_appkit, to_appkit};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSEvent, NSPanel, NSResponder, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowOcclusionState, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};
use ol_core::window::Rect;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}
const DESKTOP_ICON_LEVEL_KEY: i32 = 18;

thread_local! {
    static LAYER: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
}

/// # Safety
/// `view` must point to a live `NSView`.
pub unsafe fn install(mtm: MainThreadMarker, view: *mut std::ffi::c_void) -> bool {
    // SAFETY: guaranteed by the caller.
    let Some(view) = (unsafe { Retained::retain(view.cast::<NSView>()) }) else { return false };
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
    // SAFETY: the designated initialiser with plain values; released by us, not by AppKit.
    let w = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            true,
        );
        w.setReleasedWhenClosed(false);
        // One below the icons, so files on the desktop stay visible and clickable.
        w.setLevel(CGWindowLevelForKey(DESKTOP_ICON_LEVEL_KEY) as isize - 1);
        w
    };
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenNone,
    );
    w.setIgnoresMouseEvents(true);
    w.setCanHide(false);
    w.setHasShadow(false);
    w.setBackgroundColor(Some(&NSColor::blackColor()));
    if let Some(content) = w.contentView() {
        view.removeFromSuperview();
        view.setFrame(content.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&view);
    }
    LAYER.with_borrow_mut(|l| *l = Some(w));
    true
}

pub fn show(mtm: MainThreadMarker, area: Rect) {
    if let Some(w) = LAYER.with_borrow(Clone::clone) {
        w.setFrame_display(to_appkit(&area, mtm), true);
        w.orderFrontRegardless();
    }
}

/// What the pointer does on a part that can be touched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Over,
    Down,
    Drag,
    Up,
    Out,
    /// Two fingers or a wheel, so many points to the right or down.
    Roll(f64),
}
impl Touch {
    pub fn name(self) -> &'static str {
        match self {
            Self::Over => "over",
            Self::Down => "down",
            Self::Drag => "drag",
            Self::Up => "up",
            Self::Out => "out",
            Self::Roll(_) => "roll",
        }
    }
    pub fn by(self) -> f64 {
        if let Self::Roll(d) = self {
            d
        } else {
            0.0
        }
    }
}
/// Hears it, with the place in points of the layer from its upper left.
pub type TouchListener = Arc<dyn Fn(Touch, f64, f64) + Send + Sync>;

define_class!(
    // SAFETY: NSView is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TouchListener]
    struct TouchView;

    impl TouchView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _e: &NSEvent) {
            learn_files();
            self.tell(Touch::Over);
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, _e: &NSEvent) {
            if !self.step_aside() {
                self.tell(Touch::Over);
            }
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _e: &NSEvent) {
            self.tell(Touch::Out);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, _e: &NSEvent) {
            self.tell(Touch::Down);
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, _e: &NSEvent) {
            self.tell(Touch::Drag);
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, _e: &NSEvent) {
            self.tell(Touch::Up);
        }
        #[unsafe(method(scrollWheel:))]
        fn scrolled(&self, e: &NSEvent) {
            let (x, y) = (e.scrollingDeltaX(), e.scrollingDeltaY());
            self.tell(Touch::Roll(if x.abs() > y.abs() { x } else { y }));
        }
    }
    // SAFETY: no additional requirements.
    unsafe impl NSObjectProtocol for TouchView {}
);
impl TouchView {
    fn tell(&self, what: Touch) {
        let Some(at) = LAYER.with_borrow(|l| l.as_ref().map(|w| w.frame())) else { return };
        let p = NSEvent::mouseLocation();
        (self.ivars())(what, p.x - at.origin.x, at.origin.y + at.size.height - p.y);
    }
    /// Over a file it lets the pointer through until that has left the file again.
    fn step_aside(&self) -> bool {
        let (x, y) = crate::push::point(self.mtm(), NSEvent::mouseLocation());
        let file = |x: f64, y: f64| FILES.with_borrow(|f| f.1.iter().any(|r| holds(r, x, y)));
        if !file(x, y) {
            return false;
        }
        let (Some(w), m) = (self.window(), self.mtm()) else { return false };
        w.setIgnoresMouseEvents(true);
        self.tell(Touch::Out);
        crate::blob::every(0.1, move || {
            let (x, y) = crate::push::point(m, NSEvent::mouseLocation());
            let still = w.isVisible() && (file(x, y) || NSEvent::pressedMouseButtons() != 0);
            if !still {
                w.setIgnoresMouseEvents(false);
            }
            still
        });
        true
    }
}
fn holds(r: &Rect, x: f64, y: f64) -> bool {
    (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
}

thread_local! {
    static TOUCH: RefCell<Vec<(Rect, Retained<NSPanel>)>> = const { RefCell::new(Vec::new()) };
    /// Where files lie on the desktop, and when that was looked up.
    static FILES: RefCell<(Option<Instant>, Vec<Rect>)> = const { RefCell::new((None, Vec::new())) };
}
/// Looks up in the background where files lie on the desktop: only their places, never what they are.
fn learn_files() {
    let fresh = FILES.with_borrow(|f| f.0.is_some_and(|t| t.elapsed() < Duration::from_secs(4)));
    if fresh {
        return;
    }
    FILES.with_borrow_mut(|f| f.0 = Some(Instant::now()));
    std::thread::spawn(|| {
        let all = crate::finder::desktop_places();
        let _ = crate::displays::on_main(move |_| FILES.with_borrow_mut(|f| f.1 = all));
    });
}

/// Lets the pointer touch these parts of the layer, given in its points. No part ends it.
pub fn catch(m: MainThreadMarker, parts: &[Rect], listener: TouchListener) {
    let Some(layer) = LAYER.with_borrow(Clone::clone) else { return };
    let base = from_appkit(layer.frame(), m);
    let wanted: Vec<Rect> = parts.iter().map(|r| Rect::new(base.x + r.x, base.y + r.y, r.w, r.h)).collect();
    if TOUCH.with_borrow(|t| t.iter().map(|t| t.0).eq(wanted.iter().copied())) {
        return;
    }
    for (_, old) in TOUCH.take() {
        old.orderOut(None);
    }
    if !wanted.is_empty() {
        learn_files();
    }
    let new = wanted.into_iter().map(|r| {
        let w = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(m),
            to_appkit(&r, m),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: released by us, not by AppKit; the level is an argument-free query.
        unsafe {
            w.setReleasedWhenClosed(false);
            w.setLevel(CGWindowLevelForKey(DESKTOP_ICON_LEVEL_KEY) as isize + 1);
        }
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenNone,
        );
        w.setCanHide(false);
        w.setHidesOnDeactivate(false);
        w.setOpaque(false);
        w.setHasShadow(false);
        // Fully clear windows get no mouse events.
        w.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.01)));
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(r.w, r.h));
        let view = TouchView::alloc(m).set_ivars(listener.clone());
        // SAFETY: NSView's designated initialiser.
        let view: Retained<TouchView> = unsafe { msg_send![super(view), initWithFrame: frame] };
        let how = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = &view;
        // SAFETY: the owner answers the mouse messages and lives as long as its own tracking area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                <NSTrackingArea as objc2::AnyThread>::alloc(),
                frame,
                how,
                Some(owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        w.setContentView(Some(&view));
        w.orderFrontRegardless();
        (r, w)
    });
    TOUCH.set(new.collect());
}

/// Whether any of it can be seen between the windows that are open.
pub fn is_seen(_: MainThreadMarker) -> bool {
    LAYER.with_borrow(|l| {
        l.as_ref().is_some_and(|w| w.isVisible() && w.occlusionState().contains(NSWindowOcclusionState::Visible))
    })
}

/// For measuring: in front of the scene of another copy of this program, which would cover it.
#[cfg(feature = "probe")]
pub fn forward(_: MainThreadMarker) {
    LAYER.with_borrow(|l| {
        if let Some(w) = l {
            w.setLevel(w.level() + 1);
            w.orderFrontRegardless();
        }
    });
}

pub fn remove(m: MainThreadMarker) {
    hide(m);
    if let Some(w) = LAYER.take() {
        if let Some(v) = w.contentView() {
            for child in v.subviews().iter() {
                child.removeFromSuperview();
            }
        }
    }
}
pub fn hide(_: MainThreadMarker) {
    for (_, w) in TOUCH.take() {
        w.orderOut(None);
    }
    if let Some(w) = LAYER.with_borrow(Clone::clone) {
        w.orderOut(None);
    }
}

pub fn is_visible(_mtm: MainThreadMarker) -> bool {
    LAYER.with_borrow(|l| l.as_ref().is_some_and(|w| w.isVisible()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_place_ends_where_the_next_begins() {
        let r = Rect::new(10.0, 20.0, 30.0, 40.0);
        assert!(holds(&r, 10.0, 20.0) && holds(&r, 39.9, 59.9));
        assert!(!holds(&r, 40.0, 30.0) && !holds(&r, 12.0, 60.0));
    }
    #[test]
    fn the_page_hears_names_it_knows() {
        let page = include_str!("../../../apps/desktop-ui/src/Ambient.svelte");
        for t in [Touch::Over, Touch::Down, Touch::Drag, Touch::Up, Touch::Out, Touch::Roll(3.0)] {
            assert!(page.contains(&format!("\"{}\"", t.name())), "{t:?}");
        }
        assert_eq!((Touch::Roll(3.0).by(), Touch::Up.by()), (3.0, 0.0));
    }
}
