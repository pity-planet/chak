//! The Slide Over card: a floating panel that shows another app's window live and passes the user's input to it.
//!
//! macOS lets no app pin a foreign window on top or into a full-screen Space, but our own panel may be both. So the
//! panel carries the picture and the movement, while the real window waits at the same place or on its own desktop.
//! The picture goes straight from the window server to the screen; it is never stored, sent or looked at.

use crate::blob::{self, every, CORNER, END};
use crate::displays::{from_appkit, on_main, to_appkit};
use crate::drip::{self, Glow, Side, Way};
use crate::light::Hue;
use crate::panel::{animate, reduced};
use crate::windows::on_screen;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSEventModifierFlags, NSEventPhase, NSEventType,
    NSFloatingWindowLevel, NSImage, NSPanel, NSResponder, NSScreen, NSTextInputClient, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFArray, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGImage, CGMutablePath};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::CVPixelBufferGetIOSurface;
use objc2_foundation::{
    NSArray, NSAttributedString, NSData, NSError, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize,
    NSString,
};
use objc2_io_surface::IOSurfaceRef;
use objc2_quartz_core::{kCAFillRuleEvenOdd, CALayer, CAShapeLayer, CATransaction};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput,
    SCStreamOutputType, SCWindow,
};
use ol_core::window::{Edge, Rect};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardEvent {
    /// Pressed inside the picture, in points from the window's top left.
    Clicked { x: f64, y: f64, count: i64 },
    /// Pushed towards the screen edge with the handle or two fingers.
    PushedAway,
    /// Two fingers towards the middle of the screen.
    Next,
    /// The handle over the real window was grabbed: the picture moves with the pointer, the window should go.
    Lifted,
    /// Let go near its place again.
    Settled,
    /// A drag on the live window ended. Its size may have changed.
    Released,
    /// The window behind the picture is gone.
    Ended,
    /// Another app's window came before the real one.
    Below,
    /// The person pressed something that is neither the card nor its app.
    Elsewhere,
    /// One of the buttons at its side was pressed.
    Tool(crate::tab::Tool),
}
pub type CardListener = Arc<dyn Fn(CardEvent) + Send + Sync>;

// ---- the picture ----------------------------------------------------------------------------------------------------

struct Frame(CFRetained<IOSurfaceRef>);
// SAFETY: an IOSurface is a cross-process, thread-safe buffer; only ownership moves to the main thread.
unsafe impl Send for Frame {}

/// How many pictures have been put on the card since the start.
#[cfg(feature = "probe")]
pub static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct FeedState {
    turn: u64,
    listener: CardListener,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class adds no Drop.
    #[unsafe(super(NSObject))]
    #[ivars = FeedState]
    struct Feed;

    // SAFETY: no additional requirements.
    unsafe impl NSObjectProtocol for Feed {}

    // SAFETY: the signature matches the protocol.
    unsafe impl SCStreamOutput for Feed {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _s: &SCStream, buffer: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // SAFETY: a live sample buffer for the duration of the call. Unchanged frames carry no picture.
            let surface = unsafe { buffer.image_buffer() }.and_then(|b| CVPixelBufferGetIOSurface(Some(&b)));
            if let Some(frame) = surface.map(Frame) {
                let turn = self.ivars().turn;
                DispatchQueue::main().exec_async(move || {
                    let frame = frame;
                    if TURN.with(Cell::get) == turn {
                        #[cfg(feature = "probe")]
                        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        paint(&frame.0);
                    }
                });
            }
        }
    }

    // SAFETY: the signature matches the protocol.
    unsafe impl SCStreamDelegate for Feed {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _s: &SCStream, _e: &NSError) {
            (self.ivars().listener)(CardEvent::Ended);
        }
    }
);

impl Feed {
    fn new(turn: u64, listener: CardListener) -> Retained<Self> {
        let this = Self::alloc().set_ivars(FeedState { turn, listener });
        // SAFETY: NSObject's plain initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

struct Shared<T>(Retained<T>);
// SAFETY: ScreenCaptureKit objects are documented for use from any queue; each is only handed over, never raced.
unsafe impl<T> Send for Shared<T> {}

/// The window server's own entry for a window we know from Accessibility, matched by owner and place.
fn find(pid: i32, bounds: Rect) -> AppResult<Shared<SCWindow>> {
    let (tx, rx) = channel();
    let done = RcBlock::new(move |content: *mut SCShareableContent, _e: *mut NSError| {
        // SAFETY: valid for the duration of the block, or null on failure.
        let found = unsafe { content.as_ref() }.map(|c| unsafe {
            c.windows()
                .iter()
                .filter(|w| w.windowLayer() == 0 && w.owningApplication().is_some_and(|a| a.processID() == pid))
                .map(|w| {
                    let f = w.frame();
                    (Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height).distance(&bounds), w)
                })
                .filter(|(d, _)| *d <= 3.0)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, w)| Shared(w))
        });
        let _ = tx.send(found);
    });
    // SAFETY: the block only reads the content and sends on a channel.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &done,
        );
    }
    match rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Some(Some(w))) => Ok(w),
        Ok(Some(None)) => Err(AppError::new(ErrorCode::NotFound, "이 앱은 Slide Over로 열 수 없습니다.")),
        _ => Err(AppError::new(
            ErrorCode::PermissionDenied,
            "앱을 Slide Over로 열려면 시스템 설정 > 개인정보 보호 및 보안 > 화면 기록에서 Operating Layer를 켜야 합니다.",
        )),
    }
}

// ---- the panel ------------------------------------------------------------------------------------------------------

struct ViewState {
    down: Cell<Option<(f64, f64, bool)>>,
    pushed: Cell<f64>,
    swiped: Cell<Option<Instant>>,
    lifted: Cell<bool>,
    /// Where a press on the picture began, and whether it has become a pull.
    pulls: Cell<Option<(NSPoint, bool)>>,
    /// The unfinished syllable, already visible in the shown app.
    marked: RefCell<String>,
}

