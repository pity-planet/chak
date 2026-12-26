//! Development test of the Backspace feature against the real Finder, on files the test runner made itself.
//! No key is sent unless Finder is in front and exactly those files are selected.

use crate::ax::Element;
use crate::finder::app as finder;
use crate::finder::{path_of, selected};
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventTapLocation};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSString, NSURL};
use ol_core::platform::TrashOutcome;
use ol_core::PlatformAdapter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

fn menu_item(f: &Element, wanted: impl Fn(&Element) -> bool) -> Option<Element> {
    for menu in f.element("AXMenuBar").ok()?.elements("AXChildren").ok()? {
        for list in menu.elements("AXChildren").unwrap_or_default() {
            if let Some(hit) = list.elements("AXChildren").unwrap_or_default().into_iter().find(&wanted) {
                return Some(hit);
            }
        }
    }
    None
}

pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

struct Bench<'a> {
    os: &'a dyn PlatformAdapter,
    finder: Element,
    dir: PathBuf,
    seen: Arc<Mutex<Vec<TrashOutcome>>>,
    out: Vec<Check>,
}

const BACKSPACE: u16 = 51;
const RETURN: u16 = 36;
const ESCAPE: u16 = 53;

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn until(ms: u64, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while !done() {
        if Instant::now() > end {
            return false;
        }
        wait(40);
    }
    true
}

