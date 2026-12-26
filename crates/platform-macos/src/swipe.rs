//! Two or three fingers that come onto the trackpad from beyond its left or right side, three that go down, two taps on
//! a corner, a finger that rests on one or goes along a side. What they mean is decided in fingers.rs; this is the way to and from macOS.
//!
//! There are two taps on the events of this login session. One only listens: it hears of the fingers, and nothing waits
//! for it. The other can hold back what the system makes of the same fingers, a scroll, another desktop, a click. All
//! of that waits for its answer, and when the person takes the right away from an app with such a tap, macOS lets all
//! input wait. So it exists only while a movement is one of ours or may still become one. What begins in the middle of
//! the trackpad is never touched, no setting of the system is changed, and it all ends with this app.

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_core_foundation::CGPoint;
use objc2_core_foundation::{
    kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFMachPort, CFRetained, CFRunLoop, CFRunLoopRunResult,
    CFRunLoopSource,
};
use objc2_core_graphics::{
    CGAssociateMouseAndMouseCursorPosition, CGEvent, CGEventField, CGEventMask, CGEventSource, CGEventSourceStateID,
    CGEventTapCallBack, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
    CGMouseButton, CGWarpMouseCursorPosition,
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::ptr::NonNull;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

mod fingers;
#[cfg(test)]
mod tests;

use fingers::{Answer, Beside, Finger, Kind, Pad, Reader, Step};
pub use fingers::{Swipe, Wanted};

/// Touches on the trackpad, and the strokes the system makes of them for desktops, Mission Control and Notification
/// Center. AppKit knows the first as `NSEventTypeGesture`; the others have no public name.
const TOUCHES: u32 = 29;
const DESKTOPS: u32 = 30;
const EDGES: u32 = 31;
const SCROLL: u32 = 22;
const CLICKS: [CGEventType; 4] =
    [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::RightMouseDown, CGEventType::RightMouseUp];

/// The palm lies on the trackpad while somebody types, so for so many seconds after a key nothing is a swipe.
const TYPING: f64 = 0.5;
/// The trackpad of a MacBook Air, for a Mac that does not say how large its own is.
const USUAL: Pad = Pad { w: 118.97, h: 80.44, clicks: true };
/// After macOS has called the grip too slow so often, everything goes its way without it.
const TOO_SLOW: u32 = 3;

/// Reads the fingers out of a gesture event. AppKit offers the same, but only on the main thread, and the answer is
/// needed before the next event is let through. The functions are exported by the system without being described in its
/// headers, so they are looked up by name; where they are missing there is no gesture.
mod hardware {
    use super::Pad;
    use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_graphics::CGEvent;
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::ptr::NonNull;
    use std::sync::OnceLock;

    type Event = *const c_void;
    struct Calls {
        copy: unsafe extern "C" fn(&CGEvent) -> Event,
        children: unsafe extern "C" fn(Event) -> *const CFArray,
        kind: unsafe extern "C" fn(Event) -> u32,
        int: unsafe extern "C" fn(Event, u32) -> isize,
        float: unsafe extern "C" fn(Event, u32) -> f64,
    }
    extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingServices(port: u32, matching: *mut c_void, existing: *mut u32) -> i32;
        fn IOIteratorNext(iterator: u32) -> u32;
        fn IORegistryEntryCreateCFProperty(
            entry: u32,
            key: &CFString,
            allocator: *const c_void,
            options: u32,
        ) -> *mut CFType;
        fn IOObjectRelease(object: u32) -> i32;
    }
    fn calls() -> Option<&'static Calls> {
        static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
        let found = CALLS.get_or_init(|| {
            let find = |lib: &CStr, name: &CStr| {
                // SAFETY: both strings end in zero; a library of the system stays loaded.
                let p = unsafe { dlsym(dlopen(lib.as_ptr(), 1), name.as_ptr()) };
                (!p.is_null()).then_some(p)
            };
            let kit = c"/System/Library/Frameworks/IOKit.framework/IOKit";
            let graphics = c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics";
            // SAFETY: the signatures are those of the open-source IOHIDFamily headers.
            unsafe {
                Some(Calls {
                    copy: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(&CGEvent) -> Event>(find(
                        graphics,
                        c"CGEventCopyIOHIDEvent",
                    )?),
                    children: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Event) -> *const CFArray>(find(
                        kit,
                        c"IOHIDEventGetChildren",
                    )?),
                    kind: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Event) -> u32>(find(
                        kit,
                        c"IOHIDEventGetType",
                    )?),
                    int: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Event, u32) -> isize>(find(
                        kit,
                        c"IOHIDEventGetIntegerValue",
                    )?),
                    float: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Event, u32) -> f64>(find(
                        kit,
                        c"IOHIDEventGetFloatValue",
                    )?),
                })
            }
        });
        found.as_ref()
    }
    pub fn is_there() -> bool {
        calls().is_some()
    }
    /// Kind of an event that comes from a finger on a surface, and its fields.
    const DIGITIZER: u32 = 11;
    const X: u32 = DIGITIZER << 16;
    const Y: u32 = X + 1;
    /// The number of the touch, the same from landing to lift. AppKit tells fingers apart by it.
    const INDEX: u32 = X + 5;
    /// Which finger of the hand it seems to be, thumb to little finger. That is guessed anew whenever another one lands
    /// beside it, so it is no number of a touch.
    const NAME: u32 = X + 6;
    const TOUCH: u32 = X + 9;

    /// A finger on the surface, its place in parts of the trackpad from the upper left corner.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Contact {
        pub index: usize,
        pub name: usize,
        pub x: f64,
        pub y: f64,
    }

    /// Fingers on the surface, or `None` when the event tells of none at all.
    pub fn contacts(e: &CGEvent) -> Option<Vec<Contact>> {
        let c = calls()?;
        // SAFETY: a copied event is owned here and released with `_owner`; its children live as long as it does.
        unsafe {
            let event = NonNull::new((c.copy)(e).cast_mut())?;
            let _owner: CFRetained<CFType> = CFRetained::from_raw(event.cast());
            let list = (c.children)(event.as_ptr()).as_ref()?;
            let all: Vec<Event> = (0..list.count()).map(|i| list.value_at_index(i)).collect();
            let all: Vec<Event> = all.into_iter().filter(|f| !f.is_null() && (c.kind)(*f) == DIGITIZER).collect();
            if all.is_empty() {
                return None;
            }
            let number = |f, field| (c.int)(f, field).unsigned_abs();
            let touching = all.into_iter().filter(|f| number(*f, TOUCH) != 0);
            Some(
                touching
                    .map(|f| Contact {
                        index: number(f, INDEX),
                        name: number(f, NAME),
                        x: (c.float)(f, X),
                        y: (c.float)(f, Y),
                    })
                    .collect(),
            )
        }
    }
    /// Kinds of everything an event holds, for a recording.
    pub fn kinds(e: &CGEvent) -> String {
        let Some(c) = calls() else { return String::new() };
        // SAFETY: as above.
        unsafe {
            let Some(event) = NonNull::new((c.copy)(e).cast_mut()) else { return "none".into() };
            let _owner: CFRetained<CFType> = CFRetained::from_raw(event.cast());
            let mut text = (c.kind)(event.as_ptr()).to_string();
            if let Some(list) = (c.children)(event.as_ptr()).as_ref() {
                for i in 0..list.count() {
                    text += &format!("+{}", (c.kind)(list.value_at_index(i)));
                }
            }
            text
        }
    }

    /// The trackpad as its driver describes it. Of several it is the smallest, so that a movement is never shorter than
    /// meant; a mouse that can be stroked is narrower than any of them.
    pub fn pad() -> Option<Pad> {
        let mut services = 0u32;
        let mut found: Option<Pad> = None;
        // SAFETY: the matching dictionary is consumed by the call and `services` is a valid out-pointer. Every service,
        // the iterator and each property are released exactly once.
        unsafe {
            let matching = IOServiceMatching(c"AppleMultitouchDevice".as_ptr());
            if IOServiceGetMatchingServices(0, matching, &mut services) != 0 {
                return None;
            }
            loop {
                let service = IOIteratorNext(services);
                if service == 0 {
                    break;
                }
                let property = |key: &str| {
                    let raw = IORegistryEntryCreateCFProperty(service, &CFString::from_str(key), std::ptr::null(), 0);
                    NonNull::new(raw).map(|p| CFRetained::from_raw(p))
                };
                // In hundredths of a millimetre.
                let side = |key: &str| Some(property(key)?.downcast_ref::<CFNumber>()?.as_f64()? / 100.0);
                let size = side("Sensor Surface Width").zip(side("Sensor Surface Height"));
                if let Some((w, h)) = size.filter(|(w, h)| (80.0..400.0).contains(w) && (50.0..300.0).contains(h)) {
                    let clicks = property("MultitouchPreferences").and_then(|p| clicks(&p)).unwrap_or(true);
                    found = Some(match found {
                        Some(p) => Pad { w: p.w.min(w), h: p.h.min(h), clicks: p.clicks || clicks },
                        None => Pad { w, h, clicks },
                    });
                }
                IOObjectRelease(service);
            }
            IOObjectRelease(services);
        }
        found
    }
    /// Whether a tap is a click, as it is set now.
    fn clicks(preferences: &CFType) -> Option<bool> {
        let all = preferences.downcast_ref::<CFDictionary>()?;
        // SAFETY: dictionaries of the registry have string keys and CF values.
        let all: &CFDictionary<CFString, CFType> = unsafe { &*std::ptr::from_ref(all).cast() };
        let v = all.get(&CFString::from_str("Clicking"))?;
        let number = v.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64).map(|n| n != 0);
        number.or_else(|| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
    }
}

