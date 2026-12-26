//! Pictures of the screen. A part of it is chosen with the pointer, comes off the screen as a drop, flows into the edge
//! at the lower right and hangs there as a small card: to be pulled into another app, copied, saved or drawn on.
//!
//! The picture is taken by the system's own `screencapture`, so the system decides what may be seen. Nothing is taken
//! before the person has let go of the button, and nothing is kept here longer than the card is there.

use crate::blob::{
    self, animate, every, follow, quietly, Arm, Body, Form, Motion, Pull, Side, Stage, CALM, CORNER, LIVELY,
};
use crate::displays::from_appkit;
use crate::drip::{self, Drop};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSCursor, NSEvent, NSFont, NSImage, NSPanel, NSResponder, NSScreen, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGMutablePath, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSData, NSObject, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{kCAFillRuleEvenOdd, CALayer, CAShapeLayer, CATextLayer};
use ol_core::window::Rect;
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// What was chosen, in points from the upper left of the main screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Area(Rect),
    Window(u32, Rect),
}
impl Part {
    pub fn rect(self) -> Rect {
        match self {
            Self::Area(r) | Self::Window(_, r) => r,
        }
    }
}

// ---- choosing -------------------------------------------------------------------------------------------------------

type Chosen = Rc<dyn Fn(Option<Part>)>;

/// Less than this is a click, and means the window under it.
const CLICK: f64 = 5.0;

/// The part between where the button went down and where the pointer is, inside the screen, on whole points.
fn between(a: NSPoint, b: NSPoint, size: NSSize) -> Rect {
    let clean = |v: f64, most: f64| v.clamp(0.0, most).round();
    let (x0, x1) = (clean(a.x.min(b.x), size.width), clean(a.x.max(b.x), size.width));
    let (y0, y1) = (clean(a.y.min(b.y), size.height), clean(a.y.max(b.y), size.height));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

struct VeilState {
    screen: Rect,
    scale: f64,
    chosen: Chosen,
    from: Cell<Option<NSPoint>>,
    /// Moved as a whole while the space bar is down.
    hold: Cell<Option<NSPoint>>,
    under: Cell<Option<(u32, Rect)>>,
    shade: Retained<CAShapeLayer>,
    line: Retained<CAShapeLayer>,
    cross: Retained<CAShapeLayer>,
    plate: Retained<CALayer>,
    text: Retained<CATextLayer>,
}

define_class!(
    // SAFETY: NSView is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = VeilState]
    struct Veil;

    impl Veil {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::crosshairCursor());
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            self.point(self.at(e));
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            self.ivars().from.set(Some(self.at(e)));
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            let (s, p) = (self.ivars(), self.at(e));
            let Some(mut from) = s.from.get() else { return };
            if let Some(last) = s.hold.replace(s.hold.get().map(|_| p)) {
                from = NSPoint::new(from.x + p.x - last.x, from.y + p.y - last.y);
                s.from.set(Some(from));
            }
            self.draw(Some(between(from, p, self.bounds().size)), true);
            self.follow(p);
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            let s = self.ivars();
            let Some(from) = s.from.take() else { return };
            let r = between(from, self.at(e), self.bounds().size);
            let part = if r.w < CLICK && r.h < CLICK {
                s.under.get().map(|(id, r)| Part::Window(id, r))
            } else if r.w < 1.0 || r.h < 1.0 {
                None
            } else {
                Some(Part::Area(Rect::new(s.screen.x + r.x, s.screen.y + r.y, r.w, r.h)))
            };
            if part.is_some() {
                (s.chosen)(part);
            } else {
                self.point(self.at(e));
            }
        }
        #[unsafe(method(rightMouseDown:))]
        fn right(&self, _e: &NSEvent) {
            (self.ivars().chosen)(None);
        }
        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) {
            let s = self.ivars();
            match e.keyCode() {
                // Escape leaves everything as it was.
                53 => (s.chosen)(None),
                49 if s.from.get().is_some() && s.hold.get().is_none() => {
                    s.hold.set(Some(self.convertPoint_fromView(e.locationInWindow(), None)));
                }
                36 | 76 => (s.chosen)(Some(Part::Area(s.screen))),
                _ => {}
            }
        }
        #[unsafe(method(keyUp:))]
        fn key_up(&self, e: &NSEvent) {
            if e.keyCode() == 49 {
                self.ivars().hold.set(None);
            }
        }
    }
);