impl Bench<'_> {
    fn file(&self, n: u8) -> PathBuf {
        self.dir.join(format!("ol-fixture-{n}.txt"))
    }
    fn all_present(&self) -> bool {
        (1..=3).all(|n| self.file(n).exists())
    }
    fn focused(&self) -> Option<Element> {
        self.finder.element("AXFocusedUIElement").ok()
    }
    /// Finder is in front and exactly these test files are selected. No key is ever sent otherwise.
    fn ready(&self, want: &[u8]) -> bool {
        self.finder.flag("AXFrontmost").unwrap_or(false)
            && self.focused().is_some_and(|f| {
                let mut got: Vec<_> = selected(&f).iter().filter_map(path_of).collect();
                let mut want: Vec<_> = want.iter().map(|n| self.file(*n)).collect();
                got.sort();
                want.sort();
                !got.is_empty() && got == want
            })
    }
    fn select(&self, which: &[u8]) -> Result<(), String> {
        for _ in 0..3 {
            let urls: Vec<_> = which
                .iter()
                .map(|n| NSURL::fileURLWithPath(&NSString::from_str(&self.file(*n).to_string_lossy())))
                .collect();
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
            if until(2500, || self.ready(which)) {
                return Ok(());
            }
        }
        Err("the test files could not be selected in the front Finder window".into())
    }
    fn view(&self, digit: &str) -> bool {
        menu_item(&self.finder, |m| {
            m.string("AXMenuItemCmdChar").as_deref() == Some(digit) && m.number("AXMenuItemCmdModifiers") == Some(0)
        })
        .is_some_and(|m| m.press("AXPress").is_ok())
    }
    /// Finder's own undo, which puts the files back from the Trash.
    fn undo(&self) -> bool {
        menu_item(&self.finder, |m| {
            m.string("AXMenuItemCmdChar").as_deref() == Some("Z") && m.number("AXMenuItemCmdModifiers") == Some(0)
        })
        .is_some_and(|m| m.press("AXPress").is_ok())
            && until(5000, || self.all_present())
    }
    fn outcomes(&self) -> Vec<TrashOutcome> {
        std::mem::take(&mut *self.seen.lock().unwrap_or_else(PoisonError::into_inner))
    }
    fn check(&mut self, name: &str, ok: bool, detail: String) {
        self.out.push(Check { name: name.into(), ok, detail });
    }
    fn on(&self) -> Result<(), String> {
        let seen = self.seen.clone();
        self.os
            .start_backspace(Arc::new(move |o| seen.lock().unwrap_or_else(PoisonError::into_inner).push(o)))
            .map_err(|e| e.to_string())
    }

    fn moves(&mut self, name: &str, which: &[u8]) -> Result<(), String> {
        self.select(which)?;
        wait(350);
        self.outcomes();
        if !self.ready(which) {
            return Err(format!("{name}: selection changed before the key"));
        }
        let t = Instant::now();
        press(BACKSPACE, CGEventFlags::empty(), false);
        let gone = until(5000, || which.iter().all(|n| !self.file(*n).exists()));
        let ms = t.elapsed().as_millis();
        let others = (1..=3).filter(|n| !which.contains(n)).all(|n| self.file(n).exists());
        until(5000, || self.seen.lock().is_ok_and(|s| !s.is_empty()));
        let seen = self.outcomes();
        let reported = seen == [TrashOutcome::Moved { count: which.len() }];
        self.check(name, gone && others && reported, format!("{ms} ms, {seen:?}"));
        let back = self.undo();
        let same =
            (1..=3).all(|n| std::fs::read(self.file(n)).is_ok_and(|b| b == format!("synthetic {n}\n").as_bytes()));
        self.check(&format!("{name}: undo brings the same bytes back"), back && same, String::new());
        if back {
            Ok(())
        } else {
            Err("the files did not come back".into())
        }
    }

    /// Sends a key that must leave every file alone.
    fn leaves(&mut self, name: &str, flags: CGEventFlags, repeat: bool) {
        self.outcomes();
        press(BACKSPACE, flags, repeat);
        wait(900);
        let (kept, seen) = (self.all_present(), self.outcomes());
        let quiet = !seen.iter().any(|o| matches!(o, TrashOutcome::Moved { .. } | TrashOutcome::Unconfirmed { .. }));
        self.check(name, kept && quiet, format!("{seen:?}"));
    }

    fn run(&mut self) -> Result<(), String> {
        self.select(&[1])?;
        self.view("2");
        wait(700);
        self.select(&[1])?;
        self.leaves("off: the key does nothing", CGEventFlags::empty(), false);

        self.on()?;
        self.moves("list view, one file", &[1])?;
        self.moves("list view, three files", &[1, 2, 3])?;
        for (digit, name) in [("1", "icon view"), ("3", "column view"), ("4", "gallery view")] {
            self.select(&[2])?;
            self.view(digit);
            wait(900);
            self.moves(name, &[2])?;
        }
        self.select(&[1])?;
        self.view("2");
        wait(900);

        self.select(&[1, 2])?;
        for (flags, name) in [
            (CGEventFlags::MaskShift, "shift"),
            (CGEventFlags::MaskControl, "control"),
            (CGEventFlags::MaskAlternate, "option"),
        ] {
            if !self.ready(&[1, 2]) {
                self.select(&[1, 2])?;
            }
            self.leaves(&format!("{name} held: left alone"), flags, false);
        }
        self.select(&[1, 2])?;
        self.leaves("held-down repeat: left alone", CGEventFlags::empty(), true);

        // Two quick presses take one selection, not its neighbour as well.
        self.select(&[1])?;
        wait(300);
        self.outcomes();
        press(BACKSPACE, CGEventFlags::empty(), false);
        wait(30);
        press(BACKSPACE, CGEventFlags::empty(), false);
        wait(2500);
        let ok = !self.file(1).exists() && self.file(2).exists() && self.file(3).exists();
        let seen = format!("{:?}", self.outcomes());
        self.check("two quick presses move one selection", ok, seen);
        if !self.undo() {
            return Err("undo after quick presses failed".into());
        }

        // Rename: the key edits the name.
        self.select(&[1])?;
        press(RETURN, CGEventFlags::empty(), false);
        let editing =
            until(2000, || self.focused().is_some_and(|f| f.string("AXRole").as_deref() == Some("AXTextField")));
        if editing {
            let text = |b: &Self| b.focused().and_then(|f| f.string("AXValue")).unwrap_or_default();
            let before = text(self);
            press(BACKSPACE, CGEventFlags::empty(), false);
            wait(500);
            let after = text(self);
            let seen = self.outcomes();
            press(ESCAPE, CGEventFlags::empty(), false);
            wait(500);
            let ok = self.all_present() && after.chars().count() < before.chars().count();
            self.check(
                "rename: the key deletes text",
                ok,
                format!("{} -> {} characters, {seen:?}", before.chars().count(), after.chars().count()),
            );
        } else {
            self.check("rename: the key deletes text", false, "rename did not start".into());
        }

        // Search field: the key edits the query.
        self.select(&[1])?;
        press(3, CGEventFlags::MaskCommand, false);
        let search =
            until(2000, || self.focused().is_some_and(|f| f.string("AXSubrole").as_deref() == Some("AXSearchField")));
        if search {
            for code in [7, 6] {
                press(code, CGEventFlags::empty(), false);
                wait(150);
            }
            wait(500);
            let text = |b: &Self| b.focused().and_then(|f| f.string("AXValue")).unwrap_or_default();
            let before = text(self);
            self.outcomes();
            press(BACKSPACE, CGEventFlags::empty(), false);
            wait(600);
            let after = text(self);
            let seen = self.outcomes();
            let ok = self.all_present() && before != after;
            self.check(
                "search: the key edits the query",
                ok,
                format!("{} -> {} characters, {seen:?}", before.chars().count(), after.chars().count()),
            );
            press(ESCAPE, CGEventFlags::empty(), false);
            wait(300);
            press(ESCAPE, CGEventFlags::empty(), false);
            wait(500);
        } else {
            self.check("search: the key edits the query", false, "search did not open".into());
        }

        // Nothing selected.
        self.select(&[1])?;
        press(0, CGEventFlags::MaskCommand | CGEventFlags::MaskAlternate, false);
        let empty = until(1500, || self.focused().is_some_and(|f| selected(&f).is_empty()));
        let front = self.finder.flag("AXFrontmost").unwrap_or(false);
        if empty && front {
            self.leaves("nothing selected: left alone", CGEventFlags::empty(), false);
        } else {
            self.check("nothing selected: left alone", false, "could not clear the selection".into());
        }

        self.os.stop_backspace();
        self.select(&[1])?;
        self.leaves("switched off again: left alone", CGEventFlags::empty(), false);
        Ok(())
    }
}