pub type Listener = Arc<dyn Fn(Swipe) + Send + Sync>;

/// Whether the person lets this app hold back events.
pub fn allowed() -> bool {
    crate::ax_trusted()
}

/// What the system counts by itself: how long ago a key or a button went down, never which key.
fn beside() -> Beside {
    let since = |kind| CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, kind);
    let held = |button| CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, button);
    let clicked = since(CGEventType::LeftMouseDown).min(since(CGEventType::RightMouseDown));
    Beside {
        typed: since(CGEventType::KeyDown) < TYPING,
        pressed: held(CGMouseButton::Left) || held(CGMouseButton::Right) || held(CGMouseButton::Center),
        clicked: Duration::try_from_secs_f64(clicked).ok(),
    }
}

/// What an event says that the system made of the fingers.
fn made(kind: u32, e: &CGEvent) -> (Kind, Step, Option<i64>) {
    let int = |f| CGEvent::integer_value_field(Some(e), CGEventField(f));
    if kind == SCROLL {
        let (phase, drift) = (CGEventField::ScrollWheelEventScrollPhase, CGEventField::ScrollWheelEventMomentumPhase);
        return (Kind::Scroll, Step::of_scroll(int(phase.0), int(drift.0)), None);
    }
    let (way, phase) = (int(123), int(132));
    let kind = if kind == DESKTOPS { Kind::Desktops } else { Kind::Edges };
    (kind, Step::of_stroke(phase), (1..=3).contains(&way).then_some(way))
}