impl Veil {
    fn new(m: MainThreadMarker, screen: Rect, scale: f64, chosen: Chosen) -> Retained<Self> {
        let size = NSSize::new(screen.w, screen.h);
        let shape = || {
            let l = CAShapeLayer::new();
            l.setFrame(NSRect::new(NSPoint::ZERO, size));
            l.setContentsScale(scale);
            l
        };
        let (shade, line, cross) = (shape(), shape(), shape());
        // SAFETY: a constant of the framework.
        shade.setFillRule(unsafe { kCAFillRuleEvenOdd });
        shade.setFillColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.3).CGColor()));
        for (l, wide, alpha) in [(&line, 1.0, 1.0), (&cross, 1.0, 0.55)] {
            l.setFillColor(None);
            l.setLineWidth(wide);
            l.setStrokeColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, alpha).CGColor()));
        }
        let plate = CALayer::new();
        plate.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        plate.setCornerRadius(11.0);
        plate.setHidden(true);
        let text = CATextLayer::new();
        text.setContentsScale(scale);
        text.setFontSize(12.0);
        // SAFETY: a font is what this property takes.
        unsafe {
            let font: Retained<NSFont> = NSFont::monospacedDigitSystemFontOfSize_weight(12.0, 0.3);
            let font: &AnyObject = &font;
            let _: () = msg_send![&*text, setFont: font];
            text.setAlignmentMode(objc2_quartz_core::kCAAlignmentCenter);
        }
        plate.addSublayer(&text);
        let state = VeilState {
            screen,
            scale,
            chosen,
            from: Cell::new(None),
            hold: Cell::new(None),
            under: Cell::new(None),
            shade,
            line,
            cross,
            plate,
            text,
        };
        let this = Self::alloc(m).set_ivars(state);
        // SAFETY: NSView's designated initialiser.
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, size)] };
        v.setWantsLayer(true);
        let holder = CALayer::new();
        holder.setFrame(NSRect::new(NSPoint::ZERO, size));
        if let Some(root) = v.layer() {
            root.addSublayer(&holder);
        }
        let s = v.ivars();
        for l in [&s.shade, &s.cross, &s.line] {
            holder.addSublayer(l);
        }
        holder.addSublayer(&s.plate);
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = &v;
        // SAFETY: the owner answers mouseMoved: and lives as long as its own tracking area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        v.addTrackingArea(&area);
        v
    }
    fn at(&self, e: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(e.locationInWindow(), None)
    }
    /// Nothing chosen yet: the window below the pointer is what a click would take.
    fn point(&self, p: NSPoint) {
        let s = self.ivars();
        let under = window_at(s.screen.x + p.x, s.screen.y + p.y);
        s.under.set(under);
        let shown = under.map(|(_, r)| {
            let a = NSPoint::new(r.x - s.screen.x, r.y - s.screen.y);
            between(a, NSPoint::new(a.x + r.w, a.y + r.h), self.bounds().size)
        });
        self.draw(shown, false);
        self.follow(p);
    }
    fn follow(&self, p: NSPoint) {
        let (s, size) = (self.ivars(), self.bounds().size);
        let path = CGMutablePath::new();
        let t = std::ptr::null();
        let (x, y) = (p.x.round() + 0.5, p.y.round() + 0.5);
        // SAFETY: a live path and no transform.
        unsafe {
            for (a, b) in [((x, 0.0), (x, size.height)), ((0.0, y), (size.width, y))] {
                CGMutablePath::move_to_point(Some(&path), t, a.0, a.1);
                CGMutablePath::add_line_to_point(Some(&path), t, b.0, b.1);
            }
        }
        // While something is being drawn the lines would only be in the way.
        let hidden = s.from.get().is_some();
        quietly(|| {
            s.cross.setPath(Some(&path));
            s.cross.setHidden(hidden);
        });
    }
    fn draw(&self, r: Option<Rect>, measured: bool) {
        let (s, all) = (self.ivars(), self.bounds());
        let (shade, line) = (CGMutablePath::new(), CGMutablePath::new());
        let t = std::ptr::null();
        // SAFETY: live paths and no transform.
        unsafe {
            CGMutablePath::add_rect(Some(&shade), t, all);
            if let Some(r) = r {
                let at = NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h));
                CGMutablePath::add_rect(Some(&shade), t, at);
                let around = NSRect::new(NSPoint::new(r.x - 0.5, r.y - 0.5), NSSize::new(r.w + 1.0, r.h + 1.0));
                CGMutablePath::add_rect(Some(&line), t, around);
            }
        }
        quietly(|| {
            s.shade.setPath(Some(&shade));
            s.line.setPath(Some(&line));
            let label = r.filter(|_| measured);
            s.plate.setHidden(label.is_none());
            let Some(r) = label else { return };
            // In pixels, as the picture will have them.
            let words = format!("{:.0} × {:.0}", r.w * s.scale, r.h * s.scale);
            let wide = 18.0 + 7.4 * words.chars().count() as f64;
            let text: &AnyObject = &NSString::from_str(&words);
            // SAFETY: a string is what this property takes.
            unsafe { s.text.setString(Some(text)) };
            let x = (r.x + r.w - wide).clamp(6.0, (all.size.width - wide - 6.0).max(6.0));
            // Below the part, or inside it at the foot of the screen.
            let below = r.y + r.h + 8.0;
            let y = if below + 28.0 < all.size.height { below } else { r.y + r.h - 30.0 };
            s.plate.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(wide, 22.0)));
            s.text.setFrame(NSRect::new(NSPoint::new(0.0, 3.0), NSSize::new(wide, 17.0)));
        });
    }
}

