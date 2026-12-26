//! Volume and mute of the default output device through Core Audio.

use objc2_core_foundation::{CFRetained, CFString};
use ol_core::platform::Audio;
use ol_core::{AppError, AppResult, ErrorCode};
use std::ffi::c_void;
use std::ptr::NonNull;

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
    fn AudioObjectAddPropertyListener(id: ObjectId, address: *const Address, proc: Proc, client: *mut c_void) -> i32;
    fn AudioObjectRemovePropertyListener(id: ObjectId, address: *const Address, proc: Proc, client: *mut c_void)
        -> i32;
}
type Proc = unsafe extern "C" fn(ObjectId, u32, *const Address, *mut c_void) -> i32;

struct Heard {
    listener: std::sync::Arc<dyn Fn() + Send + Sync>,
    /// The output whose level and mute are listened to at the moment.
    device: std::sync::Mutex<Option<ObjectId>>,
}
impl Heard {
    fn follow(&self, client: *mut c_void) {
        let now = device().ok();
        let mut at = self.device.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *at == now {
            return;
        }
        for address in [&MAIN_VOLUME, &MUTE] {
            // SAFETY: the same procedure and client are added and removed; the client is never freed.
            unsafe {
                if let Some(old) = *at {
                    AudioObjectRemovePropertyListener(old, address, changed, client);
                }
                if let Some(new) = now {
                    AudioObjectAddPropertyListener(new, address, changed, client);
                }
            }
        }
        *at = now;
    }
}

unsafe extern "C" fn changed(_: ObjectId, _: u32, _: *const Address, client: *mut c_void) -> i32 {
    // SAFETY: the leaked `Heard` from `watch`. Core Audio calls on a thread of its own, so work moves elsewhere.
    let heard: &'static Heard = unsafe { &*client.cast::<Heard>() };
    let client = client as usize;
    std::thread::spawn(move || {
        heard.follow(client as *mut c_void);
        (heard.listener)();
    });
    0
}

/// Lives as long as this app does.
pub fn watch(listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
    let heard: &'static Heard = Box::leak(Box::new(Heard { listener, device: std::sync::Mutex::new(None) }));
    let client = std::ptr::from_ref(heard).cast_mut().cast::<c_void>();
    // SAFETY: a valid address, and a client that is never freed.
    let status = unsafe { AudioObjectAddPropertyListener(SYSTEM, &DEFAULT_OUTPUT, changed, client) };
    if status != 0 {
        return Err(fail(status));
    }
    heard.follow(client);
    Ok(())
}

const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
const SYSTEM: ObjectId = 1;
const GLOBAL: u32 = code(b"glob");
const OUTPUT: u32 = code(b"outp");
const DEFAULT_OUTPUT: Address = Address { selector: code(b"dOut"), scope: GLOBAL, element: 0 };
const NAME: Address = Address { selector: code(b"lnam"), scope: GLOBAL, element: 0 };
/// The level the volume keys and the menu bar use.
const MAIN_VOLUME: Address = Address { selector: code(b"vmvc"), scope: OUTPUT, element: 0 };
const MUTE: Address = Address { selector: code(b"mute"), scope: OUTPUT, element: 0 };

