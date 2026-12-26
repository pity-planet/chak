//! Switching Spaces has no public API. This presses the standard Control+arrow shortcut and then waits for the public
//! "active Space changed" notification, so success is only reported when macOS really switched.

use crate::displays::on_main;
use block2::RcBlock;
use objc2_app_kit::{NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
use objc2_foundation::NSNotification;
use ol_core::{AppError, AppResult, ErrorCode};
use std::ptr::NonNull;
use std::sync::mpsc::channel;
use std::time::Duration;

const LEFT_ARROW: u16 = 123;
const RIGHT_ARROW: u16 = 124;

/// Tells whenever another desktop is there, full screen included. Lives as long as this app does.
pub fn watch(listener: impl Fn() + Send + Sync + 'static) -> AppResult<()> {
    on_main(move |_| {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| listener());
        // SAFETY: a system notification name; the block only calls the listener.
        let token = unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceActiveSpaceDidChangeNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(token);
    })
}

/// Whether an app fills the screen on a desktop of its own. No window of another app may come there by itself. A system
/// without these calls counts as an ordinary desktop.
pub fn is_full() -> bool {
    type Connection = unsafe extern "C" fn() -> i32;
    type Active = unsafe extern "C" fn(i32) -> u64;
    type KindOf = unsafe extern "C" fn(i32, u64) -> i32;
    static API: std::sync::OnceLock<Option<(Connection, Active, KindOf)>> = std::sync::OnceLock::new();
    const FULL: i32 = 4;
    let found = API.get_or_init(|| {
        // SAFETY: plain look-ups; the types are those window managers have used since macOS 10.11.
        unsafe {
            let path = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
            let sky = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY);
            if sky.is_null() {
                return None;
            }
            let find = |name: &std::ffi::CStr| {
                let p = libc::dlsym(sky, name.as_ptr());
                (!p.is_null()).then_some(p)
            };
            Some((
                std::mem::transmute::<*mut libc::c_void, Connection>(find(c"SLSMainConnectionID")?),
                std::mem::transmute::<*mut libc::c_void, Active>(find(c"SLSGetActiveSpace")?),
                std::mem::transmute::<*mut libc::c_void, KindOf>(find(c"SLSSpaceGetType")?),
            ))
        }
    });
    // SAFETY: calls that only answer.
    found.as_ref().is_some_and(|(me, active, kind)| unsafe { kind(me(), active(me())) == FULL })
}

pub fn step(forward: bool) -> AppResult<()> {
    let key = if forward { RIGHT_ARROW } else { LEFT_ARROW };
    let events: Vec<_> =
        [true, false].into_iter().filter_map(|down| CGEvent::new_keyboard_event(None, key, down)).collect();
    if events.len() != 2 {
        return Err(AppError::internal("데스크톱을 전환하지 못했습니다."));
    }
    let (tx, rx) = channel();
    let observer = on_main(move |_| {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            let _ = tx.send(());
        });
        // SAFETY: a system notification name; the block only sends on a channel.
        let token = unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceActiveSpaceDidChangeNotification),
                None,
                None,
                &block,
            )
        };
        Token(token)
    })?;
    for e in &events {
        // Arrow keys carry these two flags on a real keyboard; the shortcut is not recognised without them.
        CGEvent::set_flags(
            Some(e),
            CGEventFlags::MaskControl | CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad,
        );
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
    }
    crate::actions::let_go();
    let switched = rx.recv_timeout(Duration::from_millis(1500)).is_ok();
    on_main(move |_| {
        let observer = observer;
        // SAFETY: removes exactly the observer added above.
        unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver((*observer.0).as_ref()) };
    })?;
    if switched {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::NotFound,
            "데스크톱이 전환되지 않았습니다. 그쪽에 데스크톱이 있는지, 시스템 설정에서 단축키가 켜져 있는지 확인하세요.",
        ))
    }
}

struct Token(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>);
// SAFETY: only created and used on the main thread; the other thread merely carries it between two main-thread calls.
unsafe impl Send for Token {}