define_class!(
    // SAFETY: only a query is overridden; the class adds no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct VeilPanel;

    impl VeilPanel {
        /// For Escape. The app the person works in stays in front.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

thread_local! {
    static VEILS: RefCell<Vec<Retained<VeilPanel>>> = const { RefCell::new(Vec::new()) };
}

/// The topmost ordinary window at a point that is not ours, and where it is.
fn window_at(x: f64, y: f64) -> Option<(u32, Rect)> {
    type Dict = CFDictionary<CFString, CFType>;
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let list = CGWindowListCopyWindowInfo(options, 0)?;
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<CFArray<Dict>> = unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &Dict, key: &str| d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_f64();
    let us = f64::from(std::process::id());
    list.iter().find_map(|d| {
        if number(&d, "kCGWindowLayer") != Some(0.0) || number(&d, "kCGWindowOwnerPID") == Some(us) {
            return None;
        }
        let b = d.get(&CFString::from_str("kCGWindowBounds"))?;
        // SAFETY: documented to be a dictionary with CFString keys and CFNumber values.
        let b: &Dict = unsafe { &*std::ptr::from_ref(b.downcast_ref::<CFDictionary>()?).cast() };
        let r = Rect::new(number(b, "X")?, number(b, "Y")?, number(b, "Width")?, number(b, "Height")?);
        let on = (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y);
        (on && r.w > 40.0 && r.h > 40.0).then_some((number(&d, "kCGWindowNumber")? as u32, r))
    })
}

fn no_access() -> AppError {
    AppError::new(
        ErrorCode::PermissionDenied,
        "스크린샷을 찍으려면 시스템 설정 > 개인정보 보호 및 보안 > 화면 기록에서 Operating Layer를 켜고 앱을 다시 여세요.",
    )
}
/// Whether the system lets this app see the screen. Asks for it the first time.
pub fn allowed() -> AppResult<()> {
    // SAFETY: documented calls without arguments.
    if unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() } {
        Ok(())
    } else {
        Err(no_access())
    }
}

/// Lets the person choose a part of a screen. `chosen` gets nothing when it was called off.
pub fn choose(m: MainThreadMarker, chosen: impl Fn(Option<Part>) + 'static) {
    if VEILS.with_borrow(|v| !v.is_empty()) {
        return;
    }
    let chosen: Chosen = {
        let once = Cell::new(false);
        Rc::new(move |p| {
            if !once.replace(true) {
                stop();
                chosen(p);
            }
        })
    };
    let pointer = NSEvent::mouseLocation();
    for s in NSScreen::screens(m) {
        let frame = s.frame();
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: the designated initialiser with plain values.
        let w: Retained<VeilPanel> = unsafe {
            msg_send![VeilPanel::alloc(m), initWithContentRect: frame, styleMask: style,
                backing: NSBackingStoreType::Buffered, defer: true]
        };
        // SAFETY: released by us, not by AppKit.
        unsafe { w.setReleasedWhenClosed(false) };
        // Over everything, the menu bar and the Dock as well.
        w.setLevel(1000);
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        w.setHidesOnDeactivate(false);
        w.setCanHide(false);
        w.setOpaque(false);
        w.setHasShadow(false);
        w.setBackgroundColor(Some(&NSColor::clearColor()));
        w.setAcceptsMouseMovedEvents(true);
        let veil = Veil::new(m, from_appkit(frame, m), s.backingScaleFactor(), chosen.clone());
        w.setContentView(Some(&veil));
        w.setFrame_display(frame, true);
        w.orderFrontRegardless();
        let here = (frame.origin.x..=frame.origin.x + frame.size.width).contains(&pointer.x)
            && (frame.origin.y..=frame.origin.y + frame.size.height).contains(&pointer.y);
        if here {
            w.makeKeyWindow();
            w.makeFirstResponder(Some(&veil));
            veil.point(NSPoint::new(pointer.x - frame.origin.x, frame.origin.y + frame.size.height - pointer.y));
        } else {
            veil.draw(None, false);
        }
        VEILS.with_borrow_mut(|v| v.push(w));
    }
    if VEILS.with_borrow(Vec::is_empty) {
        chosen(None);
    }
}
/// Ends choosing without an answer.
pub fn stop() {
    for w in VEILS.take() {
        w.orderOut(None);
    }
}

/// Takes the picture. Not on the main thread: the system needs a moment.
pub fn take(part: Part, to: &Path) -> AppResult<()> {
    let fail = || AppError::internal("화면을 찍지 못했습니다.");
    let mut c = std::process::Command::new("/usr/sbin/screencapture");
    c.args(["-x", "-t", "png"]);
    match part {
        Part::Area(r) => c.arg(format!("-R{},{},{},{}", r.x, r.y, r.w, r.h)),
        // Without the shadow: it is not part of the window.
        Part::Window(id, _) => c.arg("-o").arg(format!("-l{id}")),
    };
    let done = c.arg(to).status().map_err(|_| fail())?;
    if done.success() && to.is_file() {
        Ok(())
    } else {
        Err(fail())
    }
}
/// The whole screen the pointer is on.
pub fn screen_in_use(m: MainThreadMarker) -> Option<Part> {
    let p = NSEvent::mouseLocation();
    let all = NSScreen::screens(m);
    let on = all.iter().map(|s| s.frame()).find(|f| {
        (f.origin.x..=f.origin.x + f.size.width).contains(&p.x)
            && (f.origin.y..=f.origin.y + f.size.height).contains(&p.y)
    });
    on.map(|f| Part::Area(from_appkit(f, m)))
}
/// Puts a picture on the clipboard.
pub fn copy(png: &[u8]) -> AppResult<()> {
    let board = crate::clipboard::board();
    board.clearContents();
    // SAFETY: a constant of the framework.
    let kind = unsafe { objc2_app_kit::NSPasteboardTypePNG };
    if board.setData_forType(Some(&NSData::with_bytes(png)), kind) {
        Ok(())
    } else {
        Err(AppError::internal("클립보드에 복사하지 못했습니다."))
    }
}
/// Puts words read from a picture on the clipboard.
pub fn copy_text(text: &str) -> AppResult<()> {
    let board = crate::clipboard::board();
    board.clearContents();
    // SAFETY: a constant of the framework.
    let kind = unsafe { objc2_app_kit::NSPasteboardTypeString };
    if board.setString_forType(&NSString::from_str(text), kind) {
        Ok(())
    } else {
        Err(AppError::internal("클립보드에 복사하지 못했습니다."))
    }
}
/// Where the system puts its own screenshots.
pub fn folder() -> Option<std::path::PathBuf> {
    // A test leaves nothing on the person's desktop.
    #[cfg(feature = "probe")]
    if let Some(dir) = std::env::var_os("OL_TEST_FOLDER") {
        return Some(dir.into());
    }
    let c = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "com.apple.screencapture", "location"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    let chosen = c.map(|s| s.strip_prefix("~/").map_or_else(|| s.clone().into(), |r| home.join(r)));
    chosen.filter(|p: &std::path::PathBuf| p.is_dir()).or_else(|| Some(home.join("Desktop")).filter(|p| p.is_dir()))
}

// ---- the card -------------------------------------------------------------------------------------------------------

/// What can be done with a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Copy,
    Text,
    Draw,
    Save,
    Close,
    /// Somebody took the file.
    Taken,
    /// It went back into the edge by itself.
    Gone,
}
pub type Listener = Arc<dyn Fn(Wish) + Send + Sync>;

