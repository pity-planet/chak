//! The volume and brightness keys. They are taken before the system sees them, so that its own sign does not appear, and
//! handed to the app, which does what they say. A tap on nothing but these keys; letters never pass through here. Keys
//! the app cannot serve right now, such as volume on an output without a level, go on to the system untouched, and so do
//! its shortcuts with Command, Control or Option.

use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub key: Key,
    /// With Shift and Option: a quarter of a step, as the system does it.
    pub fine: bool,
}
/// Whether a key is ours at this moment. Asked for every press and has to answer at once.
type Wants = Arc<dyn Fn(Key) -> bool + Send + Sync>;
type Listener = Arc<dyn Fn(Press) + Send + Sync>;

/// `NX_SYSDEFINED`, the kind of event the keys with a picture on them send.
const SYSTEM: u32 = 14;
const AUX_KEY: i16 = 8;

fn key_of(code: isize) -> Option<Key> {
    Some(match code {
        0 => Key::VolumeUp,
        1 => Key::VolumeDown,
        2 => Key::BrightnessUp,
        3 => Key::BrightnessDown,
        7 => Key::Mute,
        _ => return None,
    })
}
/// What a key does: it goes down, says so again and again while it is held, and comes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Down,
    Again,
    Up,
}
fn read(subtype: i16, data: isize) -> Option<(Key, Way)> {
    if subtype != AUX_KEY {
        return None;
    }
    let way = match ((data >> 8) & 0xff, data & 1) {
        (0xa, 0) => Way::Down,
        (0xa, _) => Way::Again,
        _ => Way::Up,
    };
    Some((key_of((data >> 16) & 0xffff)?, way))
}
/// With Command, Control or Option alone these keys are shortcuts of macOS: sound and display settings, mirroring, the
/// light of another display. Option is only ours together with Shift, for small steps.
fn ours(flags: CGEventFlags) -> bool {
    let has = |f| flags.contains(f);
    !has(CGEventFlags::MaskCommand)
        && !has(CGEventFlags::MaskControl)
        && (!has(CGEventFlags::MaskAlternate) || has(CGEventFlags::MaskShift))
}
/// The keys that went down here, one bit each. Whose a key is is decided when it goes down; it comes up the same way,
/// whatever else is pressed by then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Held(u8);
impl Held {
    /// Whether the event is taken, and whether it counts as a press. Silence is switched once however long the key is
    /// held; the levels go on moving.
    fn hear(&mut self, key: Key, way: Way, wanted: impl FnOnce() -> bool) -> (bool, bool) {
        let bit = 1 << key as u8;
        let held = self.0 & bit != 0;
        match way {
            Way::Up => {
                self.0 &= !bit;
                (held, false)
            }
            Way::Down if !held => {
                let taken = wanted();
                self.0 |= if taken { bit } else { 0 };
                (taken, taken)
            }
            Way::Down | Way::Again => (held, held && key != Key::Mute),
        }
    }
}

/// Subtype and data of a system event, read without making an NSEvent of it: AppKit does that with the keyboard layout,
/// which it only allows on the main thread, and Caps Lock would end the app.
fn parts(e: &CGEvent) -> Option<(i16, isize)> {
    const SUBTYPE: CGEventField = CGEventField(99);
    const DATA: CGEventField = CGEventField(149);
    let subtype = i16::try_from(CGEvent::integer_value_field(Some(e), SUBTYPE)).ok()?;
    Some((subtype, isize::try_from(CGEvent::integer_value_field(Some(e), DATA)).ok()?))
}

/// Marks the keys this app presses itself.
pub(crate) const OURS: i64 = 0x4f4c_4b59;

struct State {
    wants: Wants,
    tell: Listener,
    held: Cell<Held>,
    tap: RefCell<Option<CFRetained<CFMachPort>>>,
}

unsafe extern "C-unwind" fn on_event(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `info` is the State on the tap thread's stack, alive for as long as the run loop runs.
    let s = unsafe { &*info.cast::<State>() };
    // SAFETY: valid for the duration of the callback.
    let e = unsafe { event.as_ref() };
    match kind {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            // What came up in between was not heard.
            s.held.set(Held::default());
            if let Some(t) = s.tap.borrow().as_ref() {
                CGEvent::tap_enable(t, true);
            }
        }
        // Pressed by this app itself, see brightness.rs.
        CGEventType(SYSTEM) if CGEvent::integer_value_field(Some(e), CGEventField::EventSourceUserData) == OURS => {}
        CGEventType(SYSTEM) => {
            if let Some((key, way)) = parts(e).and_then(|(subtype, data)| read(subtype, data)) {
                let flags = CGEvent::flags(Some(e));
                let mut held = s.held.get();
                let (taken, counts) = held.hear(key, way, || ours(flags) && (s.wants)(key));
                s.held.set(held);
                if counts {
                    let fine = flags.contains(CGEventFlags::MaskShift) && flags.contains(CGEventFlags::MaskAlternate);
                    (s.tell)(Press { key, fine });
                }
                if taken {
                    return std::ptr::null_mut();
                }
            }
        }
        _ => {}
    }
    event.as_ptr()
}

struct Loop(CFRetained<CFRunLoop>);
// SAFETY: CFRunLoopStop may be called from any thread; nothing else is done with it.
unsafe impl Send for Loop {}
static RUNNING: Mutex<Option<(Loop, JoinHandle<()>)>> = Mutex::new(None);

