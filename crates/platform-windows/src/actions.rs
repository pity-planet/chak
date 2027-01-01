//! What the slices of the ring and the corners can ask of the system, each by the way Windows has for it.

use crate::sound;
use ol_core::{AppError, AppResult};
use std::sync::{Mutex, PoisonError};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerSetRequest, SetSuspendState,
};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Trackpads that knock are not known to Windows.
pub fn knock(_strong: bool) {}

/// Presses these together and lets them go again. Nothing while the person holds a key that would make something else of it.
fn press(keys: &[VIRTUAL_KEY]) -> AppResult<()> {
    if crate::desktop::modified() {
        return Err(AppError::internal("누르고 있는 키를 떼고 다시 시도하세요."));
    }
    let one = |k: &VIRTUAL_KEY, up: bool| {
        let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
        if [VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE].contains(k) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: flags, ..Default::default() } },
        }
    };
    let all: Vec<INPUT> = keys.iter().map(|k| one(k, false)).chain(keys.iter().rev().map(|k| one(k, true))).collect();
    // SAFETY: a sized list of inputs.
    if unsafe { SendInput(&all, size_of::<INPUT>() as i32) } as usize == all.len() {
        return Ok(());
    }
    // Never leaves a key held down.
    let up: Vec<INPUT> = keys.iter().map(|k| one(k, true)).collect();
    // SAFETY: as above.
    unsafe { SendInput(&up, size_of::<INPUT>() as i32) };
    Err(AppError::internal("Windows가 키를 받지 않았습니다."))
}

pub enum View {
    All,
    Front,
    Desktop,
}
pub fn expose(view: View) -> AppResult<()> {
    match view {
        // Windows has one view for all windows and none for those of one app.
        View::All | View::Front => press(&[VK_LWIN, VK_TAB]),
        View::Desktop => press(&[VK_LWIN, VK_D]),
    }
}
/// The notices and the calendar.
pub fn notices() -> AppResult<()> {
    press(&[VK_LWIN, VK_N])
}
/// The search of the system.
pub fn spotlight() -> AppResult<()> {
    press(&[VK_LWIN, VK_S])
}
pub fn lock() -> AppResult<()> {
    // SAFETY: no arguments.
    unsafe { LockWorkStation() }.map_err(|_| AppError::internal("화면을 잠그지 못했습니다."))
}
/// Turns the displays off. Any key or movement brings them back.
pub fn display() -> AppResult<()> {
    // The hand is still on its way from the button that asked for it.
    std::thread::sleep(std::time::Duration::from_millis(600));
    // SAFETY: a message with plain numbers, to a window of the desktop, that waits no longer than told.
    unsafe {
        SendMessageTimeoutW(
            GetShellWindow(),
            WM_SYSCOMMAND,
            WPARAM(SC_MONITORPOWER as usize),
            LPARAM(2),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(())
}
pub fn sleep() -> AppResult<()> {
    // SAFETY: plain flags: sleep, not hibernation, and what wakes the computer stays as it is.
    if unsafe { SetSuspendState(0, 0, 0) } != 0 {
        Ok(())
    } else {
        Err(AppError::internal("이 PC를 절전 상태로 바꾸지 못했습니다."))
    }
}
pub fn media(next: bool) -> AppResult<()> {
    press(&[if next { VK_MEDIA_NEXT_TRACK } else { VK_MEDIA_PLAY_PAUSE }])
}
/// Light becomes dark and back, for the apps and for the taskbar.
pub fn dark() -> AppResult<bool> {
    let dark = !crate::taskbar::is_dark();
    let light = u32::from(!dark).to_ne_bytes();
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        // SAFETY: static names and a number of four bytes.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some(light.as_ptr().cast()), 4) }
            .ok()
            .map_err(|_| AppError::internal("다크 모드를 바꾸지 못했습니다."))?;
    }
    let what: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
    // SAFETY: a terminated text that outlives the call.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(what.as_ptr() as _),
            SMTO_ABORTIFHUNG,
            500,
            None,
        );
    }
    Ok(dark)
}

/// The request that keeps the displays on, as a number so that any thread may give it back.
static AWAKE: Mutex<Option<isize>> = Mutex::new(None);
pub fn keep_awake(on: bool) -> AppResult<()> {
    let mut held = AWAKE.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_some() == on {
        return Ok(());
    }
    if let Some(h) = held.take() {
        let h = HANDLE(h as _);
        // SAFETY: made below, and given back once.
        unsafe {
            let _ = PowerClearRequest(h, PowerRequestDisplayRequired);
            let _ = CloseHandle(h);
        }
        return Ok(());
    }
    let failed = |_| AppError::internal("깨어 있게 하지 못했습니다.");
    let mut why: Vec<u16> = "Operating Layer\0".encode_utf16().collect();
    let reason = REASON_CONTEXT {
        Version: 0,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: windows::core::PWSTR(why.as_mut_ptr()) },
    };
    // SAFETY: the text lives until the request is made, which copies it.
    unsafe {
        let h = PowerCreateRequest(&reason).map_err(failed)?;
        PowerSetRequest(h, PowerRequestDisplayRequired).map_err(|e| {
            let _ = CloseHandle(h);
            failed(e)
        })?;
        *held = Some(h.0 as isize);
    }
    Ok(())
}
pub fn is_awake() -> bool {
    AWAKE.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}
/// Silences the microphone or lets it hear again. Windows remembers its level by itself.
pub fn mic(
    _load: impl Fn(&str) -> AppResult<Option<f32>>,
    _save: impl Fn(&str, Option<f32>) -> AppResult<()>,
) -> AppResult<bool> {
    sound::switch_mic()
}
