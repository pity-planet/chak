//! The keys F1 to F12, each doing what the person has chosen, the moment it is pressed. Most notebooks give the keys for
//! the light to Windows alone, which is slow with them and tells no app. With the Fn lock on, the row sends plain keys
//! instead, and then this app can hear them as any other. That works with every keyboard; on some notebooks the lock can
//! be turned from here as well.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use windows::core::w;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Does {
    /// What Windows makes of it.
    Itself,
    Mute,
    Softer,
    Louder,
    Mic,
    Darker,
    Lighter,
    /// The choice of the screens.
    Screens,
    Play,
}
const ALL: [(Does, &str); 9] = [
    (Does::Itself, "none"),
    (Does::Mute, "mute"),
    (Does::Softer, "softer"),
    (Does::Louder, "louder"),
    (Does::Mic, "mic"),
    (Does::Darker, "darker"),
    (Does::Lighter, "lighter"),
    (Does::Screens, "screens"),
    (Does::Play, "play"),
];
impl Does {
    pub fn named(name: &str) -> Option<Self> {
        ALL.iter().find(|a| a.1 == name).map(|a| a.0)
    }
    pub fn name(self) -> &'static str {
        ALL.iter().find(|a| a.0 == self).map_or("none", |a| a.1)
    }
}
pub type Row = [Does; 12];
/// What is printed on the row, where that is known for the maker.
pub fn printed() -> Option<Row> {
    use Does::*;
    match maker().as_str() {
        m if m.starts_with("lenovo") => {
            Some([Mute, Softer, Louder, Mic, Darker, Lighter, Screens, Itself, Itself, Itself, Itself, Itself])
        }
        _ => None,
    }
}
fn maker() -> String {
    use windows::Win32::System::Registry::*;
    let (mut b, mut len) = ([0u16; 128], 256u32);
    let path = w!(r"HARDWARE\DESCRIPTION\System\BIOS");
    // SAFETY: a buffer and its length in bytes.
    let r = unsafe {
        let to = Some(b.as_mut_ptr().cast());
        RegGetValueW(HKEY_LOCAL_MACHINE, path, w!("SystemManufacturer"), RRF_RT_REG_SZ, None, to, Some(&mut len))
    };
    if r.is_ok() {
        crate::displays::wide(&b).to_lowercase()
    } else {
        String::new()
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static MAP: [AtomicU8; 12] = [const { AtomicU8::new(0) }; 12];
type Listener = Arc<dyn Fn(Does) + Send + Sync>;
static TELL: Mutex<Option<Listener>> = Mutex::new(None);
/// `tell` hears those that are neither for the sound nor for the light.
pub fn set(row: Option<Row>, tell: Option<Listener>) {
    ON.store(row.is_some(), SeqCst);
    for (to, d) in MAP.iter().zip(row.unwrap_or([Does::Itself; 12])) {
        to.store(d as u8, SeqCst);
    }
    *TELL.lock().unwrap_or_else(PoisonError::into_inner) = tell;
}
/// What the key with this number does by itself.
pub(crate) fn of(vk: u32) -> Option<Does> {
    if !ON.load(SeqCst) {
        return None;
    }
    let n = MAP.get(vk.checked_sub(0x70)? as usize)?.load(SeqCst);
    ALL.iter().map(|a| a.0).find(|d| *d as u8 == n).filter(|d| *d != Does::Itself)
}
pub(crate) fn tell(d: Does) {
    let tell = TELL.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(t) = tell {
        crate::later::run(move || t(d));
    }
}

/// The Fn lock of a Lenovo, by way of its own driver. The numbers are those that its programs use.
fn lenovo(word: u32) -> Option<u32> {
    let (mut out, mut n) = (0u32, 0);
    // SAFETY: a fixed name, two numbers of the size that is told, and the handle is given back.
    unsafe {
        let all = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0;
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let h = CreateFileW(w!(r"\\.\EnergyDrv"), all, share, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let (i, o) = ((&raw const word).cast(), (&raw mut out).cast());
        let r = DeviceIoControl(h, 0x8310_20E8, Some(i), 4, Some(o), 4, Some(&mut n), None);
        let _ = CloseHandle(h);
        r.ok()?;
    }
    Some(out)
}
/// Whether the row sends plain keys. Nothing where that cannot be asked here.
pub fn lock() -> Option<bool> {
    maker().starts_with("lenovo").then(|| lenovo(2))?.map(|v| v >> 10 & 1 == 1)
}
pub fn set_lock(on: bool) -> bool {
    lock().is_some_and(|now| now == on || lenovo(if on { 0xE } else { 0xF }).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_does_what_was_chosen_and_the_others_nothing() {
        let mut row = [Does::Itself; 12];
        (row[4], row[5]) = (Does::Darker, Does::Lighter);
        set(Some(row), None);
        assert_eq!(
            (of(0x74), of(0x75), of(0x70), of(0x41), of(0x7C)),
            (Some(Does::Darker), Some(Does::Lighter), None, None, None)
        );
        set(None, None);
        assert_eq!(of(0x74), None);
        assert!(ALL.iter().all(|(d, n)| Does::named(n) == Some(*d) && d.name() == *n) && Does::named("x").is_none());
    }
}