/// Whether a press comes from something that is touched. The system marks those; a mouse with buttons has no mark.
fn by_touch(e: &CGEvent) -> bool {
    const TOUCH: i64 = 3;
    CGEvent::integer_value_field(Some(e), CGEventField::MouseEventSubtype) == TOUCH
}

fn mode() -> Option<&'static objc2_core_foundation::CFRunLoopMode> {
    // SAFETY: a constant string exported by Core Foundation.
    unsafe { kCFRunLoopDefaultMode }
}

/// One tap on the events of this session, on the loop of the thread that made it.
struct Tap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}
impl Tap {
    /// # Safety
    /// `state` stays where it is until the tap is dropped, which happens on this thread.
    unsafe fn new(
        door: CGEventTapLocation,
        how: CGEventTapOptions,
        mask: CGEventMask,
        hear: CGEventTapCallBack,
        state: &State,
    ) -> Option<Self> {
        let info = (&raw const *state).cast_mut().cast();
        // SAFETY: `hear` has the required signature and gets the state it expects.
        let port =
            unsafe { CGEvent::tap_create(door, CGEventTapPlacement::HeadInsertEventTap, how, mask, hear, info) }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0);
        let Some((source, run_loop)) = source.zip(CFRunLoop::current()) else {
            port.invalidate();
            return None;
        };
        // SAFETY: a constant string exported by Core Foundation.
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        CGEvent::tap_enable(&port, true);
        Some(Self { port, source, run_loop })
    }
    /// Ends it. What is already on its way still gets its answer, or it would be held up.
    fn close(self) {
        CGEvent::tap_enable(&self.port, false);
        for _ in 0..8 {
            if CFRunLoop::run_in_mode(mode(), 0.0, true) != CFRunLoopRunResult::HandledSource {
                break;
            }
        }
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        // SAFETY: a constant string exported by Core Foundation.
        self.run_loop.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        self.port.invalidate();
    }
}