const TOOLS: [(Wish, &str); 5] =
    [(Wish::Draw, "pen"), (Wish::Text, "letter"), (Wish::Copy, "stack"), (Wish::Save, "down"), (Wish::Close, "close")];
const PAD: f64 = 8.0;
const TRAY: f64 = 34.0;
/// Picture in the card, at most and at least.
const MOST: (f64, f64) = (216.0, 150.0);
const LEAST: (f64, f64) = (170.0, 64.0);
/// Room of the stage: the tallest card with its hollows.
const ROOM: (f64, f64) = (262.0, 300.0);
/// Above the lower end of the screen.
const FOOT: f64 = 96.0;
/// Seconds until it goes back by itself while nobody looks at it.
const STAY: f64 = 9.0;

/// How large the picture is shown: whole, never larger than it is, and wide enough for the tools.
fn shown(w: f64, h: f64) -> (f64, f64) {
    let k = (MOST.0 / w).min(MOST.1 / h).min(1.0);
    ((w * k).max(LEAST.0), (h * k).max(LEAST.1))
}

struct Card {
    stage: Stage,
    size: (f64, f64),
    picture: Retained<CALayer>,
    tray: Retained<CALayer>,
    marks: Vec<Retained<CALayer>>,
    done: Retained<CALayer>,
    left: Cell<Instant>,
    open: Cell<bool>,
    going: Cell<bool>,
    pulled: Cell<bool>,
    /// Held open or shut, to look at it.
    held: Cell<Option<bool>>,
    listener: Listener,
}
thread_local! {
    static CARD: RefCell<Option<Rc<Card>>> = const { RefCell::new(None) };
    static SPEED: Cell<f32> = const { Cell::new(1.0) };
}