define_class!(
    // SAFETY: NSView is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ViewState]
    struct CardView;

    impl CardView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_responder(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let h = self.bounds().size.height;
            // The top strip is the handle, as on a tablet.
            let handle = h - p.y < HANDLE;
            self.ivars().down.set(Some((p.x, NSEvent::mouseLocation().x, handle)));
            self.ivars().pulls.set((!handle).then_some((p, false)));
        }
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            if let Some((from, on)) = self.ivars().pulls.get() {
                // Something in the app is pulled: it hears of the press now, and of every step.
                let p = self.convertPoint_fromView(e.locationInWindow(), None);
                if on || (p.x - from.x).hypot(p.y - from.y) > 4.0 {
                    if !on {
                        self.ivars().pulls.set(Some((from, true)));
                        through(NSEventType::LeftMouseDown, self.down_from_top(from), 1);
                    }
                    through(NSEventType::LeftMouseDragged, self.down_from_top(p), 1);
                }
                return;
            }
            if let (Some((_, from, true)), Some(w)) = (self.ivars().down.get(), self.window()) {
                if STRIP.with(Cell::get) {
                    if (NSEvent::mouseLocation().x - from).abs() < 4.0 {
                        return;
                    }
                    if let (Some(home), Some(layer)) =
                        (HOME.with(Cell::get), CARD.with_borrow(|c| c.as_ref().map(|c| c.picture.clone())))
                    {
                        renew(&layer, from_appkit(home, self.mtm()));
                    }
                    whole(true);
                    self.ivars().lifted.set(true);
                    tell(CardEvent::Lifted);
                }
                RIMMED.with_borrow(|r| r.iter().for_each(|r| r.show(false, 0.08)));
                HOME.with(|home| {
                    if let Some(home) = home.get() {
                        let dx = NSEvent::mouseLocation().x - from;
                        w.setFrameOrigin(NSPoint::new(home.origin.x + dx, home.origin.y));
                    }
                });
            }
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            let Some((x, from, handle)) = self.ivars().down.take() else { return };
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            if self.ivars().pulls.replace(None).is_some_and(|(_, on)| on) {
                through(NSEventType::LeftMouseUp, self.down_from_top(p), 1);
                return;
            }
            if handle {
                let dx = NSEvent::mouseLocation().x - from;
                let away = match EDGE.with(Cell::get) {
                    Edge::Right => dx,
                    Edge::Left => -dx,
                };
                let lifted = self.ivars().lifted.replace(false);
                if STRIP.with(Cell::get) {
                    return;
                }
                if away > 70.0 {
                    tell(CardEvent::PushedAway);
                } else {
                    settle_home(lifted);
                }
            } else if (p.x - x).abs() < 6.0 {
                tell(CardEvent::Clicked { x: p.x, y: self.bounds().size.height - p.y, count: e.clickCount() as i64 });
            }
        }
        #[unsafe(method(scrollWheel:))]
        fn scroll(&self, e: &NSEvent) {
            let (dx, dy) = (e.scrollingDeltaX(), e.scrollingDeltaY());
            if e.phase().contains(NSEventPhase::Began) {
                self.ivars().pushed.set(0.0);
            }
            if dx.abs() > dy.abs() * 2.0 {
                // Two fingers sideways push the card away.
                let sum = self.ivars().pushed.get() + dx;
                let away = if EDGE.with(Cell::get) == Edge::Right { sum } else { -sum };
                let far = away.abs() > 70.0;
                // The rest of the same swipe, momentum included, must not count again.
                let fresh = self.ivars().swiped.get().is_none_or(|t| t.elapsed() > Duration::from_millis(700));
                self.ivars().pushed.set(if far || !fresh { 0.0 } else { sum });
                if far && fresh {
                    self.ivars().swiped.set(Some(Instant::now()));
                    tell(if away > 0.0 { CardEvent::PushedAway } else { CardEvent::Next });
                }
            } else {
                self.ivars().pushed.set(0.0);
                forward(e);
            }
        }
        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            #[cfg(feature = "probe")]
            eprintln!("key {} to {}, modifiers {:?}", e.keyCode(), TARGET.with(Cell::get), e.modifierFlags());
            let plain = !e.modifierFlags().intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
            if plain {
                // Syllables are put together here: an app in the background would only get loose letters.
                self.interpretKeyEvents(&NSArray::from_slice(&[e]));
            } else {
                forward(e);
            }
        }
        #[unsafe(method(keyUp:))]
        fn key_up(&self, e: &NSEvent) {
            forward(e);
        }
        #[unsafe(method(flagsChanged:))]
        fn flags(&self, e: &NSEvent) {
            forward(e);
        }
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, e: &NSEvent) -> bool {
            // Command shortcuts belong to the shown app while the card has the keyboard.
            let command = e.modifierFlags().contains(NSEventModifierFlags::Command);
            if command {
                forward(e);
            }
            command
        }
        #[unsafe(method(doCommandBySelector:))]
        fn command(&self, _s: Sel) {
            // Return, arrows, delete and the like. One key can mean two commands, but it is still one key.
            if let Some(e) = NSApplication::sharedApplication(self.mtm()).currentEvent() {
                if SENT.with(|s| s.replace(e.timestamp())).to_bits() != e.timestamp().to_bits() {
                    forward(&e);
                }
            }
        }
    }

    // SAFETY: no additional requirements.
    unsafe impl NSObjectProtocol for CardView {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSTextInputClient for CardView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &AnyObject, _r: NSRange) {
            self.compose(&plain(text), false);
        }
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked(&self, text: &AnyObject, _s: NSRange, _r: NSRange) {
            self.compose(&plain(text), true);
        }
        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            self.ivars().marked.borrow_mut().clear();
        }
        #[unsafe(method(selectedRange))]
        fn selected(&self) -> NSRange {
            NSRange::new(self.ivars().marked.borrow().encode_utf16().count(), 0)
        }
        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            match self.ivars().marked.borrow().encode_utf16().count() {
                0 => NSRange::new(isize::MAX as usize, 0),
                n => NSRange::new(0, n),
            }
        }
        #[unsafe(method(hasMarkedText))]
        fn has_marked(&self) -> bool {
            !self.ivars().marked.borrow().is_empty()
        }
        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn substring(&self, _r: NSRange, _a: *mut NSRange) -> Option<Retained<NSAttributedString>> {
            None
        }
        #[unsafe(method_id(validAttributesForMarkedText))]
        fn attributes(&self) -> Retained<NSArray<NSString>> {
            NSArray::new()
        }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _r: NSRange, _a: *mut NSRange) -> NSRect {
            // Candidate windows open near the foot of the card.
            let f = HOME.with(Cell::get).unwrap_or_default();
            NSRect::new(NSPoint::new(f.origin.x + 20.0, f.origin.y + 60.0), NSSize::new(1.0, 20.0))
        }
        #[unsafe(method(characterIndexForPoint:))]
        fn index(&self, _p: NSPoint) -> usize {
            0
        }
    }
);