/// While it lives macOS does not let this app doze, as it does with one that shows no window: clicks that wait have to
/// be let go in time.
struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);
impl Awake {
    fn new() -> Self {
        autoreleasepool(|_| {
            let how = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
            let why = NSString::from_str("a movement on the trackpad");
            Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(how, &why))
        })
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: what `beginActivity` gave, and only once.
        autoreleasepool(|_| unsafe { NSProcessInfo::processInfo().endActivity(&self.0) });
    }
}

type Click = CFRetained<CGEvent>;

struct State {
    reader: RefCell<Reader<Click>>,
    tell: Listener,
    ear: RefCell<Option<Tap>>,
    /// Holds events back; only there while it is needed.
    grip: RefCell<Option<(Tap, Awake)>>,
    slow: Cell<u32>,
    /// Whether a finger may go along a side, and where the pointer was when one landed there.
    sides: bool,
    unmeant: Sides,
    pointer: Cell<Option<CGPoint>>,
    measured: Cell<Instant>,
    log: Option<RefCell<std::fs::File>>,
    began: Instant,
}

impl State {
    fn new(wanted: Wanted, unmeant: Sides, tell: Listener, log: Option<std::fs::File>) -> Self {
        Self {
            reader: RefCell::new(Reader::new(wanted, hardware::pad().unwrap_or(USUAL))),
            tell,
            ear: RefCell::new(None),
            grip: RefCell::new(None),
            slow: Cell::new(0),
            sides: wanted.sides,
            unmeant,
            pointer: Cell::new(None),
            measured: Cell::new(Instant::now()),
            log: log.map(RefCell::new),
            began: Instant::now(),
        }
    }
    fn write(&self, line: std::fmt::Arguments) {
        if let Some(l) = &self.log {
            let _ = writeln!(l.borrow_mut(), "{} {line}", self.began.elapsed().as_millis());
        }
    }
    fn touches(&self, e: &CGEvent) {
        let Some(now) = hardware::contacts(e) else { return };
        let (at, beside) = (self.began.elapsed(), beside());
        let mut reader = self.reader.borrow_mut();
        if reader.is_free() && !now.is_empty() {
            reader.not_from((self.unmeant)());
        }
        let pad = reader.pad;
        let fingers: Vec<Finger> = now.iter().map(|c| Finger { id: c.index, x: c.x * pad.w, y: c.y * pad.h }).collect();
        let swipe = reader.touches(at, &fingers, beside);
        if self.log.is_some() {
            let places: Vec<String> =
                now.iter().zip(&fingers).map(|(c, f)| format!("{}/{}:{:.1},{:.1}", f.id, c.name, f.x, f.y)).collect();
            self.write(format_args!(
                "touches {} [{}] typed={} pressed={} from={:?} {swipe:?}",
                now.len(),
                places.join(" "),
                beside.typed,
                beside.pressed,
                reader.outside()
            ));
        }
        // Between two touches: another trackpad may have come, or its settings may have changed.
        if now.is_empty() && self.measured.get().elapsed() > Duration::from_secs(60) {
            self.measured.set(Instant::now());
            reader.pad = hardware::pad().unwrap_or(pad);
        }
        let (may_slide, slides) = (reader.may_slide(), reader.slides());
        drop(reader);
        if self.log.is_none() {
            self.keep_pointer(may_slide, slides);
        }
        if let Some(swipe) = swipe {
            (self.tell)(swipe);
        }
    }
    /// The finger that goes along a side moves the pointer as well. It is put back to where it was at the landing, and
    /// again with every report; macOS takes no movement for a quarter of a second after that.
    fn keep_pointer(&self, may_slide: bool, slides: bool) {
        match self.pointer.get() {
            None if may_slide => {
                self.pointer.set(CGEvent::new(None).map(|e| CGEvent::location(Some(&e))));
            }
            Some(at) if slides => {
                CGWarpMouseCursorPosition(at);
            }
            Some(_) if !may_slide => {
                self.pointer.set(None);
                CGAssociateMouseAndMouseCursorPosition(true);
            }
            _ => {}
        }
    }
    /// Everything else, only while it is written down.
    fn note(&self, kind: CGEventType, e: &CGEvent) {
        if CLICKS.contains(&kind) {
            return self.write(format_args!("click {} touch={}", kind.0, by_touch(e)));
        }
        let (what, step, way) = made(kind.0, e);
        let ours = self.reader.borrow_mut().system(self.began.elapsed(), what, step, way);
        let on = CGEvent::double_value_field(Some(e), CGEventField(124));
        self.write(format_args!(
            "event {} {what:?} {step:?} way={way:?} on={on:.3} holds={} ours={ours}",
            kind.0,
            hardware::kinds(e)
        ));
    }
    /// Lets clicks go that have waited long enough, and takes the grip or gives it back.
    fn settle(&self) {
        if self.log.is_some() {
            return;
        }
        let at = self.began.elapsed();
        let (clicks, rested, hold) = {
            let mut r = self.reader.borrow_mut();
            (r.settle(at), r.rested(at, beside()), r.holds(at))
        };
        clicks.iter().for_each(|c| send_again(c));
        if let Some(rested) = rested {
            (self.tell)(rested);
        }
        let has = self.grip.borrow().is_some();
        if hold && !has && self.slow.get() < TOO_SLOW {
            *self.grip.borrow_mut() = self.take_hold().map(|t| (t, Awake::new()));
        } else if has && !hold {
            let old = self.grip.borrow_mut().take();
            if let Some((tap, _awake)) = old {
                tap.close();
            }
        }
    }
    fn take_hold(&self) -> Option<Tap> {
        let kinds = [SCROLL, DESKTOPS, EDGES].into_iter().chain(CLICKS.map(|c| c.0));
        let moves = if self.sides { 1 << CGEventType::MouseMoved.0 } else { 0 };
        let mask = kinds.fold(moves, |m, k| m | 1 << k);
        let (door, how) = (CGEventTapLocation::SessionEventTap, CGEventTapOptions::Default);
        // SAFETY: the state lives on the stack of `run` until all taps are closed.
        unsafe { Tap::new(door, how, mask, Some(on_held), self) }
    }
}

