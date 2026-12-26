//! The right button, held. A short press goes to the app under the pointer as always; one that stays opens the ring.
//! To know which it is, the press waits here until it is let go, moved or held for a moment. Only the right button is
//! seen, and only while the function is on. With a hidden pointer, in games, everything passes untouched.

use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType, CGMouseButton,
};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// What the ring hears. Places are points of the screen from its upper left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Held {
    /// Held long enough at this place.
    Open(f64, f64),
    /// Moved with the button still down.
    Moved(f64, f64),
    /// Let go there.
    Up(f64, f64),
}
pub type Listener = Arc<dyn Fn(Held) + Send + Sync>;

/// So long it has to stay, and so far it may tremble meanwhile.
const LONG: Duration = Duration::from_millis(330);
const STILL: f64 = 5.0;
/// Marks a press that was sent by this app and is meant for the app below.
const OURS: i64 = 0x4f4c_5249;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Idle,
    /// Down since then, and nobody knows of it yet. The number tells one press from the next.
    Waits(u64, f64, f64),
    /// It went on to the app.
    Theirs,
    /// The ring is open.
    Ours,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Pass,
    Swallow,
    /// First the press that waited, then this one.
    Both,
    Tell(Held),
}
#[derive(Debug, Default)]
struct Button {
    phase: Phase,
    count: u64,
}
impl Button {
    fn down(&mut self, x: f64, y: f64, plain: bool) -> Do {
        if !plain {
            self.phase = Phase::Theirs;
            return Do::Pass;
        }
        self.count += 1;
        self.phase = Phase::Waits(self.count, x, y);
        Do::Swallow
    }
    fn moved(&mut self, x: f64, y: f64) -> Do {
        match self.phase {
            Phase::Waits(_, x0, y0) if (x - x0).hypot(y - y0) <= STILL => Do::Swallow,
            Phase::Waits(..) => {
                self.phase = Phase::Theirs;
                Do::Both
            }
            Phase::Ours => Do::Tell(Held::Moved(x, y)),
            Phase::Idle | Phase::Theirs => Do::Pass,
        }
    }
    fn up(&mut self, x: f64, y: f64) -> Do {
        match std::mem::take(&mut self.phase) {
            Phase::Waits(..) => Do::Both,
            Phase::Ours => Do::Tell(Held::Up(x, y)),
            Phase::Idle | Phase::Theirs => Do::Pass,
        }
    }
    /// The time is over for that press.
    fn late(&mut self, count: u64) -> Option<Held> {
        match self.phase {
            Phase::Waits(n, x, y) if n == count => {
                self.phase = Phase::Ours;
                Some(Held::Open(x, y))
            }
            _ => None,
        }
    }
}

struct State {
    button: Arc<Mutex<Button>>,
    listener: Listener,
    /// The press that waits, as it came.
    waiting: RefCell<Option<CFRetained<CGEvent>>>,
    tap: RefCell<Option<CFRetained<CFMachPort>>>,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGCursorIsVisible() -> u32;
}

/// A press this app answers for: without keys held, with the pointer in sight, and not one it sent itself.
fn plain(e: &CGEvent) -> bool {
    let keys = CGEventFlags::MaskShift
        | CGEventFlags::MaskControl
        | CGEventFlags::MaskAlternate
        | CGEventFlags::MaskCommand
        | CGEventFlags::MaskSecondaryFn;
    // SAFETY: a query without arguments.
    let seen = unsafe { CGCursorIsVisible() } != 0;
    seen && !CGEvent::flags(Some(e)).intersects(keys)
}
fn sent(e: &CGEvent) -> bool {
    CGEvent::integer_value_field(Some(e), CGEventField::EventSourceUserData) == OURS
}