impl Card {
    /// Along the edge the picture always lies at the same place; the tools come out below it.
    fn body(&self, open: bool) -> Body {
        let foot = ROOM.1 - blob::END;
        let long = self.size.1 + 2.0 * PAD + if open { TRAY } else { 0.0 };
        let from = foot - TRAY - self.size.1 - 2.0 * PAD;
        let arm = Arm { at: from + long / 2.0, thick: 0.0, reach: 0.0 };
        Body { from, to: from + long, depth: self.size.0 + 2.0 * PAD, arm }
    }
    /// Where the picture lies in the stage.
    fn place(&self) -> NSRect {
        let b = self.body(false);
        self.stage.rect(b.from + PAD, PAD, self.size.1, self.size.0)
    }
    fn unfold(&self, open: bool) {
        if self.open.replace(open) == open || self.going.get() {
            return;
        }
        self.stage.bend(self.body(open), if open { LIVELY } else { CALM });
        quietly(|| self.tray.setOpacity(if open { 1.0 } else { 0.0 }));
        let (from, to) = if open { (0.0, 1.0) } else { (1.0, 0.0) };
        blob::ease(&self.tray, "opacity", from, to, if open { 0.2 } else { 0.1 }, if open { 0.06 } else { 0.0 });
    }
    fn tool_at(&self, x: f64, y: f64) -> Option<usize> {
        self.marks.iter().position(|l| {
            let p = l.position();
            (p.x - x).abs() < 17.0 && (p.y - y).abs() < 17.0
        })
    }
    /// A sign over the picture that something was done.
    fn say(&self, icon: &str) {
        let new = self.stage.icon(icon, 15.0, NSPoint::new(17.0, 17.0));
        // SAFETY: only reads the layers there are.
        for l in unsafe { self.done.sublayers() }.map(|l| l.to_vec()).unwrap_or_default() {
            l.removeFromSuperlayer();
        }
        self.done.addSublayer(&new);
        self.done.removeAllAnimations();
        blob::ease(&self.done, "opacity", 1.0, 0.0, 0.5, 1.1);
        animate(&self.done, "transform.scale", 0.4, 1.0, Motion::Spring(420.0, 22.0), 0.0);
        self.left.set(Instant::now());
    }
    /// Back into the edge. The picture goes along.
    fn leave(self: &Rc<Self>, why: Wish) {
        if self.going.replace(true) {
            return;
        }
        let b = self.body(false);
        let middle = (b.from + b.to) / 2.0;
        let arm = Arm { at: middle, thick: 0.0, reach: 0.0 };
        self.stage.bend(Body { from: middle - 16.0, to: middle + 16.0, depth: 0.0, arm }, CALM);
        self.stage.leave(&self.stage.content, 0.12, 0.9);
        (self.listener)(why);
        let (me, start) = (self.clone(), Instant::now());
        follow(move || {
            if start.elapsed().as_secs_f64() < 0.7 {
                return true;
            }
            me.stage.order(false);
            CARD.with_borrow_mut(|c| {
                if c.as_ref().is_some_and(|c| Rc::ptr_eq(c, &me)) {
                    *c = None;
                }
            });
            false
        });
    }
    /// Looks after the pointer while the card is out: the tools come when it is near, the card goes when it is away.
    fn watch(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        let at = Cell::new(None::<usize>);
        every(0.05, move || {
            let Some(c) = me.upgrade().filter(|c| !c.going.get()) else { return false };
            let on = c.stage.touched();
            if on || c.pulled.get() || c.held.get().is_some() {
                c.left.set(Instant::now());
            }
            c.unfold(c.held.get().unwrap_or(on && !c.pulled.get()));
            let (x, y) = c.stage.pointer();
            let now = if on { c.tool_at(x, y) } else { None };
            if at.replace(now) != now {
                for (i, l) in c.marks.iter().enumerate() {
                    quietly(|| l.setOpacity(if Some(i) == now { 1.0 } else { 0.62 }));
                }
            }
            if c.left.get().elapsed().as_secs_f64() > STAY {
                c.leave(Wish::Gone);
                return false;
            }
            true
        });
    }
}