impl CardView {
    /// Counted from the upper left corner, as the shown app does.
    fn down_from_top(&self, p: NSPoint) -> (f64, f64) {
        (p.x, self.bounds().size.height - p.y)
    }
    /// Replaces the syllable being put together in the shown app by its newer form.
    fn compose(&self, text: &str, unfinished: bool) {
        #[cfg(feature = "probe")]
        eprintln!("written {} letters, unfinished {unfinished}", text.chars().count());
        let old = self.ivars().marked.replace(if unfinished { text.to_owned() } else { String::new() });
        let same = old.chars().zip(text.chars()).take_while(|(a, b)| a == b).count();
        let pid = TARGET.with(Cell::get);
        for _ in same..old.chars().count() {
            post_key(pid, DELETE, None);
        }
        for c in text.chars().skip(same) {
            post_key(pid, 0, Some(c));
        }
    }
}

const DELETE: u16 = 51;

/// Input methods hand over either a plain or an attributed string.
fn plain(text: &AnyObject) -> String {
    if let Some(s) = text.downcast_ref::<NSString>() {
        return s.to_string();
    }
    text.downcast_ref::<NSAttributedString>().map(|a| a.string().to_string()).unwrap_or_default()
}

fn post_key(pid: i32, code: u16, text: Option<char>) {
    if pid <= 0 {
        return;
    }
    for down in [true, false] {
        let Some(e) = CGEvent::new_keyboard_event(None, code, down) else { return };
        // No modifier the user happens to hold may turn a letter into a shortcut.
        CGEvent::set_flags(Some(&e), CGEventFlags::empty());
        if let Some(c) = text {
            let mut units = [0u16; 2];
            let units = c.encode_utf16(&mut units);
            // SAFETY: the pointer and the length describe the live buffer above.
            unsafe { CGEvent::keyboard_set_unicode_string(Some(&e), units.len() as _, units.as_ptr()) };
        }
        CGEvent::post_to_pid(pid, Some(&e));
    }
}

define_class!(
    // SAFETY: only two queries are overridden; the class adds no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct CardPanel;

    impl CardPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }
        // AppKit would push a window back on screen while it slides past the edge.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _screen: *mut AnyObject) -> NSRect {
            frame
        }
    }
);

struct Card {
    panel: Retained<CardPanel>,
    view: Retained<CardView>,
    picture: Retained<CALayer>,
}

const HANDLE: f64 = 16.0;
const RADIUS: f64 = 12.0;

thread_local! {
    /// When the last key that was a command was pressed.
    static SENT: Cell<f64> = const { Cell::new(-1.0) };
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static STREAM: RefCell<Option<(Retained<SCStream>, Retained<Feed>)>> = const { RefCell::new(None) };
    static LISTENER: RefCell<Option<CardListener>> = const { RefCell::new(None) };
    /// App that gets the input.
    static TARGET: Cell<i32> = const { Cell::new(0) };
    /// Pictures of an older window must not show up on the next card.
    static TURN: Cell<u64> = const { Cell::new(0) };
    static MOVE: Cell<u64> = const { Cell::new(0) };
    static HOME: Cell<Option<NSRect>> = const { Cell::new(None) };
    /// Only the handle is left, on top of the real window.
    static STRIP: Cell<bool> = const { Cell::new(false) };
    static EDGE: Cell<Edge> = const { Cell::new(Edge::Right) };
}

fn tell(e: CardEvent) {
    if let Some(l) = LISTENER.with_borrow(Clone::clone) {
        l(e);
    }
}

/// A press, a pull or its end at a point of the shown window, counted from its upper left corner, although that lies on
/// another desktop and its app stays behind.
fn through(kind: NSEventType, at: (f64, f64), count: i64) -> bool {
    type SetPlace = unsafe extern "C" fn(&CGEvent, CGPoint);
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
    }
    let Some(m) = MainThreadMarker::new() else { return false };
    let (pid, Some(home)) = (TARGET.with(Cell::get), HOME.with(Cell::get)) else { return false };
    let w = from_appkit(home, m);
    let Some(number) = crate::windows::number_anywhere(pid, &w).filter(|_| pid > 0) else { return false };
    let place = NSPoint::new(at.0, w.h - at.1);
    let pressure = if kind == NSEventType::LeftMouseUp { 0.0 } else { 1.0 };
    let made = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        place,
        NSEventModifierFlags::empty(),
        objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
        number as isize,
        None,
        0,
        count as isize,
        pressure,
    );
    let Some(e) = made.and_then(|e| e.CGEvent()) else { return false };
    CGEvent::set_location(Some(&e), CGPoint::new(w.x + at.0, w.y + at.1));
    // The window under the pointer, and the one that takes the event.
    for field in [91, 92] {
        CGEvent::set_integer_value_field(Some(&e), objc2_core_graphics::CGEventField(field), i64::from(number));
    }
    // SAFETY: looked up by name and only called when it is there; it writes a point into the event.
    unsafe {
        let set = dlsym(-2isize as *mut c_void, c"CGEventSetWindowLocation".as_ptr());
        if !set.is_null() {
            std::mem::transmute::<*mut c_void, SetPlace>(set)(&e, CGPoint::new(at.0, at.1));
        }
    }
    CGEvent::post_to_pid(pid, Some(&e));
    true
}
/// A click there, for what assistive software cannot press.
pub fn click_through(x: f64, y: f64, count: i64) -> AppResult<bool> {
    on_main(move |_| {
        through(NSEventType::LeftMouseDown, (x, y), count) && {
            std::thread::sleep(Duration::from_millis(12));
            through(NSEventType::LeftMouseUp, (x, y), count)
        }
    })
}

/// Hands a key or scroll event to the shown app without bringing it forward.
fn forward(e: &NSEvent) {
    let pid = TARGET.with(Cell::get);
    if let Some(event) = e.CGEvent().filter(|_| pid > 0) {
        CGEvent::post_to_pid(pid, Some(&event));
    }
}

fn paint(surface: &IOSurfaceRef) {
    CARD.with_borrow(|c| {
        if let Some(c) = c {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            // SAFETY: a layer accepts an IOSurface as its contents and keeps its own reference.
            unsafe {
                let object: &AnyObject = &*std::ptr::from_ref(surface).cast();
                c.picture.setContents(Some(object));
            }
            CATransaction::commit();
        }
    });
}

