use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::CFString;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventTapLocation};
use objc2_foundation::NSPoint;
use ol_core::{AppError, AppResult};
use std::ffi::{c_void, CStr};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

fn symbol(path: &CStr, name: &CStr) -> Option<std::ptr::NonNull<c_void>> {
    // SAFETY: keep the framework loaded while its functions are in use.
    unsafe {
        let lib = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY);
        if lib.is_null() {
            return None;
        }
        std::ptr::NonNull::new(libc::dlsym(lib, name.as_ptr()))
    }
}

fn execute(path: &str, args: &[&str]) -> AppResult<()> {
    if Command::new(path).args(args).status().is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(AppError::internal("실행하지 못했습니다. 다시 시도하세요."))
    }
}
/// A short knock on the trackpad under the finger that turns something. Trackpads that cannot do it stay still.
pub fn knock(strong: bool) {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer,
    };
    let pattern = if strong { NSHapticFeedbackPattern::LevelChange } else { NSHapticFeedbackPattern::Alignment };
    NSHapticFeedbackManager::defaultPerformer()
        .performFeedbackPattern_performanceTime(pattern, NSHapticFeedbackPerformanceTime::Now);
}

pub fn display() -> AppResult<()> {
    execute("/usr/bin/pmset", &["displaysleepnow"])
}

pub enum View {
    All,
    Front,
    Desktop,
}
/// How the Dock is asked for Mission Control. In a private framework of its own it was only on older systems.
const DOCK: (&CStr, &CStr) =
    (c"/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices", c"CoreDockSendNotification");
pub fn expose(view: View) -> AppResult<()> {
    let (name, arg) = match view {
        View::All => ("com.apple.expose.awake", None),
        View::Front => ("com.apple.expose.front.awake", Some("2")),
        View::Desktop => ("com.apple.showdesktop.awake", Some("1")),
    };
    static SEND: std::sync::OnceLock<Option<unsafe extern "C" fn(&CFString, *const c_void)>> =
        std::sync::OnceLock::new();
    if let Some(send) = SEND.get_or_init(|| {
        let p = symbol(DOCK.0, DOCK.1)?;
        // SAFETY: CoreDock takes a notification name and optional payload.
        Some(unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(&CFString, *const c_void)>(p.as_ptr()) })
    }) {
        unsafe { send(&CFString::from_str(name), std::ptr::null()) };
        return Ok(());
    }
    let mut args = vec!["-a", "/System/Applications/Mission Control.app"];
    if let Some(a) = arg {
        args.extend(["--args", a])
    }
    execute("/usr/bin/open", &args)
}
fn shortcut(code: u16, flags: CGEventFlags) -> AppResult<()> {
    crate::windows::require_access()?;
    for down in [true, false] {
        let e = CGEvent::new_keyboard_event(None, code, down)
            .ok_or_else(|| AppError::internal("키 입력을 보내지 못했습니다."))?;
        CGEvent::set_flags(Some(&e), flags);
        CGEvent::set_integer_value_field(Some(&e), CGEventField::EventSourceUserData, crate::keys_media::OURS);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
    }
    let_go();
    Ok(())
}
/// After a shortcut that nobody pressed macOS goes on believing that Control or Command is held, until the person presses
/// one of them. Made-up keys would be shortcuts by then, and clicks might open menus. So it is told that they are up.
pub(crate) fn let_go() {
    use objc2_core_graphics::CGEventType;
    // Control and Command, left and right.
    for code in [59, 62, 55, 54] {
        let Some(e) = CGEvent::new_keyboard_event(None, code, false) else { return };
        CGEvent::set_type(Some(&e), CGEventType::FlagsChanged);
        CGEvent::set_flags(Some(&e), CGEventFlags::empty());
        CGEvent::set_integer_value_field(Some(&e), CGEventField::EventSourceUserData, crate::keys_media::OURS);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
    }
}
/// Whether macOS believes that Control or Command is held.
#[cfg(feature = "probe")]
pub fn held() -> u64 {
    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};
    let now = CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState);
    (now & (CGEventFlags::MaskControl | CGEventFlags::MaskCommand)).bits()
}
#[cfg(feature = "probe")]
pub fn free() {
    let_go();
}
pub fn spotlight() -> AppResult<()> {
    shortcut(49, CGEventFlags::MaskCommand)
}
pub fn lock() -> AppResult<()> {
    type Lock = unsafe extern "C" fn() -> i32;
    static LOCK: std::sync::OnceLock<Option<Lock>> = std::sync::OnceLock::new();
    if let Some(lock) = LOCK.get_or_init(|| {
        let p = symbol(
            c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login",
            c"SACLockScreenImmediate",
        )?;
        // SAFETY: the login function takes no arguments and returns OSStatus.
        Some(unsafe { std::mem::transmute::<*mut c_void, Lock>(p.as_ptr()) })
    }) {
        if unsafe { lock() } == 0 {
            return Ok(());
        }
        return Err(AppError::internal("화면을 잠그지 못했습니다."));
    }
    shortcut(12, CGEventFlags::MaskControl | CGEventFlags::MaskCommand)
}

