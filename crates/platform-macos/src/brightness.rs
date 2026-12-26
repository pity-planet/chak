//! Brightness of the displays. macOS has no public call for it, so there are two ways. The first asks the framework the
//! system's own slider uses, which is looked up while the app runs and may be missing in a later macOS: it works at
//! once, for every display the system can dim itself, and brings no sign of the system on the screen. Without it the
//! level of the built-in display is read from the IORegistry and changed by pressing the brightness keys until the
//! reading matches.

use crate::displays;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGEvent, CGEventField, CGEventTapLocation};
use objc2_foundation::NSPoint;
use ol_core::platform::{Brightness, MIN_BRIGHTNESS};
use ol_core::{AppError, AppResult, ErrorCode};
use std::ffi::{c_char, c_void};
use std::ptr::NonNull;
use std::time::{Duration, Instant};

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
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGDisplayIsBuiltin(display: u32) -> u32;
    fn CGGetActiveDisplayList(max: u32, out: *mut u32, count: *mut u32) -> i32;
}

/// The way of the system's own slider.
mod direct {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::{Mutex, OnceLock, PoisonError};
    use std::time::{Duration, Instant};
    type Get = unsafe extern "C" fn(u32, *mut f32) -> c_int;
    type Set = unsafe extern "C" fn(u32, f32) -> c_int;
    type Can = unsafe extern "C" fn(u32) -> bool;
    struct Api {
        get: Get,
        set: Set,
        can: Can,
    }
    extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| {
            const PATH: &std::ffi::CStr =
                c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";
            // SAFETY: a system library; it stays loaded, so the functions stay valid. Each is only used with the
            // signature it has had since macOS 10.12, and only when all three are there.
            unsafe {
                let lib = dlopen(PATH.as_ptr(), 1);
                if lib.is_null() {
                    return None;
                }
                let find = |name: &std::ffi::CStr| Some(dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
                Some(Api {
                    get: std::mem::transmute::<*mut c_void, Get>(find(c"DisplayServicesGetBrightness")?),
                    set: std::mem::transmute::<*mut c_void, Set>(find(c"DisplayServicesSetBrightness")?),
                    can: std::mem::transmute::<*mut c_void, Can>(find(c"DisplayServicesCanChangeBrightness")?),
                })
            }
        })
        .as_ref()
    }
    pub fn actual(display: u32) -> Option<f64> {
        let a = api()?;
        let mut level = -1.0f32;
        // SAFETY: a display number and a valid out-pointer.
        let ok = unsafe { (a.get)(display, &mut level) == 0 };
        (ok && (0.0..=1.0).contains(&level)).then_some(f64::from(level))
    }
    pub fn read(display: u32) -> Option<f64> {
        let a = api()?;
        // SAFETY: a display number.
        if unsafe { (a.can)(display) } {
            actual(display)
        } else {
            None
        }
    }
    fn write(display: u32, level: f64) -> bool {
        // SAFETY: as above.
        api().is_some_and(|a| unsafe { (a.set)(display, level as f32) } == 0)
    }

    /// A display on its way to another level.
    struct Glide {
        id: String,
        display: u32,
        at: f64,
        speed: f64,
        to: f64,
    }
    static GLIDES: Mutex<Vec<Glide>> = Mutex::new(Vec::new());
    /// Seconds between two steps: more often than any display shows a picture.
    const BEAT: f64 = 1.0 / 120.0;
    /// How firmly the level is pulled. It starts from rest, is fastest half way and arrives without a jerk, in about
    /// a third of a second; when the wish changes on the way it goes on with the speed it has.
    const PULL: f64 = 17.0;

    /// Eyes judge light by ratio: the same step is a jolt on a dark screen and nothing on a bright one. So the way is
    /// walked in steps that look equal, not in steps that are equal.
    pub fn seen(level: f64) -> f64 {
        (level.clamp(0.0, 1.0) * 24.0 + 1.0).ln() / 25.0_f64.ln()
    }
    pub fn level(seen: f64) -> f64 {
        ((seen.clamp(0.0, 1.0) * 25.0_f64.ln()).exp() - 1.0) / 24.0
    }
    /// One beat further: a spring without any swing.
    pub fn step(at: f64, speed: f64, to: f64, seconds: f64) -> (f64, f64) {
        let (off, fade) = (at - to, (-PULL * seconds).exp());
        let push = speed + PULL * off;
        (to + (off + push * seconds) * fade, (speed - PULL * push * seconds) * fade)
    }

    static FAILED: Mutex<Vec<(u32, Instant)>> = Mutex::new(Vec::new());
    fn available(failed: &mut Vec<(u32, Instant)>, display: u32, now: Instant) -> bool {
        failed.retain(|(_, at)| now.saturating_duration_since(*at) < Duration::from_secs(10));
        !failed.iter().any(|(n, _)| *n == display)
    }
    #[test]
    fn only_the_refusing_display_waits_for_a_retry() {
        let now = Instant::now();
        let mut failed = vec![(1, now)];
        assert!(!available(&mut failed, 1, now));
        assert!(available(&mut failed, 2, now));
        assert!(available(&mut failed, 1, now + Duration::from_secs(10)));
    }
    pub fn ready(display: u32) -> bool {
        let mut failed = FAILED.lock().unwrap_or_else(PoisonError::into_inner);
        available(&mut failed, display, Instant::now())
    }
    fn failed(display: u32, id: String) {
        FAILED.lock().unwrap_or_else(PoisonError::into_inner).push((display, Instant::now()));
        if let Some(f) = super::FAIL.get() {
            std::thread::spawn(move || f(id));
        }
    }
    impl Glide {
        fn advance(&mut self, seconds: f64, write: impl FnOnce(u32, f64) -> bool) -> Result<bool, ()> {
            (self.at, self.speed) = step(self.at, self.speed, self.to, seconds);
            let there = (self.at - self.to).abs() < 0.0008 && self.speed.abs() < 0.01;
            if there {
                self.at = self.to;
            }
            write(self.display, level(self.at)).then_some(!there).ok_or(())
        }
    }
    #[test]
    fn a_refused_step_is_never_progress() {
        let mut g = Glide { id: String::new(), display: 1, at: 0.2, speed: 0.0, to: 0.9 };
        assert_eq!(g.advance(BEAT, |_, _| false), Err(()));
        assert_eq!(g.advance(BEAT, |_, _| true), Ok(true));
        assert_eq!(g.advance(BEAT, |_, _| false), Err(()));
        g.at = g.to;
        g.speed = 0.0;
        assert_eq!(g.advance(BEAT, |_, _| false), Err(()));
        assert_eq!(g.advance(BEAT, |_, _| true), Ok(false));
    }
    pub fn set(id: &str, display: u32, level_wanted: f64) -> Option<f64> {
        let mut all = GLIDES.lock().unwrap_or_else(PoisonError::into_inner);
        let running = !all.is_empty();
        let old = all.iter().position(|g| g.display == display).map(|i| all.swap_remove(i));
        let Some(now) = read(display) else {
            if old.is_some() {
                failed(display, id.into());
            }
            return None;
        };
        let mut g = Glide {
            id: id.into(),
            display,
            at: seen(now),
            speed: old.map_or(0.0, |g| g.speed),
            to: seen(level_wanted),
        };
        match g.advance(BEAT, write) {
            Ok(true) => all.push(g),
            Ok(false) => return Some(level_wanted),
            Err(()) => {
                failed(display, g.id);
                return None;
            }
        }
        drop(all);
        if !running {
            std::thread::spawn(run);
        }
        Some(level_wanted)
    }
    fn run() {
        let mut last = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs_f64(BEAT));
            let seconds = last.elapsed().as_secs_f64().min(0.05);
            last = Instant::now();
            let mut all = GLIDES.lock().unwrap_or_else(PoisonError::into_inner);
            all.retain_mut(|g| {
                g.advance(seconds, write).unwrap_or_else(|()| {
                    failed(g.display, g.id.clone());
                    false
                })
            });
            if all.is_empty() {
                return;
            }
        }
    }
    /// Where the display is going, while it is on its way: what a hand has chosen, not what is on the way there.
    pub fn goal(display: u32) -> Option<f64> {
        let all = GLIDES.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().find(|g| g.display == display).map(|g| level(g.to))
    }
}