fn card(mtm: MainThreadMarker) -> (Retained<CardPanel>, Retained<CardView>, Retained<CALayer>) {
    if let Some(c) = CARD.with_borrow(|c| c.as_ref().map(|c| (c.panel.clone(), c.view.clone(), c.picture.clone()))) {
        return c;
    }
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 600.0));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    // SAFETY: the designated initialiser with plain values; released by us, not by AppKit.
    let panel: Retained<CardPanel> = unsafe {
        let p: Retained<CardPanel> = msg_send![CardPanel::alloc(mtm), initWithContentRect: rect, styleMask: style,
            backing: NSBackingStoreType::Buffered, defer: true];
        p.setReleasedWhenClosed(false);
        p
    };
    panel.setLevel(NSFloatingWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    let view: Retained<CardView> = {
        let v = CardView::alloc(mtm).set_ivars(ViewState {
            down: Cell::new(None),
            pushed: Cell::new(0.0),
            swiped: Cell::new(None),
            lifted: Cell::new(false),
            pulls: Cell::new(None),
            marked: RefCell::default(),
        });
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(v), initWithFrame: rect] }
    };
    view.setWantsLayer(true);
    let picture = CALayer::new();
    if let Some(root) = view.layer() {
        root.setCornerRadius(RADIUS);
        root.setMasksToBounds(true);
        root.setBackgroundColor(Some(&NSColor::windowBackgroundColor().CGColor()));
        root.addSublayer(&picture);
        let grip = CALayer::new();
        grip.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.75).CGColor()));
        grip.setCornerRadius(2.5);
        grip.setName(Some(&NSString::from_str("grip")));
        root.addSublayer(&grip);
    }
    panel.setContentView(Some(&view));
    CARD.with_borrow_mut(|c| *c = Some(Card { panel: panel.clone(), view: view.clone(), picture: picture.clone() }));
    (panel, view, picture)
}

fn layout(view: &CardView, picture: &CALayer, size: CGSize) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    picture.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), size));
    if let Some(all) = view.layer().and_then(|l| unsafe { l.sublayers() }) {
        for l in &all {
            if l.name().is_some_and(|n| n.to_string() == "grip") {
                l.setFrame(CGRect::new(
                    CGPoint::new(size.width / 2.0 - 22.0, size.height - 8.0),
                    CGSize::new(44.0, 5.0),
                ));
            }
        }
    }
    CATransaction::commit();
}

fn outside(home: NSRect, edge: Edge) -> NSRect {
    let dx = home.size.width + 30.0;
    NSRect::new(NSPoint::new(home.origin.x + if edge == Edge::Right { dx } else { -dx }, home.origin.y), home.size)
}

/// Slides back to its place. The real window takes over only once that has ended, or the end of the movement would
/// stretch the handle back over the whole window.
fn settle_home(lifted: bool) {
    let (panel, home) = (CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())), HOME.with(Cell::get));
    if let (Some(p), Some(home)) = (panel, home) {
        animate(&p, home, 1.0, 0.2, [0.2, 0.78, 0.2, 1.0], move || {
            if lifted {
                tell(CardEvent::Settled);
            }
        });
    }
}

/// Prepares the card for a window: where it goes, who gets the input, and the app's icon until the picture arrives.
pub fn prepare(
    pid: i32,
    at: Rect,
    edge: Edge,
    icon: Option<Vec<u8>>,
    keep_picture: bool,
    listener: CardListener,
) -> AppResult<()> {
    on_main(move |mtm| {
        let (panel, view, picture) = card(mtm);
        TURN.with(|t| t.set(t.get() + 1));
        TARGET.with(|t| t.set(pid));
        EDGE.with(|e| e.set(edge));
        LISTENER.with_borrow_mut(|l| *l = Some(listener));
        let home = to_appkit(&at, mtm);
        HOME.with(|h| h.set(Some(home)));
        if STRIP.with(Cell::get) {
            panel.orderOut(None);
            whole(true);
        }
        if !panel.isVisible() {
            panel.setFrame_display(outside(home, edge), false);
        }
        layout(&view, &picture, home.size);
        if keep_picture {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let image = icon.and_then(|b| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&b)));
        // SAFETY: a layer accepts an NSImage as its contents.
        unsafe { picture.setContents(image.as_deref().map(|i| i as &AnyObject)) };
        picture.setContentsGravity(&NSString::from_str(if image.is_some() { "center" } else { "resize" }));
        CATransaction::commit();
    })
}

/// Starts showing the window live. Blocks for the few tens of milliseconds the window server needs.
pub fn mirror(pid: i32, bounds: Rect, listener: CardListener) -> AppResult<()> {
    let window = find(pid, bounds)?;
    let old = on_main(|_| STREAM.with_borrow_mut(Option::take).map(|(s, _)| Shared(s)))?;
    if let Some(s) = old {
        stop(&s);
    }
    let turn = on_main(|_| TURN.with(Cell::get))?;
    let scale = on_main(|mtm| objc2_app_kit::NSScreen::mainScreen(mtm).map_or(2.0, |s| s.backingScaleFactor()))?;
    // SAFETY: configuration of new objects before they are shared; the feed lives next to the stream.
    let (stream, feed) = unsafe {
        let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window.0);
        let c = SCStreamConfiguration::new();
        c.setWidth((bounds.w * scale) as usize);
        c.setHeight((bounds.h * scale) as usize);
        c.setMinimumFrameInterval(CMTime::new(1, 60));
        c.setShowsCursor(false);
        c.setCapturesAudio(false);
        c.setIgnoreShadowsSingleWindow(true);
        let feed = Feed::new(turn, listener);
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &c,
            Some(ProtocolObject::from_ref(&*feed)),
        );
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*feed),
                SCStreamOutputType::Screen,
                None,
            )
            .map_err(|_| AppError::internal("앱을 Slide Over로 열지 못했습니다."))?;
        (stream, feed)
    };
    let (tx, rx) = channel();
    let started = RcBlock::new(move |e: *mut NSError| {
        let _ = tx.send(e.is_null());
    });
    // SAFETY: the block only sends on a channel.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&started)) };
    if rx.recv_timeout(Duration::from_secs(4)) != Ok(true) {
        return Err(AppError::internal("앱을 Slide Over로 열지 못했습니다."));
    }
    let keep = (Shared(stream), Shared(feed));
    on_main(move |_| {
        let keep = keep;
        STREAM.with_borrow_mut(|s| *s = Some((keep.0 .0, keep.1 .0)));
        CARD.with_borrow(|c| {
            if let Some(c) = c {
                c.picture.setContentsGravity(&NSString::from_str("resize"));
            }
        });
    })
}

