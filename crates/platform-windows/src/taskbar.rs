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

// ---- where it is, and whether it hides

use ol_core::{AppError, AppResult};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

const ADVANCED: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
/// What the settings of Windows write as well: 0 left, 1 above, 2 right, 3 below. Older versions do not have it.
const LOCATION: windows::core::PCWSTR = w!("TaskbarLocation");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub edge: u32,
    pub hides: bool,
    /// Whether this Windows lets it go to another side.
    pub moves: bool,
}
fn data() -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() }
}
fn location() -> Option<u32> {
    let (mut v, mut n) = (0u32, size_of::<u32>() as u32);
    let out = (&raw mut v).cast();
    // SAFETY: static names, and an output of exactly the size that is given.
    let r =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, ADVANCED, LOCATION, RRF_RT_REG_DWORD, None, Some(out), Some(&mut n)) };
    r.is_ok().then_some(v)
}
pub fn get() -> Bar {
    let mut d = data();
    // SAFETY: a sized record of ours.
    unsafe {
        SHAppBarMessage(ABM_GETTASKBARPOS, &mut d);
        let state = SHAppBarMessage(ABM_GETSTATE, &mut data());
        Bar { edge: d.uEdge, hides: state as u32 & ABS_AUTOHIDE != 0, moves: location().is_some() }
    }
}
pub fn hide(on: bool) -> AppResult<Bar> {
    let mut d = data();
    // SAFETY: the taskbar's own window and a sized record. The state is a number in a field for one.
    unsafe {
        d.hWnd = FindWindowW(w!("Shell_TrayWnd"), None).map_err(|_| failed())?;
        d.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
    wait(|b| b.hides == on)
}
fn failed() -> AppError {
    AppError::internal("작업 표시줄을 바꾸지 못했습니다. Windows 설정에서 바꿔 보세요.")
}
/// The taskbar answers by doing it, a moment later.
fn wait(done: impl Fn(&Bar) -> bool) -> AppResult<Bar> {
    for _ in 0..40 {
        let b = get();
        if done(&b) {
            return Ok(b);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(failed())
}
fn put(edge: u32) -> AppResult<()> {
    let value = edge.to_ne_bytes();
    let (all, what): (HWND, Vec<u16>) = (HWND_BROADCAST, "TraySettings\0".encode_utf16().collect());
    // SAFETY: a number of four bytes, and a terminated text that outlives the call.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, ADVANCED, LOCATION, REG_DWORD.0, Some(value.as_ptr().cast()), 4)
            .ok()
            .map_err(|_| failed())?;
        SendMessageTimeoutW(all, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as _), SMTO_ABORTIFHUNG, 1000, None);
    }
    Ok(())
}
/// Only where Windows itself knows the setting. When the taskbar does not follow, everything is as it was before.
pub fn go_to(edge: u32) -> AppResult<Bar> {
    let old = location().filter(|_| edge < 4).ok_or_else(|| {
        AppError::unsupported("이 Windows 버전에서는 작업 표시줄을 옮길 수 없습니다. Windows를 업데이트하세요.")
    })?;
    put(edge)?;
    wait(|b| b.edge == edge).inspect_err(|_| {
        let _ = put(old);
    })
}
