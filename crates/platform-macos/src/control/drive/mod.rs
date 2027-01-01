pub mod far;
pub mod keys;
mod session;
use keys::{Say, Whose};
use ol_core::{AppError, AppResult};
use session::Session;
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Mutex, MutexGuard, PoisonError,
};

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}
fn secure() -> bool {
    // SAFETY: status only.
    unsafe { IsSecureEventInputEnabled() != 0 }
}
pub fn check() -> AppResult<()> {
    crate::windows::require_access()?;
    if secure() || crate::apps::is_locked() {
        return Err(AppError::invalid("잠금이나 보안 입력 중에는 조작할 수 없습니다."));
    }
    Ok(())
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
pub enum Out {
    Mouse { buttons: u8, dx: i32, dy: i32, wheel: i32 },
    Say(Say),
    End,
}
pub trait Far: Send {
    fn there(&self) -> bool;
    fn tell(&self, o: &Out) -> bool;
}
static ON: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
pub fn is_on() -> bool {
    ON.load(SeqCst)
}
pub fn stop() {
    STOP.store(true, SeqCst);
    lock(&CURSOR).take();
}
pub fn interrupt() {
    stop();
    far::interrupt();
}

use objc2_core_foundation::{kCFRunLoopDefaultMode, CFMachPort, CFRetained, CFRunLoop, CFRunLoopRunResult};
use objc2_core_graphics::*;
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::NonNull,
    sync::{
        mpsc::{sync_channel, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Capture {
    kb: keys::Keyboard,
    buttons: u8,
}
impl Capture {
    fn event(&mut self, t: u32, key: u16, f: u64, whose: Whose, send: impl Fn(Out) -> bool) -> bool {
        self.kb.key(key, t != 11, f, whose).is_none_or(|s| send(Out::Say(s)))
    }
    fn report(&mut self, t: u32, f: u64, field: impl Fn(u32) -> i64, whose: Whose, send: impl Fn(Out) -> bool) -> bool {
        match t {
            10..=12 => {
                let k = field(9) as u16;
                if k == 57 && t == 12 {
                    return !self.kb.caps(f)
                        || (self.event(10, k, f, whose, &send) && self.event(11, k, f, whose, send));
                }
                self.event(t, k, f, whose, send)
            }
            14 => {
                if field(99) != 8 {
                    return true;
                }
                let data = field(149);
                let nx = (data >> 16) as isize;
                let nx = match nx {
                    19 => 17,
                    20 => 18,
                    _ => nx,
                };
                keys::MEDIA
                    .iter()
                    .find(|p| p.1 == nx)
                    .is_none_or(|p| send(Out::Say(Say::Media(if (data >> 8) & 255 == 10 { p.0 } else { 0 }))))
            }
            _ => {
                let (dx, dy, wheel) = match t {
                    5..=7 | 27 => (field(4) as i32, field(5) as i32, 0),
                    22 => {
                        let w =
                            if field(88) != 0 { field(96).saturating_mul(3) } else { field(11).saturating_mul(120) };
                        (0, 0, w.clamp(-2400, 2400) as i32)
                    }
                    _ => {
                        let bit = match t {
                            1 | 2 => 1,
                            3 | 4 => 2,
                            _ => 4,
                        };
                        if matches!(t, 1 | 3 | 25) {
                            self.buttons |= bit
                        } else {
                            self.buttons &= !bit
                        }
                        (0, 0, 0)
                    }
                };
                send(Out::Mouse { buttons: self.buttons, dx, dy, wheel })
            }
        }
    }
}
struct State {
    capture: RefCell<Capture>,
    tx: SyncSender<Out>,
    whose: Whose,
    live: Arc<Mutex<Session<()>>>,
}
impl State {
    fn running(&self) -> bool {
        !STOP.load(SeqCst) && lock(&self.live).get(Instant::now(), true, false).is_some() && !secure()
    }
}
fn escape(kind: u32, key: i64, flags: u64) -> bool {
    kind == 10 && matches!(key, 47 | 65) && flags & 0xc0000 == 0xc0000
}
unsafe extern "C-unwind" fn hear(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: the port is invalidated before State leaves this thread.
        let s = unsafe { &*info.cast::<State>() };
        if kind.0 > 27 || !s.running() {
            return Some(false);
        }
        // SAFETY: live input event for this callback.
        let e = unsafe { event.as_ref() };
        let field = |n| CGEvent::integer_value_field(Some(e), CGEventField(n));
        let flags = CGEvent::flags(Some(e)).bits();
        // Leave unrelated system events (including power management) with macOS.
        if kind.0 == 14 && (field(99) != 8 || !matches!(field(149) >> 16, 0 | 1 | 7 | 16..=20)) {
            return None;
        }
        if escape(kind.0, field(9), flags) {
            stop();
            return Some(true);
        }
        Some(s.capture.borrow_mut().report(kind.0, flags, field, s.whose, |o| s.tx.try_send(o).is_ok()))
    }))
    .unwrap_or(Some(false));
    match taken {
        None => event.as_ptr(),
        Some(true) => std::ptr::null_mut(),
        Some(false) => {
            stop();
            event.as_ptr()
        }
    }
}
struct Tap {
    port: CFRetained<CFMachPort>,
}
impl Drop for Tap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        self.port.invalidate();
        stop();
    }
}
// Lock, sleep and quit may interrupt the tap thread before it unwinds.
static CURSOR: Mutex<Option<Cursor>> = Mutex::new(None);
struct Cursor {
    display: u32,
    hidden: bool,
}
impl Drop for Cursor {
    fn drop(&mut self) {
        CGAssociateMouseAndMouseCursorPosition(true);
        if self.hidden {
            CGDisplayShowCursor(self.display);
        }
    }
}
fn listen(s: State, ready: SyncSender<()>) -> Option<()> {
    let mask = [1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 14, 22, 25, 26, 27].iter().fold(0u64, |m, i| m | (1u64 << i));
    // SAFETY: the callback runs only on this loop and the state outlives Tap.
    let port = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            mask,
            Some(hear),
            (&raw const s).cast_mut().cast(),
        )
    }?;
    let tap = Tap { port };
    let source = CFMachPort::new_run_loop_source(None, Some(&tap.port), 0)?;
    // SAFETY: process lifetime framework string.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::current()?.add_source(Some(&source), mode);
    CGEvent::tap_enable(&tap.port, true);
    {
        let mut cursor = lock(&CURSOR);
        if !s.running() || check().is_err() || !CGEvent::tap_is_enabled(&tap.port) {
            return None;
        }
        let mut guard = Cursor { display: CGMainDisplayID(), hidden: false };
        if CGAssociateMouseAndMouseCursorPosition(false) != CGError::Success {
            return None;
        }
        guard.hidden = CGDisplayHideCursor(guard.display) == CGError::Success;
        if !guard.hidden {
            return None;
        }
        *cursor = Some(guard);
    }
    ready.send(()).ok()?;
    let mut last = Instant::now();
    while s.running() {
        if last.elapsed() >= Duration::from_millis(40) {
            if check().is_err() || !CGEvent::tap_is_enabled(&tap.port) {
                break;
            }
            last = Instant::now();
        }
        if matches!(
            CFRunLoop::run_in_mode(mode, 0.01, true),
            CFRunLoopRunResult::Finished | CFRunLoopRunResult::Stopped
        ) {
            break;
        }
    }
    Some(())
}
struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        ON.store(false, SeqCst);
    }
}
struct Network(Arc<Mutex<Session<()>>>);
impl Drop for Network {
    fn drop(&mut self) {
        lock(&self.0).close();
    }
}
pub fn start(line: Box<dyn Far>, whose: Whose) -> AppResult<()> {
    check()?;
    if !line.there() || ON.swap(true, SeqCst) {
        return Err(AppError::invalid("조작을 시작할 수 없습니다."));
    }
    let running = Running;
    STOP.store(false, SeqCst);
    let (tx, rx) = sync_channel(256);
    let (ready, answer) = sync_channel(1);
    let live = Arc::new(Mutex::new(Session::new((), Instant::now())));
    let mut capture = Capture::default();
    capture.kb.caps(CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).bits());
    let s = State { capture: RefCell::new(capture), tx, whose, live: live.clone() };
    std::thread::spawn(move || {
        let _network = Network(live.clone());
        while !STOP.load(SeqCst) && line.there() {
            if lock(&live).get(Instant::now(), true, true).is_none() {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(o) => {
                    if !line.tell(&o) {
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
    });
    std::thread::spawn(move || {
        let _running = running;
        listen(s, ready);
    });
    answer.recv_timeout(Duration::from_secs(1)).map_err(|_| {
        stop();
        AppError::invalid("입력 제어를 시작하지 못했습니다. 손쉬운 사용과 입력 모니터링 권한을 확인하세요.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escape_is_local_before_remapping() {
        for k in [47, 65] {
            assert!(escape(10, k, 0xc0000));
            assert!(!escape(11, k, 0xc0000));
            assert!(!escape(10, k, 0x180000));
        }
    }
    #[test]
    fn buttons_drag_scroll_media_and_queue_failure() {
        let mut c = Capture::default();
        let report = |t, fields: &[(u32, i64)], check: fn(Out) -> bool| (t, fields.to_vec(), check);
        for (t, fields, check) in [
            report(1, &[], |o| matches!(o, Out::Mouse { buttons: 1, .. })),
            report(6, &[(4, -3), (5, 2)], |o| matches!(o, Out::Mouse { buttons: 1, dx: -3, dy: 2, .. })),
            report(2, &[], |o| matches!(o, Out::Mouse { buttons: 0, .. })),
            report(22, &[(11, -1)], |o| matches!(o, Out::Mouse { wheel: -120, .. })),
            report(14, &[(99, 8), (149, 0x100a00)], |o| matches!(o, Out::Say(Say::Media(0xcd)))),
        ] {
            let sent = std::cell::Cell::new(false);
            assert!(c.report(
                t,
                0,
                |i| fields.iter().find(|p| p.0 == i).map_or(0, |p| p.1),
                Whose::Windows,
                |o| {
                    sent.set(true);
                    check(o)
                }
            ));
            assert!(sent.get());
        }
        assert!(!c.report(5, 0, |_| 0, Whose::Mac, |_| false));
    }
}
