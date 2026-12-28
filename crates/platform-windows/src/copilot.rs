//! The Copilot key as an Alt key. The key is not one of its own: the keyboard says that Windows, Shift and F23 are pressed
//! together. So those are taken when F23 comes, and Alt is held instead for as long as the key is.

use ol_core::{AppError, AppResult};
use std::cell::Cell;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Marks keys that were sent by this app.
const OURS: usize = 0x4f4c_4b59;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Pass,
    Swallow,
    /// Lets the two go that came with it, and holds Alt.
    Hold,
    Let,
}
/// What is known of the key.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Key {
    held: bool,
    /// Ends of the two that are still to come from the keyboard, and mean nothing any more.
    win: bool,
    shift: bool,
}
impl Key {
    fn next(&mut self, code: VIRTUAL_KEY, up: bool, with: bool) -> Do {
        match (code, up) {
            (VK_F23, false) if self.held => Do::Swallow,
            (VK_F23, false) if with => {
                *self = Self { held: true, win: true, shift: true };
                Do::Hold
            }
            (VK_F23, true) if self.held => {
                self.held = false;
                Do::Let
            }
            (VK_LWIN, true) if self.win => {
                self.win = false;
                Do::Swallow
            }
            (VK_LSHIFT, true) if self.shift => {
                self.shift = false;
                Do::Swallow
            }
            // The keyboard says them again while the key is held.
            (VK_LWIN | VK_LSHIFT, false) if self.held => Do::Swallow,
            _ => Do::Pass,
        }
    }
}
thread_local! {
    static KEY: Cell<Key> = const { Cell::new(Key { held: false, win: false, shift: false }) };
}
fn send(keys: &[(VIRTUAL_KEY, bool)]) {
    let all: Vec<INPUT> = keys
        .iter()
        .map(|(k, up)| {
            let mut flags = if *up { KEYEVENTF_KEYUP } else { Default::default() };
            if *k == VK_LWIN {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            let ki = KEYBDINPUT { wVk: *k, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() };
            INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
        })
        .collect();
    // SAFETY: a sized list of inputs.
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}
extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    if code != HC_ACTION as i32 {
        return pass();
    }
    // SAFETY: valid for the length of the call, as the system promises for this hook.
    let e = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
    let key = VIRTUAL_KEY(e.vkCode as u16);
    if e.dwExtraInfo == OURS || ![VK_F23, VK_LWIN, VK_LSHIFT].contains(&key) {
        return pass();
    }
    let with = key == VK_F23 && crate::desktop::down(VK_LWIN) && crate::desktop::down(VK_LSHIFT);
    let mut k = KEY.get();
    let what = k.next(key, e.flags.0 & LLKHF_UP.0 != 0, with);
    KEY.set(k);
    match what {
        Do::Pass => return pass(),
        Do::Swallow => {}
        // Alt comes first: the Windows key let go by itself would open Start.
        Do::Hold => send(&[(VK_LMENU, false), (VK_LSHIFT, true), (VK_LWIN, true)]),
        Do::Let => send(&[(VK_LMENU, true)]),
    }
    LRESULT(1)
}

static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
pub fn set(on: bool) -> AppResult<()> {
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    if running.as_ref().is_some_and(|(_, t)| !t.is_finished()) == on {
        return Ok(());
    }
    if let Some((id, thread)) = running.take() {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
    if !on {
        return Ok(());
    }
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        // SAFETY: a static function; the hook lives as long as the loop of this thread and is taken away after it.
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0);
            let _ = ready.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            let _ = UnhookWindowsHookEx(hook);
        }
        // Never leaves Alt held down.
        if KEY.get().held {
            send(&[(VK_LMENU, true)]);
        }
    });
    let id = started.recv_timeout(Duration::from_secs(3)).ok().flatten();
    let id = id.ok_or_else(|| AppError::internal("코파일럿 키를 바꾸지 못했습니다."))?;
    *running = Some((id, thread));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_key_becomes_alt_from_beginning_to_end() {
        let mut k = Key::default();
        assert_eq!([k.next(VK_LWIN, false, false), k.next(VK_LSHIFT, false, false)], [Do::Pass, Do::Pass]);
        assert_eq!(k.next(VK_F23, false, true), Do::Hold);
        // It repeats while it is held.
        assert_eq!([k.next(VK_LWIN, false, false), k.next(VK_F23, false, true)], [Do::Swallow, Do::Swallow]);
        assert_eq!(k.next(VK_F23, true, false), Do::Let);
        assert_eq!([k.next(VK_LSHIFT, true, false), k.next(VK_LWIN, true, false)], [Do::Swallow, Do::Swallow]);
        assert_eq!(k, Key::default());
    }
    #[test]
    fn the_real_windows_and_shift_keys_stay_what_they_are() {
        let mut k = Key::default();
        for (code, up) in [(VK_LWIN, false), (VK_LWIN, true), (VK_LSHIFT, false), (VK_LSHIFT, true), (VK_F23, false)] {
            assert_eq!(k.next(code, up, false), Do::Pass);
        }
    }
}