/// Into the stream of events at the place where it was taken out. The mark lets it pass there.
fn send_again(click: &CGEvent) {
    CGEvent::set_integer_value_field(Some(click), CGEventField::EventSourceUserData, crate::keys_media::OURS);
    CGEvent::post(CGEventTapLocation::SessionEventTap, Some(click));
}

unsafe extern "C-unwind" fn on_heard(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `info` is the State on the stack of the tap's thread, alive for as long as the tap is.
    let s = unsafe { &*info.cast::<State>() };
    match kind {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            if let Some(t) = s.ear.borrow().as_ref() {
                CGEvent::tap_enable(&t.port, true);
            }
        }
        // SAFETY: valid for the duration of the callback.
        CGEventType(TOUCHES) => s.touches(unsafe { event.as_ref() }),
        // SAFETY: as above.
        _ => s.note(kind, unsafe { event.as_ref() }),
    }
    event.as_ptr()
}

unsafe extern "C-unwind" fn on_held(
    proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `info` is the State on the stack of the tap's thread, alive for as long as the tap is.
    let s = unsafe { &*info.cast::<State>() };
    let at = s.began.elapsed();
    let nothing = std::ptr::null_mut();
    match kind {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            if kind == CGEventType::TapDisabledByTimeout {
                s.slow.set(s.slow.get() + 1);
            }
            if let Some((t, _)) = s.grip.borrow().as_ref().filter(|_| s.slow.get() < TOO_SLOW) {
                CGEvent::tap_enable(&t.port, true);
            }
        }
        CGEventType::MouseMoved => {
            // SAFETY: valid for the duration of the callback.
            if s.reader.borrow().slides() && by_touch(unsafe { event.as_ref() }) {
                return nothing;
            }
        }
        _ if CLICKS.contains(&kind) => {
            // SAFETY: valid for the duration of the callback.
            let e = unsafe { event.as_ref() };
            let mut reader = s.reader.borrow_mut();
            if CGEvent::integer_value_field(Some(e), CGEventField::EventSourceUserData) == crate::keys_media::OURS {
                reader.came_by();
                return event.as_ptr();
            }
            let down = matches!(kind, CGEventType::LeftMouseDown | CGEventType::RightMouseDown);
            let button = usize::from(matches!(kind, CGEventType::RightMouseDown | CGEventType::RightMouseUp));
            // SAFETY: retaining what is valid here.
            let copy = || CGEvent::new_copy(Some(e)).unwrap_or_else(|| unsafe { CFRetained::retain(event) });
            match reader.click(at, button, down, by_touch(e), copy) {
                Answer::Pass => {}
                Answer::Keep => return nothing,
                Answer::After(first) => {
                    for c in &first {
                        // SAFETY: the proxy is valid here. What is posted with it goes before the event of this call.
                        unsafe { CGEvent::tap_post_event(proxy, Some(c)) };
                    }
                }
            }
        }
        CGEventType(n) => {
            // SAFETY: valid for the duration of the callback.
            let (what, step, way) = made(n, unsafe { event.as_ref() });
            if s.reader.borrow_mut().system(at, what, step, way) {
                return nothing;
            }
        }
    }
    event.as_ptr()
}

