//! Plain Backspace in Finder's file list → Finder's own "Move to Trash".
//!
//! One active event tap for key-down events on its own thread. Every key but Backspace is handed on at once; only
//! the moment is remembered, never which key it was. The tap exists only while the feature is on.

use crate::ax;
use crate::finder::{FileId, Gate, Refusal};
use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use ol_core::platform::{TrashListener, TrashOutcome};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const BACKSPACE: i64 = 51;
/// A key press must not feel late, so Finder gets little time to answer.
const KEY_TIMEOUT_SECONDS: f32 = 0.08;
const MAX_TAP_TIMEOUTS: u32 = 3;
const STILL_TYPING: Duration = Duration::from_millis(1200);
/// Longer than this and the user may have moved on.
const PATIENCE: Duration = Duration::from_millis(400);

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

struct Shared {
    listener: TrashListener,
    busy: AtomicBool,
    timeouts: AtomicU32,
    alive: AtomicBool,
}

struct TapState {
    shared: Arc<Shared>,
    gate: RefCell<Gate>,
    tap: RefCell<Option<CFRetained<CFMachPort>>>,
    work: Sender<Vec<FileId>>,
    /// When another key was last pressed.
    typed: Cell<Option<Instant>>,
}

struct RunLoopRef(CFRetained<CFRunLoop>);
// SAFETY: CFRunLoopStop is documented to be callable from any thread; nothing else is done with it.
unsafe impl Send for RunLoopRef {}

struct Running {
    shared: Arc<Shared>,
    run_loop: RunLoopRef,
    thread: JoinHandle<()>,
}

#[derive(Default)]
pub struct Backspace {
    running: Mutex<Option<Running>>,
}

fn modifiers() -> CGEventFlags {
    CGEventFlags::MaskShift
        | CGEventFlags::MaskControl
        | CGEventFlags::MaskAlternate
        | CGEventFlags::MaskCommand
        | CGEventFlags::MaskSecondaryFn
}

/// Returns true when the key was taken.
fn take(state: &TapState, event: &CGEvent) -> bool {
    let field = |f| CGEvent::integer_value_field(Some(event), f);
    if field(CGEventField::KeyboardEventKeycode) != BACKSPACE {
        // Only when, never which.
        state.typed.set(Some(Instant::now()));
        return false;
    }
    if CGEvent::flags(Some(event)).intersects(modifiers()) || field(CGEventField::KeyboardEventAutorepeat) != 0 {
        return false;
    }
    // SAFETY: argument-free status query.
    if unsafe { IsSecureEventInputEnabled() } != 0 || state.shared.busy.load(Ordering::SeqCst) {
        return false;
    }
    // Right after another key somebody is still typing: a name to jump to, or a syllable that is being put together.
    if state.typed.get().is_some_and(|t| t.elapsed() < STILL_TYPING) {
        return false;
    }
    let start = Instant::now();
    let mut gate = state.gate.borrow_mut();
    match gate.check() {
        Ok(first) => {
            // Looked at twice, so a selection that is just changing is never acted on. The key is only taken once
            // Finder has the command; until then every doubt hands it on.
            let same = gate.check().is_ok_and(|now| now.window == first.window && now.files == first.files);
            let go = same
                && start.elapsed() < PATIENCE
                // SAFETY: argument-free status query.
                && unsafe { IsSecureEventInputEnabled() } == 0
                && state.shared.alive.load(Ordering::SeqCst)
                && gate.press();
            if go {
                state.shared.busy.store(true, Ordering::SeqCst);
                let _ = state.work.send(first.files);
            } else {
                (state.shared.listener)(TrashOutcome::Left("changed"));
            }
            go
        }
        Err(Refusal::NotFinder) => false,
        Err(r) => {
            (state.shared.listener)(TrashOutcome::Left(reason(r)));
            false
        }
    }
}

fn reason(r: Refusal) -> &'static str {
    match r {
        Refusal::NotFinder => "not_finder",
        Refusal::NotFileList => "not_file_list",
        Refusal::NoSelection => "no_selection",
        Refusal::UnknownItems => "unknown_items",
        Refusal::InTrash => "in_trash",
        Refusal::NoTrash => "no_trash",
        Refusal::Cloud => "cloud",
        Refusal::NoCommand => "no_command",
    }
}