fn press(code: u16, flags: CGEventFlags, repeat: bool) {
    for down in [true, false] {
        if let Some(e) = CGEvent::new_keyboard_event(None, code, down) {
            CGEvent::set_flags(Some(&e), flags);
            if down && repeat {
                CGEvent::set_integer_value_field(Some(&e), CGEventField::KeyboardEventAutorepeat, 1);
            }
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        }
    }
}

pub fn backspace_test(os: &dyn PlatformAdapter, dir: &Path) -> Vec<Check> {
    let Some(finder) = finder() else { return Vec::new() };
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let mut b = Bench { os, finder, dir, seen: Arc::default(), out: Vec::new() };
    if let Err(e) = b.run() {
        b.check("run", false, e);
    }
    os.stop_backspace();
    b.out
}

/// Pointer and keys as if they came from the hardware, for tests that use the app the way a person does.
pub fn drag(from: (f64, f64), to: (f64, f64)) {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEventType, CGMouseButton};
    let send = |kind, x, y| {
        let e = CGEvent::new_mouse_event(None, kind, CGPoint::new(x, y), CGMouseButton::Left);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
        std::thread::sleep(Duration::from_millis(16));
    };
    send(CGEventType::LeftMouseDown, from.0, from.1);
    for i in 1..=10 {
        let t = f64::from(i) / 10.0;
        send(CGEventType::LeftMouseDragged, from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
    }
    send(CGEventType::LeftMouseUp, to.0, to.1);
}

