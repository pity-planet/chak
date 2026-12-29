//! Three fingers up lead home on the phone. Windows has its own use for them, all windows side by side, and would do both.
//! So it rests while the pointer is on the phone, and has them back as soon as it leaves. What was set before is written
//! down first: should this program end in between, it is put back when it begins the next time.

use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;

const AT: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad");
const WHAT: windows::core::PCWSTR = w!("ThreeFingerSlideEnabled");
/// So far up, in millimetres, and so much more than to a side.
const UP: f64 = 7.0;

fn kept() -> PathBuf {
    std::env::temp_dir().join("chak-three-fingers")
}
fn now() -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: a number of the size that is told.
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, AT, WHAT, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n))
    };
    (r == ERROR_SUCCESS).then_some(v)
}
fn set(v: Option<u32>) -> bool {
    // SAFETY: as above; one value of one key that belongs to this person.
    unsafe {
        match v {
            Some(v) => RegSetKeyValueW(HKEY_CURRENT_USER, AT, WHAT, REG_DWORD.0, Some((&raw const v).cast()), 4),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, AT, WHAT),
        }
    }
    .is_ok()
}
/// Windows leaves three fingers alone.
pub fn rest() {
    if kept().exists() || now() == Some(0) {
        return;
    }
    let was = now().map_or_else(|| "-".to_owned(), |v| v.to_string());
    if std::fs::write(kept(), was).is_ok() {
        set(Some(0));
    }
}
/// They are as they were.
pub fn back() {
    let Ok(was) = std::fs::read_to_string(kept()) else { return };
    if set(was.trim().parse().ok()) {
        let _ = std::fs::remove_file(kept());
    }
}
/// Follows three fingers or more until all of them are off.
#[derive(Debug, Default)]
pub struct Three {
    from: Option<(f64, f64)>,
    done: bool,
}
impl Three {
    /// Whether these fingers belong to it, and whether they have asked for the home screen just now.
    pub fn next(&mut self, f: &[(usize, f64, f64)]) -> (bool, bool) {
        if f.len() < 3 {
            if f.is_empty() {
                *self = Self::default();
            }
            // The others leave one after the other: they mean nothing by themselves.
            return (self.from.is_some(), false);
        }
        let n = f.len() as f64;
        let mid = (f.iter().map(|p| p.1).sum::<f64>() / n, f.iter().map(|p| p.2).sum::<f64>() / n);
        let from = *self.from.get_or_insert(mid);
        let (side, up) = ((mid.0 - from.0).abs(), from.1 - mid.1);
        let home = !self.done && up > UP && up > side * 1.3;
        self.done |= home;
        (true, home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(y: f64) -> Vec<(usize, f64, f64)> {
        (0..3).map(|i| (i, 30.0 + 15.0 * i as f64, y)).collect()
    }
    #[test]
    fn three_up_are_home_once_and_the_last_ones_mean_nothing() {
        let mut t = Three::default();
        let all: Vec<_> = (0..12).map(|i| t.next(&at(60.0 - f64::from(i))).1).collect();
        assert_eq!(all.iter().filter(|h| **h).count(), 1);
        assert_eq!(t.next(&at(40.0)[..2]), (true, false));
        assert_eq!(t.next(&[]), (false, false));
        // Down is something else.
        assert!((0..12).all(|i| !t.next(&at(40.0 + f64::from(i))).1));
    }
}