/// Sends one event of each kind without any finger, to see whether they reach a recording at all. The system stroke
/// says "cancelled", which moves nothing.
#[cfg(feature = "probe")]
pub fn knock() {
    for kind in [TOUCHES, DESKTOPS] {
        let Some(e) = CGEvent::new(None) else { return };
        CGEvent::set_type(Some(&e), CGEventType(kind));
        if kind != TOUCHES {
            for (field, value) in [(110, 23), (123, 1), (132, 8), (134, 8)] {
                CGEvent::set_integer_value_field(Some(&e), CGEventField(field), value);
            }
        }
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
    }
}

struct Loop(CFRetained<CFRunLoop>);
// SAFETY: CFRunLoopStop may be called from any thread; nothing else is done with it.
unsafe impl Send for Loop {}

static RUNNING: Mutex<Vec<(Loop, JoinHandle<()>)>> = Mutex::new(Vec::new());

/// Left and right.
pub type Sides = Arc<dyn Fn() -> [bool; 2] + Send + Sync>;

/// What a thread is to listen for.
struct Job {
    door: CGEventTapLocation,
    mask: CGEventMask,
    wanted: Wanted,
    unmeant: Sides,
    tell: Listener,
    lost: Box<dyn FnOnce() + Send>,
    /// Then everything is written down and nothing held back.
    log: Option<std::fs::File>,
}

/// Starts listening, or stops when nothing is wanted. `lost` is called when the person takes the right away; by then
/// nothing listens any more. `unmeant` says, when a finger lands, from which side a swipe means nothing now.
pub fn watch(wanted: Wanted, unmeant: Sides, tell: Listener, lost: impl FnOnce() + Send + 'static) -> AppResult<()> {
    stop();
    if wanted == Wanted::default() {
        return Ok(());
    }
    if !hardware::is_there() {
        return Err(AppError::unsupported("이 macOS 버전에서는 트랙패드 제스처를 사용할 수 없습니다."));
    }
    crate::windows::require_access()?;
    let (door, mask) = (CGEventTapLocation::SessionEventTap, 1 << TOUCHES);
    start(Job { door, mask, wanted, unmeant, tell, lost: Box::new(lost), log: None })
}

pub fn stop() {
    let old = std::mem::take(&mut *RUNNING.lock().unwrap_or_else(PoisonError::into_inner));
    for (l, thread) in old {
        crate::windows::end(&thread, || l.0.stop());
        let _ = thread.join();
    }
}