/// Types as if from the hardware. The system gives such keys to whatever has the keyboard, which may be something of
/// the user's, so `ours` is asked before every single one and the first no ends it. Answers whether all went out.
pub fn type_text(text: &str, ours: &dyn Fn() -> bool) -> bool {
    for c in text.chars() {
        if !ours() {
            return false;
        }
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        for down in [true, false] {
            let e = CGEvent::new_keyboard_event(None, 0, down);
            // SAFETY: the pointer and the length describe the live buffer above.
            unsafe { CGEvent::keyboard_set_unicode_string(e.as_deref(), units.len() as _, units.as_ptr()) };
            CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    true
}

/// Presses keys by their place on the keyboard, with the same caution as `type_text`.
pub fn press_keys(codes: &[u16], ours: &dyn Fn() -> bool) -> bool {
    for code in codes {
        if !ours() {
            return false;
        }
        for down in [true, false] {
            CGEvent::post(CGEventTapLocation::HIDEventTap, CGEvent::new_keyboard_event(None, *code, down).as_deref());
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    true
}
/// The process of the app in front.
pub fn front() -> Option<i32> {
    objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier())
}
/// Whether our own panel has the keyboard. It takes it without coming to the front, so the front app says nothing.
pub fn panel_listens() -> bool {
    crate::on_main(crate::panel::has_keyboard).unwrap_or(false)
}

pub fn point_at(x: f64, y: f64) {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEventType, CGMouseButton};
    let e = CGEvent::new_mouse_event(None, CGEventType::MouseMoved, CGPoint::new(x, y), CGMouseButton::Left);
    CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
}

/// Two fingers sideways, in points.
/// What the hand does with a mouse: moved by so much to a place, or a button that goes down or up there.
#[derive(Debug, Clone, Copy)]
pub enum Hand {
    Moved(i64, i64),
    Left(bool),
    Right(bool),
}
pub fn hand(what: Hand, x: f64, y: f64) {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEvent, CGEventField, CGEventTapLocation, CGEventType, CGMouseButton};
    let (kind, button) = match what {
        Hand::Moved(..) => (CGEventType::MouseMoved, CGMouseButton::Left),
        Hand::Left(true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
        Hand::Left(false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
        Hand::Right(true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
        Hand::Right(false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
    };
    let e = CGEvent::new_mouse_event(None, kind, CGPoint::new(x, y), button);
    if let Hand::Moved(dx, dy) = what {
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventDeltaX, dx);
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventDeltaY, dy);
    }
    CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
}
pub fn swipe(dx: i32) {
    use objc2_core_graphics::CGScrollEventUnit;
    for _ in 0..10 {
        let e = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, 0, dx / 10, 0);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
        std::thread::sleep(Duration::from_millis(12));
    }
}

/// Number of an app's frontmost real window or panel on screen, for a picture of it alone.
/// All windows of a program that can be seen now: level, place and how solid they are.
pub fn shown(pid: i32) -> Vec<(i64, ol_core::window::Rect, f64)> {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    type Dict = CFDictionary<CFString, CFType>;
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else { return Vec::new() };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<CFArray<Dict>> = unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &Dict, key: &str| d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_f64();
    let one = |d: &Dict| {
        let b = d.get(&CFString::from_str("kCGWindowBounds"))?;
        // SAFETY: documented to be a dictionary with CFString keys and CFNumber values.
        let b: &Dict = unsafe { &*std::ptr::from_ref(b.downcast_ref::<CFDictionary>()?).cast() };
        let place =
            ol_core::window::Rect::new(number(b, "X")?, number(b, "Y")?, number(b, "Width")?, number(b, "Height")?);
        Some((number(d, "kCGWindowLayer")? as i64, place, number(d, "kCGWindowAlpha")?))
    };
    list.iter().filter(|d| number(d, "kCGWindowOwnerPID") == Some(f64::from(pid))).filter_map(|d| one(&d)).collect()
}

pub fn window_of(pid: i32) -> Option<i64> {
    window_in(pid, 0..27)
}
/// The same for what lies behind the desktop's icons.
pub fn desktop_window_of(pid: i32) -> Option<i64> {
    window_in(pid, i64::MIN..0)
}
fn window_in(pid: i32, layers: std::ops::Range<i64>) -> Option<i64> {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    type Dict = CFDictionary<CFString, CFType>;
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0)?;
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<CFArray<Dict>> = unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &Dict, key: &str| d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64();
    let size = |d: &Dict| {
        let b = d.get(&CFString::from_str("kCGWindowBounds"))?;
        // SAFETY: documented to be a dictionary with CFString keys and CFNumber values.
        let b: &Dict = unsafe { &*std::ptr::from_ref(b.downcast_ref::<CFDictionary>()?).cast() };
        Some((number(b, "Width")?, number(b, "Height")?))
    };
    list.iter()
        .find(|d| {
            number(d, "kCGWindowOwnerPID") == Some(i64::from(pid))
                && number(d, "kCGWindowLayer").is_some_and(|l| layers.contains(&l))
                && size(d).is_some_and(|(w, h)| (w > 40 && h > 120) || (w > 300 && h > 40))
        })
        .and_then(|d| number(&d, "kCGWindowNumber"))
}

/// Lets a page go on drawing although nobody can see it, so that pictures can be taken below the lock of the screen. Only
/// in builds for tests: it is a switch WebKit keeps for itself.
///
/// # Safety
/// `view` has to be a live WKWebView, and this the main thread.
pub unsafe fn keep_drawing(view: *mut std::ffi::c_void) {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};
    // SAFETY: a live WKWebView, as the caller promises; the switch is only turned when it is there.
    unsafe {
        let Some(view) = view.cast::<AnyObject>().as_ref() else { return };
        let knows: bool = msg_send![view, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)];
        if knows {
            let _: () = msg_send![view, _setWindowOcclusionDetectionEnabled: false];
        }
    }
}