fn stop(s: &Shared<SCStream>) {
    let (tx, rx) = channel();
    let done = RcBlock::new(move |_: *mut NSError| {
        let _ = tx.send(());
    });
    // SAFETY: the block only sends on a channel.
    unsafe { s.0.stopCaptureWithCompletionHandler(Some(&done)) };
    let _ = rx.recv_timeout(Duration::from_secs(2));
}

/// Stops the picture. Nothing is captured while the card is away.
pub fn blind() -> AppResult<()> {
    if let Some(s) = on_main(|_| STREAM.with_borrow_mut(Option::take).map(|(s, _)| Shared(s)))? {
        stop(&s);
    }
    Ok(())
}

// ---- the rim --------------------------------------------------------------------------------------------------------

/// Black around the card on its three free sides, with two hollows where it meets the edge: it hangs there like
/// everything else of ours. The window in it belongs to another app and cannot be shaped, so this lies around it.
const RIM: f64 = 6.0;
struct Rim {
    window: Retained<NSPanel>,
    card: Rect,
    edge: Edge,
    out: Cell<bool>,
    tab: std::rc::Rc<crate::tab::Tab>,
}
thread_local! {
    /// Whether there are other apps in the stack, and whether the card is wide now.
    static TOOLS: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    static RIMMED: RefCell<Option<Rim>> = const { RefCell::new(None) };
    static MINDED: Cell<bool> = const { Cell::new(false) };
    static CLICKS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
    /// The picture stands in for the window while the button is down.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
}

/// The card together with its rim.
fn outer(r: &Rect, edge: Edge) -> Rect {
    Rect::new(if edge == Edge::Right { r.x - RIM } else { r.x }, r.y - RIM, r.w + RIM, r.h + 2.0 * RIM)
}
fn near(a: &Rect, b: &Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 2.5)
}
fn screen_of(m: MainThreadMarker, r: &Rect) -> Option<Rect> {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    NSScreen::screens(m)
        .iter()
        .map(|s| from_appkit(s.frame(), m))
        .find(|f| (f.x - 1.0..f.x + f.w + 1.0).contains(&x) && (f.y..f.y + f.h).contains(&y))
}
/// Where the card is, when it hangs on its edge.
fn hanging(m: MainThreadMarker) -> Option<(Rect, Edge)> {
    let (card, edge) = (from_appkit(HOME.with(Cell::get)?, m), EDGE.with(Cell::get));
    let s = screen_of(m, &card)?;
    let off = if edge == Edge::Right { s.x + s.w - card.x - card.w } else { card.x - s.x };
    (off.abs() < 2.0).then_some((card, edge))
}

impl Rim {
    fn new(m: MainThreadMarker, card: Rect, edge: Edge) -> Self {
        let body = outer(&card, edge);
        let all = Rect::new(body.x, body.y - END, body.w, body.h + 2.0 * END);
        let (window, holder) = drip::overlay(m, &all, NSFloatingWindowLevel);
        let place = |along, away| NSPoint::new(if edge == Edge::Right { all.w - away } else { away }, along);
        let path = blob::hung(END, all.h - END, all.w, 0.0, all.h, place);
        // A little over the border of the window, so that nothing shines through between the two.
        let at = NSPoint::new(card.x - all.x + 0.5, card.y - all.y + 0.5);
        let hole = blob::card(NSRect::new(at, NSSize::new(card.w - 1.0, card.h - 1.0)), RADIUS);
        // SAFETY: two live paths and no transform.
        unsafe { CGMutablePath::add_path(Some(&path), std::ptr::null(), Some(&hole)) };
        let form = CAShapeLayer::new();
        form.setFrame(holder.bounds());
        form.setPath(Some(&path));
        // SAFETY: a constant of the framework.
        form.setFillRule(unsafe { kCAFillRuleEvenOdd });
        form.setFillColor(Some(&NSColor::blackColor().CGColor()));
        holder.addSublayer(&form);
        window.setAlphaValue(0.0);
        let tab = crate::tab::Tab::new(m, edge, &card, RIM, TOOLS.with(Cell::get), |t| tell(CardEvent::Tool(t)));
        Self { window, card, edge, out: Cell::new(false), tab }
    }
    fn show(&self, on: bool, seconds: f64) {
        if self.out.replace(on) == on {
            return;
        }
        // The handle belongs to the window as well: it does not stay behind when that is moved or covered.
        if let Some(p) = CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())).filter(|_| STRIP.with(Cell::get)) {
            if on {
                p.orderFrontRegardless();
            } else {
                p.orderOut(None);
            }
        }
        if on {
            self.window.orderFrontRegardless();
        }
        self.tab.show(on, reduced(false));
        let w = self.window.clone();
        animate(&self.window, self.window.frame(), f64::from(u8::from(on)), seconds, [0.3, 0.0, 0.3, 1.0], move || {
            if w.alphaValue() < 0.01 {
                w.orderOut(None);
            }
        });
    }
    /// Where the card is, or the window that took its place: a window can be moved, covered by another one, or closed.
    fn look(&self, m: MainThreadMarker) -> Seen {
        if STRIP.with(Cell::get) {
            return seen(&on_screen(true), TARGET.with(Cell::get), &self.card, &outer(&self.card, self.edge));
        }
        let there = CARD.with_borrow(|c| {
            c.as_ref().is_some_and(|c| c.panel.isVisible() && near(&from_appkit(c.panel.frame(), m), &self.card))
        });
        if there {
            Seen::Whole
        } else {
            Seen::Covered
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Seen {
    Whole,
    /// By something of the same app, such as a question.
    Covered,
    /// By another app.
    Below,
    Gone,
}
/// How the window of an app at `card` is seen among all windows, the topmost first.
fn seen(all: &[(i32, Rect)], pid: i32, card: &Rect, rim: &Rect) -> Seen {
    let over = |r: &Rect| r.x < rim.x + rim.w && rim.x < r.x + r.w && r.y < rim.y + rim.h && rim.y < r.y + r.h;
    for (p, r) in all {
        if *p == pid && near(r, card) {
            return Seen::Whole;
        }
        if over(r) && !(*p == pid && crate::stack::is_part(r, card)) {
            // Something lies on top; is the window still below it?
            let below = all.iter().any(|(p, r)| *p == pid && near(r, card));
            return match below {
                true if *p == pid => Seen::Covered,
                true => Seen::Below,
                false => Seen::Gone,
            };
        }
    }
    Seen::Gone
}

/// A press on a window of the app in front puts that window before all others, also before ours. The picture takes the
/// place at once, so nothing is seen of it; the window follows when the button is up.
fn watch_clicks(m: MainThreadMarker) {
    let look = move |then: fn(MainThreadMarker)| {
        let t = Cell::new(0);
        every(0.03, move || {
            t.set(t.get() + 1);
            let now = RIMMED.with_borrow(|r| r.as_ref().map(|r| r.look(m)));
            if STRIP.with(Cell::get) && now == Some(Seen::Below) {
                then(m);
                return false;
            }
            t.get() < 4
        });
    };
    let pressed = move |down: bool| {
        if down {
            look(|m| {
                stand_in(m);
                // A tap may be over before the covering is noticed. Nobody would tell afterwards.
                if NSEvent::pressedMouseButtons() == 0 {
                    tell(CardEvent::Below);
                } else {
                    PRESSED.set(true);
                }
            });
        } else if PRESSED.replace(false) {
            tell(CardEvent::Below);
        } else {
            look(|_| tell(CardEvent::Below));
        }
    };
    // SAFETY: valid for the call.
    let is_down = |e: std::ptr::NonNull<NSEvent>| unsafe { e.as_ref() }.r#type() == NSEventType::LeftMouseDown;
    let start = Cell::new(None::<NSPoint>);
    let block = RcBlock::new(move |e| {
        let down = is_down(e);
        let p = NSEvent::mouseLocation();
        if down {
            start.set(STRIP.get().then_some(p));
        } else if start.take().is_some_and(|s| (s.x - p.x).hypot(s.y - p.y) >= 2.)
            && STRIP.get()
            && RIMMED.with_borrow(|r| r.as_ref().is_some_and(|r| r.look(m) == Seen::Gone))
        {
            tell(CardEvent::Released);
        }
        pressed(down);
    });
    // The windows of this program are ordinary ones as well, and presses on them are only told in another way.
    let ours = RcBlock::new(move |e: std::ptr::NonNull<NSEvent>| {
        pressed(is_down(e));
        e.as_ptr()
    });
    let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp;
    CLICKS.with_borrow_mut(|c| {
        if c.is_empty() {
            c.extend(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block));
            // SAFETY: the block hands every event back as it is.
            c.extend(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &ours) });
        }
    });
}
/// The picture takes the place of the window at once, before anybody sees that it was covered.
fn stand_in(m: MainThreadMarker) {
    let Some(home) = HOME.with(Cell::get) else { return };
    let (panel, _, picture) = card(m);
    renew(&picture, from_appkit(home, m));
    whole(true);
    panel.orderFrontRegardless();
}