fn image(png: &[u8]) -> Option<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
}

/// A picture on its way: a drop with the picture in it. It comes off the screen where it was taken, runs to the edge and
/// is caught there.
struct Flight {
    window: Retained<NSPanel>,
    holder: Retained<CALayer>,
    body: Retained<CAShapeLayer>,
    neck: Retained<CAShapeLayer>,
    picture: Retained<CALayer>,
    form: Form<5>,
    thread: Form<5>,
    inside: Form<5>,
}
/// One spring for all of it, so that the picture and its rim stay together.
const FLY: (f64, f64) = (165.0, 24.0);

fn fly(m: MainThreadMarker, contents: &NSImage, from: Rect, to: Rect, screen: Rect, done: impl Fn() + 'static) {
    // Everything between the two and up to the edge.
    let (x0, y0) = ((from.x.min(to.x) - 30.0).max(screen.x), (from.y.min(to.y) - 30.0).max(screen.y));
    let (x1, y1) = (screen.x + screen.w, ((from.y + from.h).max(to.y + to.h) + 30.0).min(screen.y + screen.h));
    let all = Rect::new(x0, y0, x1 - x0, y1 - y0);
    let (window, holder) = drip::overlay(m, &all, 27);
    let place = drip::Place { side: drip::Side::Right, line: all.w };
    let grown = |r: Rect, by: f64| Rect::new(r.x - all.x - by, r.y - all.y - by, r.w + 2.0 * by, r.h + 2.0 * by);
    // The black rim grows while it flies; at the end the drop hangs on the edge like the card.
    let start: Drop = place.drop(&grown(from, 0.0));
    let mut end = place.drop(&grown(to, PAD));
    end[2] = -2.0 * CORNER;
    let bounds = holder.bounds();
    let shape = || {
        let l = CAShapeLayer::new();
        l.setFrame(bounds);
        l.setFillColor(Some(&NSColor::blackColor().CGColor()));
        l
    };
    let f = Rc::new(Flight {
        window,
        holder,
        body: shape(),
        neck: shape(),
        picture: CALayer::new(),
        form: Form::new(start),
        thread: Form::new(start),
        inside: Form::new([0.0; 5]),
    });
    quietly(|| {
        // SAFETY: an image is what the contents of a layer can be.
        unsafe { f.picture.setContents(Some(contents)) };
        f.picture.setMasksToBounds(true);
        for l in [&f.neck, &f.body] {
            f.holder.addSublayer(l);
        }
        f.holder.addSublayer(&f.picture);
    });
    let speed = SPEED.with(Cell::get);
    if (speed - 1.0).abs() > 1e-3 {
        blob::pace(&f.holder, speed);
    }
    let still = [0.0; 5];
    f.form.go(&[&f.body], (start, still), end, Some([FLY; 5]), |d| blob::card(place.body(&d), CORNER.min(12.0 + d[3])));
    let (root, at) = (Cell::new(to.y - all.y + to.h / 2.0), to.y - all.y + to.h / 2.0);
    f.thread.go(&[&f.neck], (start, still), end, Some([FLY; 5]), |d| {
        // It reaches for the edge from not far away.
        place.neck(drip::neck(&d, CORNER, at, 46.0, &root))
    });
    // The picture keeps its distance from the rim: x, y, width, height as it is drawn, and how round.
    let (a, b) = (grown(from, 0.0), grown(to, 0.0));
    let picture = CAShapeLayer::new();
    quietly(|| unsafe { f.picture.setMask(Some(&picture)) });
    f.inside.go(
        &[&picture],
        ([a.x, a.y, a.w, a.h, 0.0], still),
        [b.x, b.y, b.w, b.h, CORNER - PAD],
        Some([FLY; 5]),
        |d| blob::card(NSRect::new(NSPoint::ZERO, NSSize::new(d[2].max(1.0), d[3].max(1.0))), d[4]),
    );
    let middle = |r: Rect| NSPoint::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (p, q) = (middle(a), middle(b));
    quietly(|| {
        f.picture.setBounds(NSRect::new(NSPoint::ZERO, NSSize::new(b.w, b.h)));
        f.picture.setPosition(q);
    });
    let how = Motion::Spring(FLY.0, FLY.1);
    animate(&f.picture, "position.x", p.x, q.x, how, 0.0);
    animate(&f.picture, "position.y", p.y, q.y, how, 0.0);
    animate(&f.picture, "bounds.size.width", a.w, b.w, how, 0.0);
    animate(&f.picture, "bounds.size.height", a.h, b.h, how, 0.0);
    f.window.orderFrontRegardless();
    let begun = Instant::now();
    let told = Cell::new(false);
    follow(move || {
        let t = begun.elapsed().as_secs_f64() * f64::from(speed);
        if t > 0.5 && !told.replace(true) {
            done();
        }
        if t < 0.62 {
            return true;
        }
        f.window.orderOut(None);
        false
    });
}

