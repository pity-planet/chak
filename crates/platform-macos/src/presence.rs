//! Whether somebody is at the computer, and how it is powered.

use block2::RcBlock;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName, NSString,
};
use ol_core::platform::{Battery, Presence};
use ol_core::AppResult;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub fn idle_seconds() -> f64 {
    // "Any event" is all bits set, as the header defines it.
    CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, CGEventType(u32::MAX))
}

/// Whether a mouse button went down in the last seconds.
pub fn pressed_within(seconds: f64) -> bool {
    CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, CGEventType::LeftMouseDown)
        < seconds
}

fn hear(center: &NSNotificationCenter, name: &NSNotificationName, tell: impl Fn() + 'static) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| tell());
    // SAFETY: the observer is meant to stay for good.
    std::mem::forget(unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) });
}

/// Lives as long as this app does.
pub fn watch(listener: Arc<dyn Fn(Presence) + Send + Sync>) -> AppResult<()> {
    crate::displays::on_main(move |_| {
        let all = NSDistributedNotificationCenter::defaultCenter();
        let space = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: framework constants.
        let (sleep, wake) = unsafe { (NSWorkspaceWillSleepNotification, NSWorkspaceDidWakeNotification) };
        let locked = NSString::from_str("com.apple.screenIsLocked");
        let unlocked = NSString::from_str("com.apple.screenIsUnlocked");
        for (center, name, what) in [
            (&**all, &*locked, Presence::Locked),
            (&**all, &*unlocked, Presence::Unlocked),
            (&*space, sleep, Presence::Asleep),
            (&*space, wake, Presence::Awake),
        ] {
            let l = listener.clone();
            hear(center, name, move || l(what));
        }
        // SAFETY: a framework constant.
        let clock = unsafe { objc2_foundation::NSSystemClockDidChangeNotification };
        hear(&NSNotificationCenter::defaultCenter(), clock, move || listener(Presence::ClockSet));
    })
}

/// Tells when the person gives this app the right to other apps' windows and keys, or takes it away.
pub fn watch_access(listener: impl Fn(bool) + Send + Sync + 'static) -> AppResult<()> {
    let listener = Arc::new(listener);
    let last = Arc::new(AtomicBool::new(crate::ax_trusted()));
    crate::displays::on_main(move |_| {
        let all = NSDistributedNotificationCenter::defaultCenter();
        hear(&all, &NSString::from_str("com.apple.accessibility.api"), move || {
            let (listener, last) = (listener.clone(), last.clone());
            // It is said for every app, and before the system has written it down.
            std::thread::spawn(move || {
                for wait in [0, 200, 800] {
                    std::thread::sleep(Duration::from_millis(wait));
                    let now = crate::ax_trusted();
                    if last.swap(now, Ordering::SeqCst) != now {
                        listener(now);
                    }
                }
            });
        });
    })
}
pub fn watch_accessibility(listener: impl Fn() + Send + 'static) -> AppResult<()> {
    crate::displays::on_main(move |_| {
        // SAFETY: a framework constant.
        let name = unsafe { objc2_app_kit::NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
        hear(&NSWorkspace::sharedWorkspace().notificationCenter(), name, listener);
    })
}
pub fn watch_displays(listener: Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
    crate::displays::on_main(move |_| {
        // SAFETY: a framework constant.
        let name = unsafe { objc2_app_kit::NSApplicationDidChangeScreenParametersNotification };
        hear(&NSNotificationCenter::defaultCenter(), name, move || listener());
    })
}

#[link(name = "IOKit", kind = "framework")]
extern "C-unwind" {
    fn IOPSCopyPowerSourcesInfo() -> *const CFType;
    fn IOPSCopyPowerSourcesList(blob: *const CFType) -> *const CFArray;
    fn IOPSGetPowerSourceDescription(blob: *const CFType, source: *const CFType) -> *const CFDictionary;
}

pub fn battery() -> Option<Battery> {
    // SAFETY: the two Copy functions give references we own, the Get function one that lives as long as the blob.
    unsafe {
        let blob = CFRetained::from_raw(NonNull::new(IOPSCopyPowerSourcesInfo().cast_mut())?);
        let list = CFRetained::from_raw(NonNull::new(IOPSCopyPowerSourcesList(&*blob).cast_mut())?);
        let list: CFRetained<CFArray<CFType>> = CFRetained::cast_unchecked(list);
        for source in list.iter() {
            let Some(d) = IOPSGetPowerSourceDescription(&*blob, &*source).as_ref() else { continue };
            let d: &CFDictionary<CFString, CFType> = &*std::ptr::from_ref(d).cast();
            let text = |k: &str| d.get(&CFString::from_str(k))?.downcast_ref::<CFString>().map(ToString::to_string);
            let number = |k: &str| d.get(&CFString::from_str(k))?.downcast_ref::<CFNumber>()?.as_i64();
            let flag = |k: &str| {
                d.get(&CFString::from_str(k))
                    .is_some_and(|v| v.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
            };
            if text("Type").as_deref() != Some("InternalBattery") {
                continue;
            }
            let (now, full) = (number("Current Capacity")?, number("Max Capacity").filter(|m| *m > 0)?);
            let charging = flag("Is Charging");
            let left = number(if charging { "Time to Full Charge" } else { "Time to Empty" });
            return Some(Battery {
                percent: u8::try_from((now * 100 / full).clamp(0, 100)).unwrap_or(0),
                charging,
                plugged: text("Power Source State").as_deref() == Some("AC Power"),
                minutes_left: left.filter(|m| *m > 0).and_then(|m| u32::try_from(m).ok()),
            });
        }
        None
    }
}

pub fn local_offset(at: i64) -> i32 {
    // SAFETY: all-zero is a valid `tm`; both pointers are valid for the call.
    unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&at, &mut t).is_null() {
            return 0;
        }
        i32::try_from(t.tm_gmtoff / 60).unwrap_or(0)
    }
}
