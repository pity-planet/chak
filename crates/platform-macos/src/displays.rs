use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFRetained, CFUUID};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString};
use ol_core::window::{Display, Rect};
use ol_core::{AppError, AppResult};
use std::ptr::NonNull;

#[link(name = "ColorSync", kind = "framework")]
extern "C" {
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *mut CFUUID;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGDisplayIsBuiltin(display: u32) -> u32;
    fn CGGetActiveDisplayList(max: u32, out: *mut u32, count: *mut u32) -> i32;
}

/// Runs on the main thread and waits. The main thread itself must never wait for a caller of this.
pub fn on_main<T: Send>(work: impl FnOnce(MainThreadMarker) -> T + Send) -> AppResult<T> {
    if let Some(m) = MainThreadMarker::new() {
        return Ok(work(m));
    }
    let mut out = None;
    DispatchQueue::main().exec_sync(|| out = MainThreadMarker::new().map(work));
    out.ok_or_else(|| AppError::internal("실행하지 못했습니다. 다시 시도하세요."))
}

fn uuid(id: u32) -> Option<String> {
    // SAFETY: returns null for an unknown display, otherwise a reference we own (Create rule).
    let u = unsafe { NonNull::new(CGDisplayCreateUUIDFromDisplayID(id)).map(|p| CFRetained::from_raw(p)) }?;
    CFUUID::new_string(None, Some(&u)).map(|s| s.to_string())
}

/// AppKit measures from the bottom-left of the first screen; everything else here from its top-left.
fn flip(r: NSRect, primary_height: f64) -> Rect {
    Rect::new(r.origin.x, primary_height - r.origin.y - r.size.height, r.size.width, r.size.height)
}

/// The same conversion works in both directions.
pub fn to_appkit(r: &Rect, mtm: MainThreadMarker) -> NSRect {
    let height = NSScreen::screens(mtm).firstObject().map_or(0.0, |s| s.frame().size.height);
    NSRect::new(NSPoint::new(r.x, height - r.y - r.h), NSSize::new(r.w, r.h))
}
pub fn from_appkit(r: NSRect, mtm: MainThreadMarker) -> Rect {
    flip(r, NSScreen::screens(mtm).firstObject().map_or(0.0, |s| s.frame().size.height))
}

/// The `Display::id` of the panel built into this Mac, if it is in use.
pub fn builtin_id() -> AppResult<Option<String>> {
    on_main(|mtm| {
        let key = NSString::from_str("NSScreenNumber");
        NSScreen::screens(mtm)
            .iter()
            .filter_map(|s| s.deviceDescription().objectForKey(&key)?.downcast::<NSNumber>().ok().map(|n| n.as_u32()))
            // SAFETY: plain query on a display number.
            .find(|n| unsafe { CGDisplayIsBuiltin(*n) } != 0)
            .map(|n| uuid(n).unwrap_or_else(|| format!("display-{n}")))
    })
}

/// The number the display functions of the system want, for a `Display::id`.
pub fn number_of(id: &str) -> Option<u32> {
    let (mut all, mut n) = ([0u32; 16], 0);
    // SAFETY: at most 16 numbers are written.
    let ok = unsafe { CGGetActiveDisplayList(16, all.as_mut_ptr(), &mut n) } == 0;
    all.iter()
        .take(if ok { n as usize } else { 0 })
        .copied()
        .find(|d| uuid(*d).map_or_else(|| id == format!("display-{d}"), |u| u == id))
}

pub fn list() -> AppResult<Vec<Display>> {
    on_main(|mtm| {
        let screens = NSScreen::screens(mtm);
        let Some(first) = screens.firstObject() else { return Vec::new() };
        let height = first.frame().size.height;
        let key = NSString::from_str("NSScreenNumber");
        screens
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let number = s
                    .deviceDescription()
                    .objectForKey(&key)
                    .and_then(|n| n.downcast::<NSNumber>().ok())
                    .map_or(0, |n| n.as_u32());
                Display {
                    id: uuid(number).unwrap_or_else(|| format!("display-{number}")),
                    name: s.localizedName().to_string(),
                    frame: flip(s.frame(), height),
                    work_area: flip(s.visibleFrame(), height),
                    scale: s.backingScaleFactor(),
                    primary: i == 0,
                }
            })
            .collect()
    })
}