unsafe extern "C-unwind" fn on_event(
    proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `info` is the State on the stack of the thread whose loop runs this.
    let s = unsafe { &*info.cast::<State>() };
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        s.button.lock().unwrap_or_else(PoisonError::into_inner).phase = Phase::Idle;
        s.waiting.take();
        if let Some(t) = s.tap.borrow().as_ref() {
            CGEvent::tap_enable(t, true);
        }
        return event.as_ptr();
    }
    // SAFETY: valid for the length of the call.
    let e = unsafe { event.as_ref() };
    if sent(e) {
        return event.as_ptr();
    }
    let at = CGEvent::location(Some(e));
    let what = {
        let mut b = s.button.lock().unwrap_or_else(PoisonError::into_inner);
        match kind {
            CGEventType::RightMouseDown => b.down(at.x, at.y, plain(e)),
            CGEventType::RightMouseDragged => b.moved(at.x, at.y),
            _ => b.up(at.x, at.y),
        }
    };
    match what {
        Do::Pass => event.as_ptr(),
        Do::Swallow => {
            if kind == CGEventType::RightMouseDown {
                *s.waiting.borrow_mut() = CGEvent::new_copy(Some(e));
                let count = s.button.lock().unwrap_or_else(PoisonError::into_inner).count;
                let (button, tell) = (s.button.clone(), s.listener.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(LONG);
                    let open = button.lock().unwrap_or_else(PoisonError::into_inner).late(count);
                    if let Some(h) = open {
                        tell(h);
                    }
                });
            }
            std::ptr::null_mut()
        }
        Do::Both => {
            if let Some(first) = s.waiting.take() {
                // SAFETY: `proxy` is the one of this call. It goes on from here and does not come by again.
                unsafe { CGEvent::tap_post_event(proxy, Some(&first)) };
            }
            event.as_ptr()
        }
        Do::Tell(h) => {
            (s.listener)(h);
            std::ptr::null_mut()
        }
    }
}

/// An ordinary right click at a place, for the menu of the app there.
pub fn click(x: f64, y: f64) -> AppResult<()> {
    for kind in [CGEventType::RightMouseDown, CGEventType::RightMouseUp] {
        let e = CGEvent::new_mouse_event(None, kind, CGPoint::new(x, y), CGMouseButton::Right)
            .ok_or_else(|| AppError::internal("메뉴를 열지 못했습니다."))?;
        CGEvent::set_integer_value_field(Some(&e), CGEventField::EventSourceUserData, OURS);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        std::thread::sleep(Duration::from_millis(12));
    }
    Ok(())
}

struct Loop(CFRetained<CFRunLoop>);
// SAFETY: CFRunLoopStop may be called from any thread; nothing else is done with it.
unsafe impl Send for Loop {}
static RUNNING: Mutex<Option<(Loop, JoinHandle<()>)>> = Mutex::new(None);

pub fn is_on() -> bool {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|(_, t)| !t.is_finished())
}
pub fn stop() {
    let old = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some((run_loop, thread)) = old {
        crate::windows::end(&thread, || run_loop.0.stop());
        let _ = thread.join();
    }
}
pub fn start(listener: Listener) -> AppResult<()> {
    crate::windows::require_access()?;
    stop();
    let (ready, started) = channel();
    let thread = std::thread::spawn(move || {
        let state = State { button: Arc::default(), listener, waiting: RefCell::default(), tap: RefCell::default() };
        let bit = |k: CGEventType| 1u64 << k.0;
        let mask: CGEventMask =
            bit(CGEventType::RightMouseDown) | bit(CGEventType::RightMouseUp) | bit(CGEventType::RightMouseDragged);
        // SAFETY: the callback has the required signature; `state` outlives the loop below, and the tap is ended first.
        let tap = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                mask,
                Some(on_event),
                (&raw const state).cast_mut().cast(),
            )
        };
        let parts =
            tap.and_then(|t| Some((CFMachPort::new_run_loop_source(None, Some(&t), 0)?, CFRunLoop::current()?, t)));
        let Some((source, run_loop, tap)) = parts else {
            let _ = ready.send(None);
            return;
        };
        // SAFETY: a constant string exported by Core Foundation.
        let mode = unsafe { kCFRunLoopCommonModes };
        run_loop.add_source(Some(&source), mode);
        CGEvent::tap_enable(&tap, true);
        *state.tap.borrow_mut() = Some(tap.clone());
        let _ = ready.send(Some(Loop(run_loop.clone())));
        crate::windows::run_while_allowed();
        CGEvent::tap_enable(&tap, false);
        run_loop.remove_source(Some(&source), mode);
        tap.invalidate();
        // A press that still waits belongs to the app below.
        if let Some(first) = state.waiting.take() {
            let waits = matches!(state.button.lock().unwrap_or_else(PoisonError::into_inner).phase, Phase::Waits(..));
            if waits {
                CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&first));
            }
        }
    });
    match started.recv_timeout(Duration::from_secs(3)) {
        Ok(Some(run_loop)) => {
            *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((run_loop, thread));
            Ok(())
        }
        _ => Err(AppError::new(ErrorCode::PermissionDenied, "시스템 설정에서 손쉬운 사용을 허용하세요.")),
    }
}