/// Shows a picture as a card at the lower right of its screen. `from` is where it was taken, for the way there.
#[allow(clippy::too_many_arguments)]
pub fn show(
    m: MainThreadMarker,
    png: &[u8],
    path: String,
    size: (f64, f64),
    from: Option<Rect>,
    screen: Rect,
    reduce: bool,
    listener: Listener,
) {
    if let Some(old) = CARD.take() {
        old.stage.order(false);
    }
    let Some(picture) = image(png) else { return };
    let reduce = crate::panel::reduced(reduce);
    let small = shown(size.0, size.1);
    let foot = ROOM.1 - blob::END;
    let middle = foot - TRAY - PAD - small.1 / 2.0;
    let arm = Arm { at: middle, thick: 0.0, reach: 0.0 };
    let seed = Body { from: middle - 16.0, to: middle + 16.0, depth: 0.0, arm };
    let stage = Stage::new(m, Side::Right, ROOM, seed, Hue::Sky);
    stage.set_reduce(reduce);
    let layer = CALayer::new();
    let tray = CALayer::new();
    let card = Rc::new(Card {
        size: small,
        picture: layer,
        marks: TOOLS
            .iter()
            .enumerate()
            .map(|(i, (_, icon))| {
                let step = small.0 / TOOLS.len() as f64;
                let across = PAD + small.0 - step * (i as f64 + 0.5);
                let l = stage.icon(icon, 14.0, stage.point(foot - TRAY / 2.0 - 3.0, across));
                l.setOpacity(0.62);
                l
            })
            .collect(),
        tray,
        done: CALayer::new(),
        stage,
        left: Cell::new(Instant::now()),
        open: Cell::new(false),
        going: Cell::new(false),
        pulled: Cell::new(false),
        held: Cell::new(None),
        listener,
    });
    quietly(|| {
        let at = card.place();
        card.picture.setFrame(at);
        // SAFETY: an image is what the contents of a layer can be.
        unsafe {
            card.picture.setContents(Some(&picture));
            card.picture.setContentsGravity(objc2_quartz_core::kCAGravityResizeAspectFill);
        }
        card.picture.setMasksToBounds(true);
        blob::smooth_corners(&card.picture, CORNER - PAD);
        card.picture
            .setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.08).CGColor()));
        card.stage.content.addSublayer(&card.picture);
        for l in &card.marks {
            card.tray.addSublayer(l);
        }
        card.tray.setOpacity(0.0);
        card.stage.content.addSublayer(&card.tray);
        let c = NSPoint::new(at.origin.x + at.size.width / 2.0, at.origin.y + at.size.height / 2.0);
        card.done.setBounds(NSRect::new(NSPoint::ZERO, NSSize::new(34.0, 34.0)));
        card.done.setPosition(c);
        card.done.setCornerRadius(17.0);
        card.done.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        card.done.setOpacity(0.0);
        card.stage.content.addSublayer(&card.done);
    });
    card.stage.clip();
    let speed = SPEED.with(Cell::get);
    if (speed - 1.0).abs() > 1e-3 {
        card.stage.slow(speed);
    }
    // The middle of the stage goes where the card's lower end is well above the end of the screen.
    let y = screen.y + screen.h - FOOT - foot + ROOM.1 / 2.0;
    card.stage.arrange(m, &screen, y, ROOM);
    let weak = Rc::downgrade(&card);
    card.stage.on_click(move |x, y| {
        let Some(c) = weak.upgrade() else { return };
        let (x, y) = c.stage.inside(x, y);
        let wish = c.tool_at(x, y).filter(|_| c.open.get()).map_or(Wish::Draw, |i| TOOLS[i].0);
        match wish {
            Wish::Close | Wish::Draw => c.leave(wish),
            w => (c.listener)(w),
        }
    });
    let (weak, thumb) = (Rc::downgrade(&card), picture.clone());
    let there = Rc::downgrade(&card);
    card.stage.on_pull(
        move || {
            weak.upgrade()?.pulled.set(true);
            Some(Pull { path: path.clone(), image: thumb.clone(), size: small })
        },
        move |taken| {
            let Some(c) = there.upgrade() else { return };
            c.pulled.set(false);
            c.left.set(Instant::now());
            if taken {
                c.leave(Wish::Taken);
            }
        },
    );
    card.stage.name("스크린샷");
    CARD.set(Some(card.clone()));
    let at = card.place();
    let at = Rect::new(
        screen.x + screen.w - ROOM.0 + at.origin.x,
        y - ROOM.1 / 2.0 + at.origin.y,
        at.size.width,
        at.size.height,
    );
    let arrive = move |card: &Rc<Card>, flown: bool| {
        card.stage.order(true);
        card.stage.bend(card.body(false), if flown { Motion::Spring(4000.0, 126.0) } else { LIVELY });
        if !flown {
            card.stage.arrive(&card.stage.content, 0.06, 1.0);
        }
        card.left.set(Instant::now());
        card.watch();
        card.say("ok");
    };
    match from.filter(|_| !reduce) {
        Some(from) => fly(m, &picture, from, at, screen, move || arrive(&card, true)),
        None => arrive(&card, false),
    }
}
/// Says on the card that something was done, with the icon for it.
pub fn say(_: MainThreadMarker, icon: &str) {
    CARD.with_borrow(|c| {
        if let Some(c) = c {
            c.say(icon);
        }
    });
}
/// Out of the way while the next picture is taken, and back when that came to nothing. Says whether there is a card.
pub fn aside(_: MainThreadMarker, away: bool) -> bool {
    CARD.with_borrow(|c| c.as_ref().map(|c| c.stage.order(!away)).is_some())
}
pub fn is_out(_: MainThreadMarker) -> bool {
    CARD.with_borrow(Option::is_some)
}
pub fn hide(_: MainThreadMarker) {
    if let Some(c) = CARD.with_borrow(Clone::clone) {
        c.leave(Wish::Gone);
    }
}