/// It ends by itself when the person takes the right away.
pub fn is_running() -> bool {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|(_, t)| !t.is_finished())
}
pub fn stop() {
    if let Some((l, thread)) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() {
        crate::windows::end(&thread, || l.0.stop());
        let _ = thread.join();
    }
}
pub fn watch(wants: Wants, tell: Listener) -> AppResult<()> {
    stop();
    crate::windows::require_access()?;
    // Without room in between: a thread that becomes ready after nobody waits for it any more learns that, and ends.
    let (ready, started) = sync_channel::<Option<Loop>>(0);
    let thread = std::thread::spawn(move || run(wants, tell, &ready));
    match started.recv_timeout(Duration::from_secs(3)) {
        Ok(Some(l)) => {
            *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((l, thread));
            Ok(())
        }
        _ => Err(AppError::new(
            ErrorCode::PermissionDenied,
            "음량·밝기 키를 사용할 권한이 없습니다. 시스템 설정에서 손쉬운 사용 권한을 확인하세요.",
        )),
    }
}

fn run(wants: Wants, tell: Listener, ready: &SyncSender<Option<Loop>>) {
    let state = State { wants, tell, held: Cell::default(), tap: RefCell::new(None) };
    let mask: CGEventMask = 1 << SYSTEM;
    // SAFETY: the callback has the required signature; `state` outlives the run loop below, and the tap is invalidated
    // before `state` is dropped.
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
    let parts = tap.and_then(|t| Some((CFMachPort::new_run_loop_source(None, Some(&t), 0)?, CFRunLoop::current()?, t)));
    let Some((source, run_loop, tap)) = parts else {
        let _ = ready.send(None);
        return;
    };
    // SAFETY: a constant string exported by Core Foundation.
    let mode = unsafe { kCFRunLoopCommonModes };
    run_loop.add_source(Some(&source), mode);
    CGEvent::tap_enable(&tap, true);
    *state.tap.borrow_mut() = Some(tap.clone());
    if ready.send(Some(Loop(run_loop.clone()))).is_ok() {
        crate::windows::run_while_allowed();
    }
    CGEvent::tap_enable(&tap, false);
    run_loop.remove_source(Some(&source), mode);
    tap.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_five_keys_are_read() {
        // Volume up goes down, repeats, comes up.
        assert_eq!(read(8, 0x0000_0a00), Some((Key::VolumeUp, Way::Down)));
        assert_eq!(read(8, 0x0000_0a01), Some((Key::VolumeUp, Way::Again)));
        assert_eq!(read(8, 0x0000_0b00), Some((Key::VolumeUp, Way::Up)));
        assert_eq!(read(8, 0x0003_0a00), Some((Key::BrightnessDown, Way::Down)));
        assert_eq!(read(8, 0x0007_0a00), Some((Key::Mute, Way::Down)));
        // Play, eject, and events of another sort.
        assert_eq!(read(8, 0x0010_0a00), None);
        assert_eq!(read(8, 0x000e_0a00), None);
        assert_eq!(read(7, 0x0000_0a00), None);
    }
    #[test]
    fn the_parts_are_those_appkit_sees() {
        use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
        let data = (3 << 16) | (0xa << 8);
        let n = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            objc2_foundation::NSPoint::new(0.0, 0.0),
            NSEventModifierFlags(0xa00),
            0.0,
            0,
            None,
            AUX_KEY,
            data,
            -1,
        );
        let e = n.and_then(|n| n.CGEvent()).unwrap();
        assert_eq!(parts(&e), Some((AUX_KEY, data)));
        assert_eq!(parts(&e).and_then(|(s, d)| read(s, d)), Some((Key::BrightnessDown, Way::Down)));
    }
    #[test]
    fn shortcuts_of_the_system_stay_its_own() {
        use CGEventFlags as F;
        let none = F::empty();
        for mine in [none, F::MaskShift, F::MaskShift | F::MaskAlternate, F::MaskAlphaShift, F::MaskSecondaryFn] {
            assert!(ours(mine), "{mine:?}");
        }
        let all = F::MaskShift | F::MaskAlternate;
        for theirs in [F::MaskCommand, F::MaskControl, F::MaskAlternate, F::MaskControl | all, F::MaskCommand | all] {
            assert!(!ours(theirs), "{theirs:?}");
        }
    }
    #[test]
    fn a_key_comes_up_the_way_it_went_down() {
        let mut h = Held::default();
        // Taken as a whole, also when Option is pressed before it comes up.
        assert_eq!(h.hear(Key::VolumeUp, Way::Down, || true), (true, true));
        assert_eq!(h.hear(Key::VolumeUp, Way::Again, || false), (true, true));
        assert_eq!(h.hear(Key::VolumeUp, Way::Up, || false), (true, false));
        // Left to the system as a whole, also when Option is let go first.
        assert_eq!(h.hear(Key::VolumeUp, Way::Down, || false), (false, false));
        assert_eq!(h.hear(Key::VolumeUp, Way::Again, || true), (false, false));
        assert_eq!(h.hear(Key::VolumeUp, Way::Up, || true), (false, false));
        assert_eq!(h, Held::default());
    }
    #[test]
    fn a_held_mute_key_counts_once() {
        let mut h = Held::default();
        assert_eq!(h.hear(Key::Mute, Way::Down, || true), (true, true));
        // Some keyboards say "again", others say that it goes down once more.
        for way in [Way::Again, Way::Down, Way::Again] {
            assert_eq!(h.hear(Key::Mute, way, || true), (true, false));
        }
        assert_eq!(h.hear(Key::Mute, Way::Up, || true), (true, false));
        assert_eq!(h.hear(Key::Mute, Way::Down, || true), (true, true));
    }
}