static FAIL: std::sync::OnceLock<Box<dyn Fn(String) + Send + Sync>> = std::sync::OnceLock::new();
pub fn on_failure(f: impl Fn(String) + Send + Sync + 'static) {
    let _ = FAIL.set(Box::new(f));
}

pub fn actual(id: &str) -> Option<f64> {
    displays::number_of(id).and_then(direct::actual)
}

pub fn set_direct(id: &str, level: f64) -> AppResult<f64> {
    if !level.is_finite() {
        return Err(AppError::invalid("밝기 값이 올바르지 않습니다."));
    }
    displays::number_of(id)
        .filter(|n| direct::ready(*n))
        .and_then(|n| direct::set(id, n, level.clamp(0.0, 1.0)))
        .ok_or_else(|| AppError::unsupported("화면 밝기를 조절할 수 없습니다."))
}

/// Whether the level can be changed without pressing any key.
pub fn is_direct(display_id: &str) -> bool {
    displays::number_of(display_id).filter(|n| direct::ready(*n)).and_then(direct::read).is_some()
}

const NX_SUBTYPE_AUX_KEY: i16 = 8;
const NX_KEYTYPE_BRIGHTNESS_UP: isize = 2;
const NX_KEYTYPE_BRIGHTNESS_DOWN: isize = 3;
/// Shift+Option makes each press a quarter of a normal step, which moves the level by about this much.
const STEP: f64 = 0.024;