/// Notices a click on anything else as long as the card is out. Only where it was: a press that pulls something along
/// may be on its way into the card, and menus, the menu bar and the Dock belong to nobody.
fn look_elsewhere(m: MainThreadMarker, on: bool) {
    thread_local! {
        static LOOK: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
        static DOWN: Cell<Option<NSPoint>> = const { Cell::new(None) };
    }
    if !on {
        if let Some(l) = LOOK.take() {
            // SAFETY: what the monitor call below answered.
            unsafe { NSEvent::removeMonitor(&l) };
        }
        return;
    }
    if LOOK.with_borrow(Option::is_some) {
        return;
    }
    let block = RcBlock::new(move |e: std::ptr::NonNull<NSEvent>| {
        let p = NSEvent::mouseLocation();
        // SAFETY: valid for the call.
        if unsafe { e.as_ref() }.r#type() == NSEventType::LeftMouseDown {
            let (x, y) = crate::push::point(m, p);
            let hit = crate::windows::under(x, y);
            let elsewhere = is_elsewhere(hit, TARGET.with(Cell::get), HOME.with(Cell::get), p);
            DOWN.set(elsewhere.then_some(p));
        } else if DOWN.take().is_some_and(|d| (d.x - p.x).hypot(d.y - p.y) < 4.0) {
            tell(CardEvent::Elsewhere);
        }
    });
    let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp;
    LOOK.set(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block));
}
/// `hit` is the app and the level of what lies under the pointer; nothing there is the desktop.
fn is_elsewhere(hit: Option<(i32, i64)>, card: i32, home: Option<NSRect>, p: NSPoint) -> bool {
    let inside = home.is_some_and(|h| {
        (h.origin.x..h.origin.x + h.size.width).contains(&p.x)
            && (h.origin.y..h.origin.y + h.size.height).contains(&p.y)
    });
    !inside && hit.is_none_or(|(pid, level)| pid != card && level < 20)
}
#[test]
fn only_other_windows_and_the_desktop_send_the_card_away() {
    let home = Some(NSRect::new(NSPoint::new(900.0, 30.0), NSSize::new(370.0, 700.0)));
    let (far, on) = (NSPoint::new(300.0, 300.0), NSPoint::new(1000.0, 300.0));
    assert!(is_elsewhere(Some((7, 0)), 5, home, far) && is_elsewhere(None, 5, home, far));
    // Its own second window or menu, the menu bar, a menu, the Dock, the card itself.
    for hit in [(5, 0), (5, 101), (9, 24), (9, 101), (9, 20)] {
        assert!(!is_elsewhere(Some(hit), 5, home, far), "{hit:?}");
    }
    assert!(!is_elsewhere(Some((7, 0)), 5, home, on));
}