#[cfg(feature = "probe")]
pub fn slow(_: MainThreadMarker, speed: f32) {
    SPEED.with(|s| s.set(speed));
    CARD.with_borrow(|c| {
        if let Some(c) = c {
            c.stage.slow(speed);
        }
    });
}
/// The tools as the pointer would bring them out, for a picture.
#[cfg(feature = "probe")]
pub fn unfold(_: MainThreadMarker, open: bool) {
    CARD.with_borrow(|c| {
        if let Some(c) = c {
            c.held.set(Some(open));
        }
    });
}
#[cfg(feature = "probe")]
pub fn veil(_: MainThreadMarker, a: (f64, f64), b: (f64, f64)) {
    VEILS.with_borrow(|v| {
        if let Some(veil) = v.first().and_then(|w| w.contentView()).and_then(|v| v.downcast::<Veil>().ok()) {
            let size = veil.bounds().size;
            veil.draw(Some(between(NSPoint::new(a.0, a.1), NSPoint::new(b.0, b.1), size)), true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_part_is_whole_points_inside_the_screen_whichever_way_it_was_drawn() {
        let size = NSSize::new(1280.0, 800.0);
        let (a, b) = (NSPoint::new(300.4, 200.6), NSPoint::new(100.2, 50.1));
        let r = Rect::new(100.0, 50.0, 200.0, 151.0);
        assert_eq!((between(a, b, size), between(b, a, size)), (r, r));
        let out = between(NSPoint::new(1200.0, 700.0), NSPoint::new(1500.0, 900.0), size);
        assert_eq!(out, Rect::new(1200.0, 700.0, 80.0, 100.0));
    }
    #[test]
    fn a_picture_is_shown_whole_and_has_room_for_its_tools() {
        assert_eq!(shown(1280.0, 800.0), (216.0, 135.0));
        assert_eq!(shown(300.0, 1200.0).1, 150.0);
        // Small ones are not blown up, only their card is not smaller than its tools.
        assert_eq!(shown(40.0, 20.0), LEAST);
        assert!(LEAST.0 / TOOLS.len() as f64 >= 34.0);
        assert!(MOST.1 + 2.0 * PAD + TRAY + 2.0 * blob::END <= ROOM.1 && MOST.0 + 2.0 * PAD <= ROOM.0);
    }
}