/// Takes the window of a page out of sight and lets the pointer through it, while the page in it goes on as ever. Only in
/// builds for tests, so that one can run while somebody works at this computer.
///
/// # Safety
/// `view` has to be a live WKWebView, and this the main thread.
pub unsafe fn unseen(view: *mut std::ffi::c_void) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    // SAFETY: a live view, as the caller promises, and two properties every window has.
    unsafe {
        let Some(view) = view.cast::<AnyObject>().as_ref() else { return };
        let window: *mut AnyObject = msg_send![view, window];
        let Some(window) = window.as_ref() else { return };
        let _: () = msg_send![window, setAlphaValue: 0.0f64];
        let _: () = msg_send![window, setIgnoresMouseEvents: true];
    }
}

/// Pictures of this program's own windows as they lie over each other, and of nothing else on the screen.
pub struct Film {
    region: NSRect,
    start: std::time::Instant,
    frames: Vec<(u128, objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>)>,
    /// A window program of our own that is made for tests may be in the picture too.
    also: Option<i64>,
}
impl Film {
    /// `region` in points from the upper left corner of the main screen.
    pub fn new(region: ol_core::window::Rect) -> Self {
        let region = NSRect::new(NSPoint::new(region.x, region.y), objc2_foundation::NSSize::new(region.w, region.h));
        Self { region, start: std::time::Instant::now(), frames: Vec::new(), also: None }
    }
    pub fn with(mut self, pid: Option<i32>) -> Self {
        self.also = pid.map(i64::from);
        self
    }
    pub fn take(&mut self) {
        use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
        use objc2_core_graphics::{CGImage, CGWindowListCopyWindowInfo, CGWindowListOption};
        type Dict = CFDictionary<CFString, CFType>;
        unsafe extern "C" {
            fn CGWindowListCreateImageFromArray(bounds: NSRect, windows: &CFArray, options: u32) -> *mut CGImage;
        }
        let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else { return };
        // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
        let list: CFRetained<CFArray<Dict>> = unsafe { CFRetained::cast_unchecked(list) };
        let number = |d: &Dict, key: &str| d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64();
        let us = i64::from(std::process::id());
        let mut ids: Vec<*const std::ffi::c_void> = list
            .iter()
            .filter(|d| number(d, "kCGWindowOwnerPID").is_some_and(|p| p == us || Some(p) == self.also))
            .filter_map(|d| number(&d, "kCGWindowNumber"))
            .map(|n| n as usize as *const std::ffi::c_void)
            .collect();
        let t = self.start.elapsed().as_millis();
        // SAFETY: the array holds plain window numbers, as this function wants them, and no callbacks for them. What
        // it answers is ours to release.
        unsafe {
            if ids.is_empty() {
                // Without windows the system would photograph what is behind them all.
                return;
            }
            let count = ids.len().cast_signed();
            let Some(ids) = CFArray::new(None, ids.as_mut_ptr(), count, std::ptr::null()) else { return };
            let image = CGWindowListCreateImageFromArray(self.region, &ids, 0);
            if let Some(image) = std::ptr::NonNull::new(image) {
                self.frames.push((t, CFRetained::from_raw(image)));
            }
        }
    }
    /// One after another for so long, as fast as it goes or with a pause between.
    pub fn roll(&mut self, seconds: f64, pause: u64) {
        let start = std::time::Instant::now();
        while start.elapsed().as_secs_f64() < seconds {
            self.take();
            std::thread::sleep(Duration::from_millis(pause));
        }
    }
    /// Files are named by number and by milliseconds since the start.
    pub fn save(self, dir: &str, name: &str) {
        use objc2::AnyThread;
        use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
        for (i, (t, image)) in self.frames.iter().enumerate() {
            let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
            // SAFETY: no properties are given.
            let png = unsafe {
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &objc2_foundation::NSDictionary::new(),
                )
            };
            if let Some(png) = png {
                let _ = std::fs::write(format!("{dir}/{name}-{i:03}-{t:05}.png"), png.to_vec());
            }
        }
    }
}

