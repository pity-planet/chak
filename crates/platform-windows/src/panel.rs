//! The light of the built-in screen on the short way: the system tells every change of it at once, and the driver of the
//! screen takes a new level in a few milliseconds. The long way in `brightness.rs` asks a service, which takes a while.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, Once, PoisonError};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

const NONE: u32 = u32::MAX;
static LEVEL: AtomicU32 = AtomicU32::new(NONE);
type Tell = Box<dyn Fn(Option<u32>, u32) + Send>;
static TELL: Mutex<Option<Tell>> = Mutex::new(None);

unsafe extern "system" fn changed(_: *const c_void, _: u32, setting: *const c_void) -> u32 {
    // SAFETY: the system hands over a setting of this kind, valid for the length of the call.
    let now = unsafe {
        let s = &*(setting as *const POWERBROADCAST_SETTING);
        if s.PowerSetting != GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS || s.DataLength < 4 {
            return 0;
        }
        std::ptr::read_unaligned(s.Data.as_ptr().cast::<u32>())
    };
    if now <= 100 {
        let before = Some(LEVEL.swap(now, SeqCst)).filter(|b| *b != NONE);
        if let Some(t) = TELL.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            t(before, now);
        }
    }
    0
}
/// Listens from the first time on, for as long as the app runs.
pub fn begin() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let how = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(changed),
            Context: std::ptr::null_mut(),
        }));
        let mut held = std::ptr::null_mut();
        // SAFETY: the parameters stay for good, as does the subscription.
        let _ = unsafe {
            PowerSettingRegisterNotification(
                &GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((how as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast()),
                &mut held,
            )
        };
    });
}
/// Who hears what it was and what it is, in hundredths. It has to answer at once.
pub fn listen(tell: Option<Tell>) {
    begin();
    *TELL.lock().unwrap_or_else(PoisonError::into_inner) = tell;
}
/// As the system last told it, in hundredths.
pub fn level() -> Option<u32> {
    begin();
    Some(LEVEL.load(SeqCst)).filter(|l| *l != NONE)
}

#[repr(C, packed)]
struct Light {
    policy: u8,
    plugged: u8,
    battery: u8,
}
const SET: u32 = 0x0023_049C;
fn screen<T>(f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    // SAFETY: a fixed name, and the handle is given back.
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let all = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0;
        let h = CreateFileW(w!(r"\\.\LCD"), all, share, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let r = f(h);
        let _ = CloseHandle(h);
        r
    }
}
/// Sends it there without waiting for anything.
pub fn put(level: u32) {
    let _ = send(level);
}
fn send(level: u32) -> Option<()> {
    let to = level.min(100) as u8;
    screen(|h| {
        let l = Light { policy: 3, plugged: to, battery: to };
        let (size, mut n) = (size_of::<Light>() as u32, 0);
        // SAFETY: a structure of the size that is told, in the form the driver knows.
        unsafe { DeviceIoControl(h, SET, Some((&raw const l).cast()), size, None, 0, Some(&mut n), None).ok() }
    })
}
/// Sets it, and says what it is then. Nothing where the driver does not take it this way.
pub fn set(level: u32) -> Option<u32> {
    send(level)?;
    // Some take the word and do nothing. The others say at once that it has changed.
    for _ in 0..12 {
        if self::level()?.abs_diff(level.min(100)) <= 1 {
            return Some(level.min(100));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes the brightness for a moment"]
    fn it_is_quick_and_is_told() {
        use std::time::{Duration, Instant};
        let began = Instant::now();
        begin();
        std::thread::sleep(Duration::from_millis(200));
        let before = level();
        println!("known {before:?} after {:?}", began.elapsed());
        let (to, heard) = std::sync::mpsc::channel();
        listen(Some(Box::new(move |b, n| {
            let _ = to.send((b, n, Instant::now()));
        })));
        let Some(before) = before else { return };
        for v in [before.saturating_sub(10), before] {
            let t = Instant::now();
            println!("set {v}: {:?} in {:?}", set(v), t.elapsed());
            while let Ok((b, n, at)) = heard.recv_timeout(Duration::from_millis(500)) {
                println!("  told {b:?} -> {n} after {:?}", at.duration_since(t));
            }
        }
        listen(None);
    }
}