unsafe extern "C-unwind" fn on_event(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `info` is the TapState that lives on the tap thread's stack for as long as the run loop runs.
    let state = unsafe { &*info.cast::<TapState>() };
    let pass = event.as_ptr();
    match kind {
        CGEventType::KeyDown => {
            // SAFETY: the event is valid for the duration of the callback.
            if take(state, unsafe { event.as_ref() }) {
                return std::ptr::null_mut();
            }
        }
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            let again = kind == CGEventType::TapDisabledByUserInput
                || state.shared.timeouts.fetch_add(1, Ordering::SeqCst) < MAX_TAP_TIMEOUTS;
            if again {
                if let Some(t) = state.tap.borrow().as_ref() {
                    CGEvent::tap_enable(t, true);
                }
            } else {
                // Too slow too often: stay out of the way until the user turns the feature on again.
                state.shared.alive.store(false, Ordering::SeqCst);
                (state.shared.listener)(TrashOutcome::Stopped);
                if let Some(l) = CFRunLoop::current() {
                    l.stop();
                }
            }
        }
        _ => {}
    }
    pass
}

/// Watches the files arrive in the Trash. They keep their identity on the way, so a file of the same name that lay
/// there before is not taken for one of them.
fn carry_out(files: &[FileId]) -> TrashOutcome {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        std::thread::sleep(Duration::from_millis(120));
        let here = crate::finder::in_trash();
        let arrived = |f: &FileId| {
            let gone = matches!(f.path.try_exists(), Ok(false));
            // Without the right to look into the Trash, being gone from its place is all that can be known.
            gone && here.as_ref().is_none_or(|ids| ids.contains(&(f.volume, f.number)))
        };
        let left = files.iter().filter(|f| !arrived(f)).count();
        if left == 0 {
            return TrashOutcome::Moved { count: files.len() };
        }
        if Instant::now() > deadline {
            return TrashOutcome::Unconfirmed { left };
        }
    }
}

impl Backspace {
    pub fn is_on(&self) -> bool {
        let r = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        r.as_ref().is_some_and(|r| r.shared.alive.load(Ordering::SeqCst))
    }

    pub fn start(&self, listener: TrashListener) -> AppResult<()> {
        crate::windows::require_access()?;
        self.stop();
        let shared = Arc::new(Shared {
            listener,
            busy: AtomicBool::new(false),
            timeouts: AtomicU32::new(0),
            alive: AtomicBool::new(true),
        });
        let (work, jobs) = channel::<Vec<FileId>>();
        let worker = shared.clone();
        std::thread::spawn(move || {
            for files in jobs {
                let outcome = carry_out(&files);
                (worker.listener)(outcome);
                // Finder may select a neighbour now; a hasty second press should not take that one along.
                std::thread::sleep(Duration::from_millis(250));
                worker.busy.store(false, Ordering::SeqCst);
            }
        });
        let (ready, started) = channel::<Option<RunLoopRef>>();
        let for_thread = shared.clone();
        let thread = std::thread::spawn(move || tap_thread(for_thread, work, &ready));
        match started.recv_timeout(Duration::from_secs(3)) {
            Ok(Some(run_loop)) => {
                *self.running.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Running { shared, run_loop, thread });
                Ok(())
            }
            _ => Err(AppError::new(
                ErrorCode::PermissionDenied,
                "키 입력을 확인할 권한이 없습니다. 시스템 설정에서 손쉬운 사용 권한을 확인하세요.",
            )),
        }
    }

    pub fn stop(&self) {
        let old = self.running.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(r) = old {
            r.shared.alive.store(false, Ordering::SeqCst);
            crate::windows::end(&r.thread, || r.run_loop.0.stop());
            let _ = r.thread.join();
        }
    }
}

impl Drop for Backspace {
    fn drop(&mut self) {
        self.stop();
    }
}

fn tap_thread(shared: Arc<Shared>, work: Sender<Vec<FileId>>, ready: &Sender<Option<RunLoopRef>>) {
    ax::set_thread_timeout(KEY_TIMEOUT_SECONDS);
    let state = TapState {
        shared: shared.clone(),
        gate: RefCell::default(),
        tap: RefCell::new(None),
        work,
        typed: Cell::new(None),
    };
    state.gate.borrow_mut().warm_up();
    let mask: CGEventMask = 1 << CGEventType::KeyDown.0;
    // SAFETY: the callback matches the required signature; `state` outlives the run loop below, and the tap is
    // invalidated before `state` is dropped.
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
    let _ = ready.send(Some(RunLoopRef(run_loop.clone())));
    crate::windows::run_while_allowed();
    CGEvent::tap_enable(&tap, false);
    run_loop.remove_source(Some(&source), mode);
    tap.invalidate();
    shared.alive.store(false, Ordering::SeqCst);
}