/// The programs that show anything above ordinary windows now, by name. To see whether the system's own sign for
/// volume and brightness is up.
pub fn signs() -> Vec<String> {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    type Dict = CFDictionary<CFString, CFType>;
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else { return Vec::new() };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<CFArray<Dict>> = unsafe { CFRetained::cast_unchecked(list) };
    let mut names: Vec<String> = list
        .iter()
        .filter(|d| {
            let layer = d.get(&CFString::from_str("kCGWindowLayer"));
            layer.and_then(|l| l.downcast_ref::<CFNumber>()?.as_i64()).is_some_and(|l| l > 0)
        })
        .filter_map(|d| Some(d.get(&CFString::from_str("kCGWindowOwnerName"))?.downcast_ref::<CFString>()?.to_string()))
        .collect();
    names.sort();
    names.dedup();
    names
}
/// Presses a key with a picture on it, as the keyboard does: 0 louder, 1 softer, 2 brighter, 3 darker, 7 mute.
pub fn press_media(code: isize, fine: bool) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;
    for state in [0xa_isize, 0xb] {
        let mut flags = NSEventModifierFlags(0xa00);
        if fine {
            flags |= NSEventModifierFlags::Shift | NSEventModifierFlags::Option;
        }
        let e = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            NSPoint::new(0.0, 0.0),
            flags,
            0.0,
            0,
            None,
            8,
            (code << 16) | (state << 8),
            -1,
        );
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.and_then(|e| e.CGEvent()).as_deref());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Middle of the first element of an app whose label contains the text, as assistive software sees it.
pub fn spot(pid: i32, role: &str, label: &str) -> Option<ol_core::window::Rect> {
    fn walk(e: &Element, role: &str, label: &str, depth: u32) -> Option<ol_core::window::Rect> {
        if e.string("AXRole").as_deref() == Some(role)
            && (label.is_empty()
                || ["AXTitle", "AXDescription", "AXValue"]
                    .iter()
                    .any(|n| e.string(n).is_some_and(|s| s.contains(label))))
        {
            return e.bounds().ok();
        }
        if depth == 0 {
            return None;
        }
        e.elements("AXChildren").ok()?.iter().find_map(|c| walk(c, role, label, depth - 1))
    }
    walk(&Element::app(pid), role, label, 24)
}