/// Writes down fingers, clicks and system strokes without touching any, to learn what a trackpad sends.
pub fn record(path: &std::path::Path) -> AppResult<()> {
    stop();
    let kinds = [TOUCHES, SCROLL, DESKTOPS, EDGES].into_iter().chain(CLICKS.map(|c| c.0));
    let mask = kinds.fold(0, |m, k| m | 1 << k);
    // The same gesture seen at both doors: as the hardware sends it, and as this login session gets it.
    for (door, name) in [(CGEventTapLocation::SessionEventTap, "session"), (CGEventTapLocation::HIDEventTap, "hid")] {
        let file = std::fs::File::create(path.with_extension(name))
            .map_err(|_| AppError::internal("기록 파일을 만들지 못했습니다."))?;
        let wanted = Wanted {
            outside: true,
            not_from: [false; 2],
            down: true,
            corners: [true; 4],
            rests: [true; 4],
            sides: true,
        };
        start(Job {
            door,
            mask,
            wanted,
            unmeant: Arc::new(|| [false; 2]),
            tell: Arc::new(|_| {}),
            lost: Box::new(|| {}),
            log: Some(file),
        })?;
    }
    Ok(())
}

fn start(job: Job) -> AppResult<()> {
    // Without room in between: a thread that becomes ready after nobody waits for it any more learns that, and ends.
    let (ready, started) = sync_channel::<Option<Loop>>(0);
    let thread = std::thread::spawn(move || run(job, &ready));
    match started.recv_timeout(Duration::from_secs(3)) {
        Ok(Some(l)) => {
            RUNNING.lock().unwrap_or_else(PoisonError::into_inner).push((l, thread));
            Ok(())
        }
        _ => Err(AppError::new(
            ErrorCode::PermissionDenied,
            "트랙패드 제스처를 사용할 권한이 없습니다. 시스템 설정에서 손쉬운 사용 권한을 확인하세요.",
        )),
    }
}

fn run(job: Job, ready: &SyncSender<Option<Loop>>) {
    let Job { door, mask, wanted, unmeant, tell, lost, log } = job;
    // While a movement goes on, scrolling waits for this thread.
    // SAFETY: concerns this thread only.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
    let writes = log.is_some();
    let state = State::new(wanted, unmeant, tell, log);
    // SAFETY: the state stays on this stack until the taps are closed at the end.
    let ear = unsafe { Tap::new(door, CGEventTapOptions::ListenOnly, mask, Some(on_heard), &state) };
    // The first grip of a process takes macOS some 60 ms, all later ones less than one. It also shows whether macOS
    // allows any.
    let grips = writes || state.take_hold().map(Tap::close).is_some();
    let parts = ear.filter(|_| grips).zip(CFRunLoop::current());
    let Some((ear, run_loop)) = parts else {
        let _ = ready.send(None);
        return;
    };
    *state.ear.borrow_mut() = Some(ear);
    if ready.send(Some(Loop(run_loop))).is_err() {
        return;
    }
    let pad = state.reader.borrow().pad;
    state.write(format_args!("pad {:.2}x{:.2} clicks={}", pad.w, pad.h, pad.clicks));
    let mut looked = Instant::now();
    let allowed = loop {
        let wait = state.reader.borrow().patience(state.began.elapsed());
        let end = CFRunLoop::run_in_mode(mode(), wait.as_secs_f64(), true);
        if end == CFRunLoopRunResult::Stopped || end == CFRunLoopRunResult::Finished {
            break true;
        }
        state.settle();
        if looked.elapsed() >= Duration::from_secs(1) {
            looked = Instant::now();
            if !writes && !allowed() {
                break false;
            }
        }
    };
    let clicks = state.reader.borrow_mut().let_go();
    let grip = state.grip.borrow_mut().take();
    if let Some((tap, _awake)) = grip {
        tap.close();
    }
    clicks.iter().for_each(|c| send_again(c));
    if state.pointer.take().is_some() {
        CGAssociateMouseAndMouseCursorPosition(true);
    }
    drop(state);
    if !allowed {
        lost();
    }
}