type Table = CFDictionary<CFString, CFType>;

fn property(service_class: &std::ffi::CStr, key: &str, wanted: impl Fn(&CFType) -> Option<f64>) -> Option<f64> {
    let key = CFString::from_str(key);
    let mut services = 0u32;
    // SAFETY: the matching dictionary is consumed by the call and `services` is a valid out-pointer. Every service,
    // the iterator and each Create-rule property are released exactly once.
    unsafe {
        if IOServiceGetMatchingServices(0, IOServiceMatching(service_class.as_ptr()), &mut services) != 0 {
            return None;
        }
        let mut found = None;
        loop {
            let service = IOIteratorNext(services);
            if service == 0 {
                break;
            }
            let raw = IORegistryEntryCreateCFProperty(service, &key, std::ptr::null(), 0);
            IOObjectRelease(service);
            if let Some(v) = NonNull::new(raw).map(|p| CFRetained::from_raw(p)) {
                found = found.or_else(|| wanted(&v));
            }
        }
        IOObjectRelease(services);
        found
    }
}

/// Light output of the built-in panel in nits, as the display driver reports it while it changes. The better known
/// "brightness" entry of AppleARMBacklight never moves after start-up, so it must not be used for this.
fn nits() -> Option<f64> {
    property(c"IOMobileFramebuffer", "IOMFBBrightnessLevel", |v| {
        let n = v.downcast_ref::<CFNumber>()?.as_i64()?;
        // 16.16 fixed point; exactly 1.0 is the placeholder of an output without a panel.
        (n > 0 && n != 65536).then_some(n as f64 / 65536.0)
    })
}

/// Darkest and brightest output of this panel.
fn range() -> Option<(f64, f64)> {
    let end = |name: &'static str| {
        property(c"AppleARMBacklight", "IODisplayParameters", move |v| {
            let inner = |t: &CFType, k: &str| {
                let d = t.downcast_ref::<CFDictionary>()?;
                // SAFETY: registry dictionaries have string keys and CF values.
                let d: &Table = unsafe { &*(std::ptr::from_ref(d).cast()) };
                d.get(&CFString::from_str(k))
            };
            let entry = inner(v, "BrightnessMilliNits")?;
            let end = inner(&entry, name)?;
            Some(end.downcast_ref::<CFNumber>()?.as_f64()? / 1000.0)
        })
    };
    let (min, max) = (end("min")?.max(1.0), end("max")?);
    (max > min * 2.0).then_some((min, max))
}

/// Eyes judge light by ratio, so 0 to 1 runs evenly over the logarithm of the panel's own range.
fn level_of(nits: f64, (min, max): (f64, f64)) -> f64 {
    ((nits / min).ln() / (max / min).ln()).clamp(0.0, 1.0)
}

fn read() -> Option<f64> {
    Some(level_of(nits()?, range()?))
}

pub fn system_key(up: bool, fine: bool) -> AppResult<()> {
    let key = if up { NX_KEYTYPE_BRIGHTNESS_UP } else { NX_KEYTYPE_BRIGHTNESS_DOWN };
    for state in [0xa_isize, 0xb] {
        let mut flags = NSEventModifierFlags(0xa00);
        if fine {
            flags |= NSEventModifierFlags::Shift | NSEventModifierFlags::Option;
        }
        let event =
            NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                NSEventType::SystemDefined,
                NSPoint::new(0.0, 0.0),
                flags,
                0.0,
                0,
                None,
                NX_SUBTYPE_AUX_KEY,
                (key << 16) | (state << 8),
                -1,
            );
        let event =
            event.and_then(|e| e.CGEvent()).ok_or_else(|| AppError::internal("화면 밝기를 조절하지 못했습니다."))?;
        // So that our own sign for these keys does not answer to them.
        CGEvent::set_integer_value_field(Some(&event), CGEventField::EventSourceUserData, crate::keys_media::OURS);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

fn has_builtin() -> bool {
    let mut ids = [0u32; 16];
    let mut n = 0;
    // SAFETY: at most 16 IDs are written.
    unsafe {
        CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) == 0
            && ids[..n as usize].iter().any(|d| CGDisplayIsBuiltin(*d) != 0)
    }
}