pub fn media(next: bool) -> AppResult<()> {
    crate::windows::require_access()?;
    let key = if next { 17 } else { 16 };
    media_key(key, true)?;
    media_key(key, false)
}
pub(crate) fn media_key(key: isize, down: bool) -> AppResult<()> {
    const NX_SUBTYPE_AUX_KEY: i16 = 8;
    let state = if down { 0xa_isize } else { 0xb };
    {
        let flags = NSEventModifierFlags((state << 8) as usize);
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
            event.and_then(|e| e.CGEvent()).ok_or_else(|| AppError::internal("미디어 키 입력을 보내지 못했습니다."))?;
        // So that our own sign for these keys does not answer to them.
        CGEvent::set_integer_value_field(Some(&event), CGEventField::EventSourceUserData, crate::keys_media::OURS);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}
type ObjectId = u32;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(id: ObjectId, address: *const Address) -> u8;
    fn AudioObjectIsPropertySettable(id: ObjectId, address: *const Address, out: *mut u8) -> i32;
    fn AudioObjectGetPropertyData(
        id: ObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        id: ObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}
fn fail(status: i32) -> AppError {
    AppError::internal(format!("마이크를 조절하지 못했습니다 ({status})."))
}

/// `T` must be the exact type the property holds.
unsafe fn get<T: Default>(id: ObjectId, address: &Address) -> AppResult<T> {
    let mut out = T::default();
    let mut size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: `out` has room for `size` bytes and the caller guarantees the type.
    let s = unsafe { AudioObjectGetPropertyData(id, address, 0, std::ptr::null(), &mut size, (&raw mut out).cast()) };
    if s == 0 {
        Ok(out)
    } else {
        Err(fail(s))
    }
}

fn settable(id: ObjectId, address: &Address) -> bool {
    let mut out = 0u8;
    // SAFETY: plain queries with valid pointers.
    unsafe {
        AudioObjectHasProperty(id, address) != 0
            && AudioObjectIsPropertySettable(id, address, &mut out) == 0
            && out != 0
    }
}
unsafe fn set<T>(id: ObjectId, address: &Address, value: T) -> AppResult<()> {
    if !settable(id, address) {
        return Err(AppError::unsupported("이 마이크는 음량을 조절할 수 없습니다."));
    }
    let size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: `value` lives for the call and the caller guarantees the type.
    match unsafe { AudioObjectSetPropertyData(id, address, 0, std::ptr::null(), size, (&raw const value).cast()) } {
        0 => Ok(()),
        s => Err(fail(s)),
    }
}

/// Dark or light, for the whole system. The settings page of macOS does it by the same call; there is no public one that
/// asks for nothing. Says what it is now, read back.
pub fn dark() -> AppResult<bool> {
    const SKY: &CStr = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
    let none = || AppError::unsupported("이 macOS에서는 다크 모드를 바꿀 수 없습니다.");
    let (get, set) = symbol(SKY, c"SLSGetAppearanceThemeLegacy")
        .zip(symbol(SKY, c"SLSSetAppearanceThemeLegacy"))
        .ok_or_else(none)?;
    // SAFETY: one answers whether it is dark, the other takes that; both have had this form since macOS 10.14.
    unsafe {
        let get = std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> bool>(get.as_ptr());
        let set = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(bool)>(set.as_ptr());
        let wanted = !get();
        set(wanted);
        for _ in 0..20 {
            if get() == wanted {
                return Ok(wanted);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    Err(none())
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(kind: &CFString, level: u32, name: &CFString, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}
static AWAKE: Mutex<Option<u32>> = Mutex::new(None);
/// Keeps the screen and the computer awake, or lets them go again. macOS ends it with this app at the latest.
pub fn keep_awake(on: bool) -> AppResult<()> {
    let mut held = AWAKE.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_some() == on {
        return Ok(());
    }
    if let Some(id) = held.take() {
        // SAFETY: given by the call below, and given back once.
        unsafe { IOPMAssertionRelease(id) };
        return Ok(());
    }
    const ON: u32 = 255;
    let (kind, name) =
        (CFString::from_static_str("PreventUserIdleDisplaySleep"), CFString::from_static_str("Operating Layer"));
    let mut id = 0;
    // SAFETY: live strings and a valid out-pointer.
    match unsafe { IOPMAssertionCreateWithName(&kind, ON, &name, &mut id) } {
        0 => *held = Some(id),
        _ => return Err(AppError::internal("깨어 있게 하지 못했습니다.")),
    }
    Ok(())
}
pub fn is_awake() -> bool {
    AWAKE.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}
pub fn sleep() -> AppResult<()> {
    execute("/usr/bin/pmset", &["sleepnow"])
}

fn gain(now: f32, saved: Option<f32>) -> AppResult<(f32, Option<f32>)> {
    if now > 0.0 && now <= 1.0 {
        return Ok((0.0, Some(now)));
    }
    saved
        .filter(|v| now == 0.0 && *v > 0.0 && *v <= 1.0)
        .map(|v| (v, None))
        .ok_or_else(|| AppError::unsupported("마이크의 이전 음량을 찾을 수 없습니다."))
}

/// Switches the microphone and says whether it is silent now.
pub fn mic(
    load: impl Fn(&str) -> AppResult<Option<f32>>,
    save: impl Fn(&str, Option<f32>) -> AppResult<()>,
) -> AppResult<bool> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let address = |key| Address { selector: u32::from_be_bytes(key), scope: u32::from_be_bytes(*b"inpt"), element: 0 };
    // SAFETY: device and mute are UInt32, scalar volumes are Float32.
    unsafe {
        let id = get::<u32>(
            1,
            &Address { selector: u32::from_be_bytes(*b"dIn "), scope: u32::from_be_bytes(*b"glob"), element: 0 },
        )?;
        let mute = address(*b"mute");
        if let Ok(v) = get::<u32>(id, &mute) {
            if set(id, &mute, u32::from(v == 0)).is_ok() {
                return Ok(get::<u32>(id, &mute)? != 0);
            }
        }
        // Core Audio returns an owned CFString for the device UID.
        let uid = get::<*mut CFString>(
            id,
            &Address { selector: u32::from_be_bytes(*b"uid "), scope: u32::from_be_bytes(*b"glob"), element: 0 },
        )?;
        let uid =
            std::ptr::NonNull::new(uid).ok_or_else(|| AppError::unsupported("사용 중인 마이크를 찾을 수 없습니다."))?;
        let uid = objc2_core_foundation::CFRetained::from_raw(uid);
        for key in [*b"vmvc", *b"volm"] {
            let a = address(key);
            if !settable(id, &a) {
                continue;
            }
            if let Ok(v) = get::<f32>(id, &a) {
                let k = format!("mic.{}.{uid}", a.selector);
                let (level, keep) = gain(v, load(&k)?)?;
                if keep.is_some() {
                    save(&k, keep)?;
                }
                if let Err(e) = set(id, &a, level) {
                    if keep.is_some() {
                        save(&k, None)?;
                    }
                    return Err(e);
                }
                if keep.is_none() {
                    save(&k, None)?;
                }
                return Ok(level == 0.0);
            }
        }
    }
    Err(AppError::unsupported("마이크 음량을 조절할 수 없습니다."))
}

/// Only looked up, not called.
#[test]
fn the_dock_can_be_asked_directly() {
    assert!(symbol(DOCK.0, DOCK.1).is_some());
}
#[test]
fn awake_is_held_and_given_back() {
    for on in [true, true, false, false] {
        keep_awake(on).unwrap();
        assert_eq!(is_awake(), on);
    }
}
#[test]
fn only_restore_a_known_gain_at_zero() {
    let (zero, saved) = gain(0.37, None).unwrap();
    assert_eq!(gain(zero, saved).unwrap(), (0.37, None));
    assert_eq!(gain(0.8, saved).unwrap(), (0.0, Some(0.8)));
    assert!(gain(0.0, None).is_err());
    assert!(gain(0.0, Some(1.2)).is_err());
}