/// Moves and resizes an app's first window.
pub fn place(pid: i32, r: ol_core::window::Rect) -> bool {
    let windows = Element::app(pid).elements("AXWindows").unwrap_or_default();
    windows.first().is_some_and(|x| x.set_position(&r).is_ok() && x.set_size(&r).is_ok())
}

/// Brings an app forward and says whether its window is really what lies at a point. A test must never press what
/// belongs to the user.
pub fn reachable(pid: i32, x: f64, y: f64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        let _ = Element::app(pid).set_flag("AXFrontmost", true);
        std::thread::sleep(Duration::from_millis(150));
        // Every layer counts: a system dialog lies above ordinary windows and must not get a click meant for another.
        let inside = |r: &ol_core::window::Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
        let top = crate::windows::on_screen(false).into_iter().find(|(_, r)| inside(r));
        let front = Element::app(pid).flag("AXFrontmost").unwrap_or(false);
        if front && top.is_some_and(|(owner, _)| owner == pid) {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
    }
}

/// Asks an app to quit, as its own menu does.
pub fn quit(pid: i32) {
    if let Some(a) = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        a.terminate();
    }
}

/// Like `reachable`, for our own panel, which never becomes the front app.
pub fn on_top(pid: i32, x: f64, y: f64) -> bool {
    let inside = |r: &ol_core::window::Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
    crate::windows::on_screen(false).into_iter().find(|(_, r)| inside(r)).is_some_and(|(owner, _)| owner == pid)
}

/// How many ordinary windows lie at a point. None means the desktop.
pub fn shown_at(x: f64, y: f64) -> usize {
    let inside = |r: &ol_core::window::Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
    crate::windows::on_screen(true).into_iter().filter(|(_, r)| inside(r)).count()
}

/// Whose window lies on top at a point, for finding out why a test could not press there.
pub fn owner_at(x: f64, y: f64) -> Option<i32> {
    let inside = |r: &ol_core::window::Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
    crate::windows::on_screen(false).into_iter().find(|(_, r)| inside(r)).map(|(owner, _)| owner)
}

/// The spoken label of the first element that contains the text.
pub fn label(pid: i32, role: &str, part: &str) -> Option<String> {
    fn walk(e: &Element, role: &str, part: &str, depth: u32) -> Option<String> {
        if e.string("AXRole").as_deref() == Some(role) {
            let hit =
                ["AXTitle", "AXDescription", "AXValue"].iter().find_map(|n| e.string(n).filter(|s| s.contains(part)));
            if hit.is_some() {
                return hit;
            }
        }
        if depth == 0 {
            return None;
        }
        e.elements("AXChildren").ok()?.iter().find_map(|c| walk(c, role, part, depth - 1))
    }
    walk(&Element::app(pid), role, part, 24)
}

/// Copies text to the clipboard in use, optionally marked the way a password manager does: not to be kept.
pub fn copy(text: &str, marked: bool) {
    use objc2_app_kit::NSPasteboardTypeString;
    let board = crate::clipboard::board();
    board.clearContents();
    // SAFETY: a framework constant.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    if marked {
        board.setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.ConcealedType"));
    }
}