/// What lies under the pointer: the file in Finder there, with all others that are chosen when it is one of them; in any
/// other app the text that is chosen.
pub fn under(x: f64, y: f64) -> ol_core::platform::Selected {
    use ol_core::platform::Selected;
    let finder = crate::finder::app();
    let there = crate::windows::under(x, y).map(|(pid, _)| crate::ax::Element::app(pid));
    let chosen = crate::finder::selection().unwrap_or_default();
    // Nothing there is the desktop, which is Finder's.
    let in_finder = there.is_none() || there == finder;
    if !in_finder {
        return if matches!(chosen, Selected::Text(_)) { chosen } else { Selected::Nothing };
    }
    let Some(file) = finder.and_then(|f| crate::finder::file_at(&f, x, y)) else { return Selected::Nothing };
    match chosen {
        Selected::Files(all) if all.contains(&file) => Selected::Files(all),
        _ => Selected::Files(vec![file]),
    }
}

/// Opens the AirDrop window of the system for these files.
pub fn airdrop(paths: &[std::path::PathBuf]) -> AppResult<()> {
    let paths = paths.to_vec();
    crate::displays::on_main(move |_| {
        use objc2::runtime::AnyObject;
        use objc2_app_kit::{NSSharingService, NSSharingServiceNameSendViaAirDrop};
        use objc2_foundation::{NSArray, NSString, NSURL};
        // SAFETY: a constant string exported by AppKit.
        let service = NSSharingService::sharingServiceNamed(unsafe { NSSharingServiceNameSendViaAirDrop });
        let urls: Vec<_> =
            paths.iter().map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()))).collect();
        let items: Vec<&AnyObject> = urls.iter().map(|u| -> &AnyObject { u }).collect();
        let items = NSArray::from_slice(&items);
        // SAFETY: file addresses are what AirDrop takes.
        match service.filter(|s| unsafe { s.canPerformWithItems(Some(&items)) }) {
            Some(s) => {
                // SAFETY: as above.
                unsafe { s.performWithItems(&items) };
                Ok(())
            }
            None => Err(AppError::unsupported("이 항목은 AirDrop으로 보낼 수 없습니다.")),
        }
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_short_press_reaches_the_app_whole() {
        let mut b = Button::default();
        assert_eq!([b.down(5.0, 5.0, true), b.moved(7.0, 6.0), b.up(7.0, 6.0)], [Do::Swallow, Do::Swallow, Do::Both]);
        // Its time runs out later and means nothing any more, also not for the next press.
        assert_eq!(b.late(1), None);
        b.down(5.0, 5.0, true);
        assert_eq!(b.late(1), None);
    }
    #[test]
    fn a_held_one_is_ours_to_the_end() {
        let mut b = Button::default();
        b.down(50.0, 60.0, true);
        assert_eq!(b.late(1), Some(Held::Open(50.0, 60.0)));
        assert_eq!(b.moved(90.0, 60.0), Do::Tell(Held::Moved(90.0, 60.0)));
        assert_eq!(b.up(120.0, 60.0), Do::Tell(Held::Up(120.0, 60.0)));
        assert_eq!(b.up(120.0, 60.0), Do::Pass);
    }
    #[test]
    fn dragging_and_presses_with_a_key_are_theirs() {
        let mut b = Button::default();
        b.down(0.0, 0.0, true);
        assert_eq!([b.moved(6.0, 0.0), b.moved(9.0, 0.0)], [Do::Both, Do::Pass]);
        assert_eq!((b.late(1), b.up(9.0, 0.0)), (None, Do::Pass));
        assert_eq!([b.down(0.0, 0.0, false), b.moved(1.0, 0.0), b.up(1.0, 0.0)], [Do::Pass; 3]);
    }
}