pub fn list() -> AppResult<Vec<Brightness>> {
    let builtin = displays::builtin_id()?;
    let level = read().filter(|_| has_builtin());
    Ok(displays::list()?
        .into_iter()
        .map(|d| {
            let number = displays::number_of(&d.id);
            if let Some(level) = number.and_then(direct::goal).or_else(|| number.and_then(direct::read)) {
                return Brightness { display_id: d.id, name: d.name, level: Some(level), reason: None };
            }
            let (level, reason) = if Some(&d.id) != builtin.as_ref() {
                (None, Some("외장 모니터의 밝기는 조절할 수 없습니다."))
            } else if level.is_none() {
                (None, Some("이 화면의 밝기를 읽지 못했습니다."))
            } else {
                (level, None)
            };
            Brightness { display_id: d.id, name: d.name, level, reason: reason.map(String::from) }
        })
        .collect())
}

pub fn set(display_id: &str, level: f64) -> AppResult<f64> {
    if !level.is_finite() {
        return Err(AppError::invalid("밝기 값이 올바르지 않습니다."));
    }
    if let Some(now) = displays::number_of(display_id).and_then(|n| direct::set(display_id, n, level.clamp(0.0, 1.0))) {
        return Ok(now);
    }
    crate::windows::require_access()?;
    if displays::builtin_id()?.as_deref() != Some(display_id) {
        return Err(AppError::unsupported("외장 모니터의 밝기는 조절할 수 없습니다."));
    }
    let target = level.clamp(MIN_BRIGHTNESS, 1.0);
    let missing = || AppError::unsupported("이 화면의 밝기를 읽지 못했습니다.");
    let mut now = read().ok_or_else(missing)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut stuck = 0;
    while (target - now).abs() > STEP * 0.75 {
        let before = now;
        // Steps are not equally large, so approach from this side instead of jumping past the target.
        let steps = (((target - now).abs() / STEP * 0.7).floor() as usize).clamp(1, 10);
        for _ in 0..steps {
            system_key(target > now, true)?;
            // Faster presses get lost.
            std::thread::sleep(Duration::from_millis(35));
        }
        // The display fades to the new level, so wait until the reading rests.
        now = settle().ok_or_else(missing)?;
        stuck = if (now - before).abs() < STEP * 0.3 { stuck + 1 } else { 0 };
        let passed = (target - before).signum() != (target - now).signum() && (target - now).abs() <= STEP;
        if passed {
            break;
        }
        if stuck >= 2 || Instant::now() > deadline {
            return Err(AppError::new(
                ErrorCode::Unsupported,
                "화면 밝기를 조절하지 못했습니다. 시스템 설정에서 조절하세요.",
            ));
        }
    }
    Ok(now)
}

/// The panel fades for about half a second; the ambient light sensor may keep nudging it afterwards.
fn settle() -> Option<f64> {
    let mut last = read()?;
    let mut still = 0;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(40));
        let now = read()?;
        still = if (now - last).abs() < STEP * 0.05 { still + 1 } else { 0 };
        if still >= 4 {
            return Some(now);
        }
        last = now;
    }
    Some(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_change_of_light_starts_and_ends_softly_and_never_overshoots() {
        use super::direct::{level, seen, step};
        for l in [0.0, 0.03, 0.2, 0.5, 1.0] {
            assert!((level(seen(l)) - l).abs() < 1e-9);
        }
        // From a dark screen up by one press of the key, as the display gets it.
        let (from, to) = (0.05, 0.05 + 1.0 / 16.0);
        let (mut at, mut speed) = (seen(from), 0.0);
        let mut levels = vec![from];
        while (at - seen(to)).abs() > 0.0008 && levels.len() < 200 {
            (at, speed) = step(at, speed, seen(to), 1.0 / 120.0);
            levels.push(level(at));
        }
        let jumps: Vec<f64> = levels.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
        let most = jumps.iter().copied().fold(0.0, f64::max);
        assert!(jumps.iter().all(|j| *j >= 0.0), "it only gets brighter");
        assert!(most < 0.06, "no picture is much brighter than the one before: {most}");
        assert!(jumps[0] < most / 3.0 && jumps[jumps.len() - 1] < most / 3.0, "soft at both ends");
        assert!((24..90).contains(&levels.len()), "about a third of a second: {}", levels.len());
        // Asked for more on the way, it goes on instead of starting anew.
        let (at, speed) = step(seen(0.3), 1.2, seen(0.9), 1.0 / 120.0);
        assert!(at > seen(0.3) + 0.008 && speed > 1.0);
    }
    #[test]
    fn level_follows_the_ratio_and_stays_in_range() {
        let r = (4.0, 400.0);
        assert_eq!((level_of(4.0, r), level_of(400.0, r)), (0.0, 1.0));
        assert!((level_of(40.0, r) - 0.5).abs() < 1e-9);
        assert_eq!((level_of(1.0, r), level_of(900.0, r)), (0.0, 1.0));
    }
}