/// The rim goes around the card where that is now.
fn rim(m: MainThreadMarker) {
    let Some((card, edge)) = hanging(m) else { return bare() };
    RIMMED.with_borrow_mut(|r| {
        if r.as_ref().is_none_or(|r| r.card != card || r.edge != edge) {
            if let Some(old) = r.replace(Rim::new(m, card, edge)) {
                old.window.orderOut(None);
            }
        }
        if let Some(r) = r {
            r.show(true, 0.0);
        }
    });
    if !MINDED.replace(true) {
        let (gone, below) = (Cell::new(0), Cell::new(0));
        watch_clicks(m);
        every(0.25, move || {
            let now = RIMMED.with_borrow(|r| {
                r.as_ref().map(|r| {
                    let now = r.look(m);
                    // Covered by another app it is put on top again right away, so the rim need not go for that.
                    r.show(matches!(now, Seen::Whole | Seen::Below), 0.1);
                    now
                })
            });
            let held = NSEvent::pressedMouseButtons() != 0;
            gone.set(if now == Some(Seen::Gone) && !held { gone.get() + 1 } else { 0 });
            // Closed, hidden or put into the Dock: the system does not always say so.
            if gone.get() == 4 {
                tell(CardEvent::Ended);
            }
            below.set(if now == Some(Seen::Below) && !held { below.get() + 1 } else { 0 });
            if below.get() == 1 {
                stand_in(m);
                tell(CardEvent::Below);
            }
            if now.is_none() {
                CLICKS.with_borrow_mut(|c| {
                    for c in c.drain(..) {
                        // SAFETY: what the monitor call below answered.
                        unsafe { NSEvent::removeMonitor(&c) };
                    }
                });
            }
            MINDED.set(now.is_some());
            now.is_some()
        });
    }
}
/// What the buttons at the side offer from now on.
pub fn tools(many: bool, wide: bool) -> AppResult<()> {
    on_main(move |m| {
        if TOOLS.replace((many, wide)) != (many, wide) && RIMMED.with_borrow(Option::is_some) {
            bare();
            rim(m);
        }
    })
}
/// The window has another size or place now, and the card with it.
pub fn reframe(at: Rect) -> AppResult<()> {
    on_main(move |m| {
        let home = to_appkit(&at, m);
        HOME.with(|h| h.set(Some(home)));
        let (panel, view, picture) = card(m);
        if STRIP.with(Cell::get) {
            whole(false);
        } else {
            panel.setFrame_display(home, true);
            layout(&view, &picture, home.size);
        }
        rim(m);
    })
}
/// Without a rim, at once.
fn bare() {
    if let Some(r) = RIMMED.take() {
        r.window.orderOut(None);
    }
}

/// The card, as `drip` knows it.
const KEY: isize = 4;
/// Out of the edge as a drop and back into it, like everything else. It never lets go of the edge.
fn way(m: MainThreadMarker, home: NSRect) -> Option<Way> {
    let card = from_appkit(home, m);
    let edge = EDGE.with(Cell::get);
    let (window, radius) = if hanging(m).is_some() { (outer(&card, edge), CORNER) } else { (card, RADIUS) };
    Some(Way {
        screen: screen_of(m, &card)?,
        side: if edge == Edge::Right { Side::Right } else { Side::Left },
        at: card.y + card.h / 2.0,
        window,
        radius,
        ground: [0.0; 3],
        glow: Some(Glow { hue: Hue::Sky, at: (0.3, 0.2), reach: (1.1, 0.6), rest: 0.42 }),
        level: NSFloatingWindowLevel + 1,
        key: KEY,
    })
}

/// Moves the card in from the edge and waits until it rests.
pub fn slide_in(keyboard: bool, reduce: bool) -> AppResult<()> {
    let (tx, rx) = channel();
    on_main(move |m| {
        look_elsewhere(m, true);
        let (Some(p), Some(home)) = (CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())), HOME.with(Cell::get))
        else {
            return;
        };
        let turn = MOVE.with(|m| {
            m.set(m.get() + 1);
            m.get()
        });
        let reduce = reduced(reduce);
        let falls = !reduce && (!p.isVisible() || drip::on_its_way(KEY).is_some());
        if let Some(way) = way(m, home).filter(|_| falls) {
            let show = move || {
                // Something else has happened to the card since then.
                if MOVE.with(Cell::get) != turn {
                    return;
                }
                p.setFrame_display(home, true);
                p.setAlphaValue(1.0);
                if keyboard {
                    p.makeKeyAndOrderFront(None);
                } else {
                    p.orderFrontRegardless();
                }
                p.invalidateShadow();
                rim(m);
                let _ = tx.send(());
            };
            drip::come(m, way, None, reduce, show, || {});
            return;
        }
        if !p.isVisible() {
            p.setFrame_display(if reduce { home } else { outside(home, EDGE.with(Cell::get)) }, true);
            p.setAlphaValue(if reduce { 0.0 } else { 1.0 });
        }
        if keyboard {
            p.makeKeyAndOrderFront(None);
        } else {
            p.orderFrontRegardless();
        }
        p.invalidateShadow();
        animate(&p, home, 1.0, if reduce { 0.08 } else { 0.28 }, [0.2, 0.78, 0.2, 1.0], move || {
            rim(m);
            let _ = tx.send(());
        });
    })?;
    let _ = rx.recv_timeout(Duration::from_millis(900));
    Ok(())
}

pub fn slide_out(reduce: bool) -> AppResult<()> {
    let (tx, rx) = channel();
    on_main(move |m| {
        look_elsewhere(m, false);
        let (Some(p), Some(home)) = (CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())), HOME.with(Cell::get))
        else {
            return;
        };
        if !p.isVisible() {
            return;
        }
        let turn = MOVE.with(|m| {
            m.set(m.get() + 1);
            m.get()
        });
        let reduce = reduced(reduce);
        if let Some(way) = way(m, home).filter(|_| !reduce) {
            let panel = p.clone();
            drip::go(m, way, None, reduce, move || {
                if MOVE.with(Cell::get) == turn {
                    panel.orderOut(None);
                    bare();
                }
                let _ = tx.send(());
            });
            return;
        }
        bare();
        let (to, alpha) = if reduce { (p.frame(), 0.0) } else { (outside(home, EDGE.with(Cell::get)), 1.0) };
        let panel = p.clone();
        animate(&p, to, alpha, if reduce { 0.06 } else { 0.2 }, [0.4, 0.0, 1.0, 1.0], move || {
            if MOVE.with(Cell::get) == turn {
                panel.orderOut(None);
            }
            let _ = tx.send(());
        });
    })?;
    let _ = rx.recv_timeout(Duration::from_millis(900));
    Ok(())
}

/// Switches between the whole card and just its handle.
fn whole(on: bool) {
    STRIP.with(|s| s.set(!on));
    let (Some((panel, view, picture)), Some(home)) = (
        CARD.with_borrow(|c| c.as_ref().map(|c| (c.panel.clone(), c.view.clone(), c.picture.clone()))),
        HOME.with(Cell::get),
    ) else {
        return;
    };
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    picture.setHidden(!on);
    if let Some(root) = view.layer() {
        let back = if on { NSColor::windowBackgroundColor() } else { NSColor::clearColor() };
        root.setBackgroundColor(Some(&back.CGColor()));
    }
    CATransaction::commit();
    let frame = if on {
        home
    } else {
        let size = NSSize::new(76.0, HANDLE - 2.0);
        NSRect::new(
            NSPoint::new(
                home.origin.x + (home.size.width - size.width) / 2.0,
                home.origin.y + home.size.height - size.height,
            ),
            size,
        )
    };
    panel.setHasShadow(on);
    panel.setAlphaValue(1.0);
    panel.setFrame_display(frame, true);
    layout(&view, &picture, frame.size);
    if on {
        panel.invalidateShadow();
    }
}

