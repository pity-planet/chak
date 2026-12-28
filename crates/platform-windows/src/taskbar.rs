//! Whether the taskbar is dark, which the person sets apart from the look of apps.

use std::sync::Arc;
use windows::core::w;
use windows::Win32::System::Registry::*;

const WHERE: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

pub fn is_dark() -> bool {
    let (mut light, mut n) = (0u32, size_of::<u32>() as u32);
    // SAFETY: static names, and an output of exactly the size that is given.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            WHERE,
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut n),
        )
    };
    r.is_err() || light == 0
}

/// Tells of every change. Its thread sleeps in between, for the rest of the app's life.
pub fn watch(tell: Arc<dyn Fn(bool) + Send + Sync>) {
    let _ = std::thread::Builder::new().name("taskbar".into()).spawn(move || {
        let mut key = HKEY::default();
        // SAFETY: the key is opened here for this thread alone and closed when nothing more can be heard.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, WHERE, None, KEY_NOTIFY, &mut key).is_err() {
                return;
            }
            let mut was = is_dark();
            while RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, None, false).is_ok() {
                let dark = is_dark();
                if dark != was {
                    was = dark;
                    tell(dark);
                }
            }
            let _ = RegCloseKey(key);
        }
    });
}