fn fail(status: i32) -> AppError {
    AppError::internal(format!("음량을 조절하지 못했습니다 ({status})."))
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

fn device() -> AppResult<ObjectId> {
    // SAFETY: this property is one AudioObjectID.
    match unsafe { get::<ObjectId>(SYSTEM, &DEFAULT_OUTPUT)? } {
        0 => Err(AppError::new(ErrorCode::NotFound, "소리를 출력할 장치가 없습니다.")),
        id => Ok(id),
    }
}

fn state(id: ObjectId) -> AppResult<Audio> {
    // SAFETY: the name is a CFStringRef we own afterwards; volume is Float32; mute is UInt32.
    unsafe {
        let name = NonNull::new(get::<usize>(id, &NAME)? as *mut CFString).map(|p| CFRetained::from_raw(p));
        Ok(Audio {
            device: name.map(|n| n.to_string()).unwrap_or_default(),
            level: if settable(id, &MAIN_VOLUME) { Some(f64::from(get::<f32>(id, &MAIN_VOLUME)?)) } else { None },
            muted: if settable(id, &MUTE) { Some(get::<u32>(id, &MUTE)? != 0) } else { None },
        })
    }
}

unsafe fn set<T>(id: ObjectId, address: &Address, value: T) -> AppResult<()> {
    if !settable(id, address) {
        return Err(AppError::unsupported("이 출력 장치는 음량을 조절할 수 없습니다."));
    }
    let size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: `value` lives for the call and the caller guarantees the type.
    match unsafe { AudioObjectSetPropertyData(id, address, 0, std::ptr::null(), size, (&raw const value).cast()) } {
        0 => Ok(()),
        s => Err(fail(s)),
    }
}

pub fn read() -> AppResult<Audio> {
    state(device()?)
}

/// What has to happen to the mute along with a new level: `None` leaves it alone. The lowest level of an output can still
/// be heard, so nought is silent only together with the mute, and up from there it is audible again. Somebody who has
/// muted a level above that keeps the silence.
fn mute_with(before: Option<f64>, muted: Option<bool>, to: f64) -> Option<bool> {
    match (to <= 0.0, muted?) {
        (true, false) => Some(true),
        (false, true) if before.is_some_and(|b| b <= 0.0) => Some(false),
        _ => None,
    }
}

pub fn set_level(level: f64) -> AppResult<Audio> {
    if !level.is_finite() {
        return Err(AppError::invalid("음량 값이 올바르지 않습니다."));
    }
    let id = device()?;
    let (before, to) = (state(id)?, level.clamp(0.0, 1.0));
    // SAFETY: Float32 property.
    unsafe { set(id, &MAIN_VOLUME, to as f32)? };
    if let Some(on) = mute_with(before.level, before.muted, to) {
        // SAFETY: UInt32 property.
        unsafe { set(id, &MUTE, u32::from(on))? };
    }
    state(id)
}

pub fn set_muted(muted: bool) -> AppResult<Audio> {
    let id = device()?;
    // SAFETY: UInt32 property.
    unsafe { set(id, &MUTE, u32::from(muted))? };
    state(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nought_is_silent_and_a_mute_of_ones_own_stays() {
        assert_eq!(mute_with(Some(0.1), Some(false), 0.0), Some(true));
        assert_eq!(mute_with(Some(0.0), Some(false), 0.0), Some(true));
        assert_eq!(mute_with(Some(0.0), Some(true), 0.06), Some(false));
        assert_eq!(mute_with(Some(0.0), Some(true), 0.0), None);
        assert_eq!(mute_with(Some(0.5), Some(true), 0.4), None);
        assert_eq!(mute_with(Some(0.5), Some(false), 0.4), None);
        // An output without a mute has none to set.
        assert_eq!(mute_with(Some(0.5), None, 0.0), None);
    }

    /// Real device, and only where it stands at nought already: then nothing can be heard of this.
    #[test]
    #[ignore = "changes the mute of the output"]
    fn nought_mutes_the_real_output() {
        let before = read().unwrap();
        assert!(before.level.is_some_and(|l| l <= 0.0), "only at nought: {before:?}");
        assert_eq!(set_level(0.0).unwrap().muted, Some(true));
    }

    /// Real device. Only touches the level while the output is muted anyway, and puts it back.
    #[test]
    fn level_round_trip_on_a_muted_device() {
        let Ok(before) = read() else { return };
        assert!(!before.device.is_empty());
        let (Some(level), Some(true)) = (before.level, before.muted) else { return };
        // Up from nought it would be heard.
        if level <= 0.0 {
            return;
        }
        let target = if level > 0.5 { 0.25 } else { 0.75 };
        let changed = set_level(target).unwrap();
        let back = set_level(level).unwrap();
        // Some devices round to their own steps, so compare loosely.
        assert!((changed.level.unwrap() - target).abs() < 0.05, "{changed:?}");
        assert!((back.level.unwrap() - level).abs() < 0.02, "{back:?}");
        if back.muted != before.muted {
            set_muted(true).unwrap();
        }
        assert_eq!(read().unwrap().muted, Some(true));
    }
}