/// A picture of a window as it is now, also where others cover it.
fn still(pid: i32, at: Rect) -> Option<CFRetained<CGImage>> {
    type Make = unsafe extern "C" fn(CGRect, &CFArray, u32) -> *mut CGImage;
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
    }
    /// Look in everything that is loaded.
    const ANYWHERE: *mut c_void = -2isize as *mut c_void;
    /// Without the shadow, in all its pixels.
    const PLAIN: u32 = 1 | 8;
    // Newer systems no longer promise this function, so it is asked for by name.
    // SAFETY: a plain look-up; the type is the documented one.
    let make = unsafe {
        let f = dlsym(ANYWHERE, c"CGWindowListCreateImageFromArray".as_ptr());
        (!f.is_null()).then(|| std::mem::transmute::<*mut c_void, Make>(f))?
    };
    let number = crate::windows::number_of(pid, &at)?;
    let mut ids = [number as usize as *const c_void];
    // SAFETY: the array holds a plain window number, as this function wants it, and no callbacks for it. What it answers
    // is ours to release.
    unsafe {
        let ids = CFArray::new(None, ids.as_mut_ptr(), 1, std::ptr::null())?;
        let all = CGRect::new(CGPoint::new(f64::INFINITY, f64::INFINITY), CGSize::new(0.0, 0.0));
        std::ptr::NonNull::new(make(all, &ids, PLAIN)).map(|i| CFRetained::from_raw(i))
    }
}

/// The card shows what is in the window at a place now. While the window itself was in front nothing was looked at, so the
/// last picture may be old: an empty card is better than one of long ago.
fn renew(picture: &CALayer, at: Rect) {
    let image = still(TARGET.with(Cell::get), at);
    let new = image.as_deref().map(|i| {
        // SAFETY: a layer accepts a CGImage as its contents and keeps its own reference.
        unsafe { &*std::ptr::from_ref::<CGImage>(i).cast::<AnyObject>() }
    });
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    // SAFETY: as above, or nothing.
    unsafe { picture.setContents(new) };
    picture.setContentsGravity(&NSString::from_str("resize"));
    CATransaction::commit();
}

/// Puts the card exactly over the real window at once.
pub fn cover(at: Rect) -> AppResult<()> {
    on_main(move |mtm| {
        let (panel, _, picture) = card(mtm);
        renew(&picture, at);
        MOVE.with(|m| m.set(m.get() + 1));
        HOME.with(|h| h.set(Some(to_appkit(&at, mtm))));
        whole(true);
        panel.orderFrontRegardless();
        rim(mtm);
    })
}

/// The keyboard goes to the card, which hands everything on to the app.
pub fn take_keys() -> AppResult<()> {
    on_main(|_| {
        if let Some(p) = CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())) {
            p.makeKeyAndOrderFront(None);
        }
    })
}

/// The real window is in front now: only the handle stays, so it can still be pushed away.
pub fn step_aside() -> AppResult<()> {
    on_main(|_| {
        MOVE.with(|m| m.set(m.get() + 1));
        whole(false);
    })
}

pub fn remove() -> AppResult<()> {
    on_main(|m| {
        look_elsewhere(m, false);
        MOVE.with(|m| m.set(m.get() + 1));
        whole(true);
        bare();
        if let Some(p) = CARD.with_borrow(|c| c.as_ref().map(|c| c.panel.clone())) {
            p.orderOut(None);
        }
    })
}

/// The whole card, not just its handle.
pub fn is_visible() -> bool {
    on_main(|_| CARD.with_borrow(|c| c.as_ref().is_some_and(|c| c.panel.isVisible()) && !STRIP.with(Cell::get)))
        .unwrap_or(false)
}

/// Whether the card has the keyboard. It takes it without its program coming to the front.
#[cfg(feature = "probe")]
pub fn has_keys() -> bool {
    on_main(|_| CARD.with_borrow(|c| c.as_ref().is_some_and(|c| c.panel.isKeyWindow()))).unwrap_or(false)
}

/// A real click at a point of the screen, for repeating the press that brought the window forward.
pub fn click(x: f64, y: f64, count: i64) -> AppResult<()> {
    use objc2_core_graphics::{CGEventField, CGEventTapLocation, CGEventType, CGMouseButton};
    for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
        let e = CGEvent::new_mouse_event(None, kind, CGPoint::new(x, y), CGMouseButton::Left)
            .ok_or_else(|| AppError::internal("클릭을 전달하지 못했습니다."))?;
        CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventClickState, count);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        std::thread::sleep(Duration::from_millis(12));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rim_is_only_there_with_its_window_on_top() {
        let card = Rect::new(900.0, 60.0, 380.0, 700.0);
        let rim = outer(&card, Edge::Right);
        assert_eq!((rim.x, rim.w, rim.y, rim.h), (894.0, 386.0, 54.0, 712.0));
        let (ours, beside, dialog) =
            ((7, card), (8, Rect::new(0.0, 25.0, 800.0, 700.0)), Rect::new(850.0, 200.0, 300.0, 200.0));
        assert_eq!(seen(&[beside, ours], 7, &card, &rim), Seen::Whole);
        // A question of the same app, or a window of another one, that is wider than the card.
        assert_eq!(seen(&[(7, dialog), ours], 7, &card, &rim), Seen::Covered);
        assert_eq!(seen(&[(8, dialog), ours], 7, &card, &rim), Seen::Below);
        // A piece in the title bar is part of the window, but only one of its own.
        let piece = Rect::new(card.x + 8.0, card.y + 4.0, 52.0, 20.0);
        assert_eq!(seen(&[(7, piece), ours], 7, &card, &rim), Seen::Whole);
        assert_eq!(seen(&[(8, piece), ours], 7, &card, &rim), Seen::Below);
        // Closed, or moved away; the same place with another app's window in it is no comfort.
        assert_eq!(seen(&[beside], 7, &card, &rim), Seen::Gone);
        assert_eq!(seen(&[(8, card)], 7, &card, &rim), Seen::Gone);
        assert_eq!(seen(&[(7, Rect { x: 700.0, ..card })], 7, &card, &rim), Seen::Gone);
    }
}
