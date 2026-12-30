//! The volume keys. They are taken before the system sees them, so that its own sign does not appear, and handed to the
//! app, which does what they say. Every other key passes untouched and unread. The keys for the brightness never reach
//! Windows as keys on most computers, so those stay with the system.

use crate::frow::Does;
use ol_core::{AppError, AppResult};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub key: Key,
    /// With Shift and Alt: a quarter of a step, as on the Mac.
    pub fine: bool,
}
/// What this app sends by itself is not taken again.
const PASS: usize = 0x4B41_4843;
/// Lets the system do it after all.
pub fn pass_on(key: Key) {
    let vk = match key {
        Key::VolumeUp => VK_VOLUME_UP,
        Key::VolumeDown => VK_VOLUME_DOWN,
        Key::Mute => VK_VOLUME_MUTE,
        Key::BrightnessUp | Key::BrightnessDown => return,
    };
    tap(vk);
}
/// A key without the Windows key that is held with it, and without the Start menu that would open for that.
fn plain(vk: VIRTUAL_KEY) {
    let one = |k: VIRTUAL_KEY, up: bool| {
        let mut how = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        if k == VK_LWIN || k == VK_RWIN {
            how |= KEYEVENTF_EXTENDEDKEY;
        }
        // SAFETY: only looks up a number. Some programs read that of the place of the key.
        let scan = unsafe { MapVirtualKeyW(u32::from(k.0), MAPVK_VK_TO_VSC) } as u16;
        let ki = KEYBDINPUT { wVk: k, wScan: scan, dwFlags: how, dwExtraInfo: PASS, ..Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
    };
    let none = VIRTUAL_KEY(0xE8);
    let mut all = vec![one(none, false), one(none, true)];
    all.extend([VK_LWIN, VK_RWIN].into_iter().filter(|k| crate::desktop::down(*k)).map(|k| one(k, true)));
    all.extend([one(vk, false), one(vk, true)]);
    // SAFETY: whole structures of the size that is told.
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}
/// The choice of the screens, as Windows and P open it.
pub fn screens() {
    let one = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                dwExtraInfo: PASS,
                ..Default::default()
            },
        },
    };
    let p = VIRTUAL_KEY(0x50);
    // SAFETY: as above.
    unsafe {
        SendInput(&[one(VK_LWIN, false), one(p, false), one(p, true), one(VK_LWIN, true)], size_of::<INPUT>() as i32)
    };
}
fn tap(vk: VIRTUAL_KEY) {
    let one = |up| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: up, dwExtraInfo: PASS, ..Default::default() } },
    };
    // SAFETY: two whole structures of the size that is told.
    unsafe { SendInput(&[one(KEYBD_EVENT_FLAGS(0)), one(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}
/// Whether a key is ours at this moment. Asked for every press and has to answer at once.
type Wants = Arc<dyn Fn(Key) -> bool + Send + Sync>;
type Listener = Arc<dyn Fn(Press) + Send + Sync>;

struct State {
    wants: Wants,
    tell: Listener,
    /// Ours since it went down, so that its end is not left to the system alone.
    down: Option<u32>,
    /// The same for a key of the upper row.
    row: Option<u32>,
}
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}
fn key_of(code: u32) -> Option<Key> {
    Some(match VIRTUAL_KEY(code as u16) {
        VK_VOLUME_UP => Key::VolumeUp,
        VK_VOLUME_DOWN => Key::VolumeDown,
        VK_VOLUME_MUTE => Key::Mute,
        _ => return None,
    })
}
extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    if code != HC_ACTION as i32 {
        return pass();
    }
    // SAFETY: valid for the length of the call, as the system promises for this hook.
    let e = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
    if e.dwExtraInfo == PASS {
        return pass();
    }
    let up = e.flags.0 & LLKHF_UP.0 != 0;
    let row = crate::frow::of(e.vkCode);
    if row.is_some() && crate::copilot::media_first(&e) {
        return if e.flags.0 & LLKHF_INJECTED.0 != 0 { pass() } else { LRESULT(1) };
    }
    if let Some(does) = row {
        let held = |all: &[VIRTUAL_KEY]| all.iter().any(|k| crate::desktop::down(*k));
        let ours = STATE.with_borrow_mut(|s| {
            let Some(s) = s.as_mut() else { return false };
            // Its end belongs to whoever had its beginning.
            if up {
                return s.row.take_if(|d| *d == e.vkCode).is_some();
            }
            if held(&[VK_CONTROL, VK_MENU, VK_SHIFT]) {
                return false;
            }
            let again = s.row == Some(e.vkCode);
            s.row = Some(e.vkCode);
            if held(&[VK_LWIN, VK_RWIN]) {
                // With the Windows key it is the plain key itself.
                let vk = VIRTUAL_KEY(e.vkCode as u16);
                crate::later::run(move || plain(vk));
                return true;
            }
            let key = match does {
                Does::Mute => Key::Mute,
                Does::Softer => Key::VolumeDown,
                Does::Louder => Key::VolumeUp,
                Does::Darker => Key::BrightnessDown,
                Does::Lighter => Key::BrightnessUp,
                _ => {
                    if !again {
                        crate::frow::tell(does);
                    }
                    return true;
                }
            };
            if !(s.wants)(key) {
                pass_on(key);
            } else if !(again && key == Key::Mute) {
                (s.tell)(Press { key, fine: false });
            }
            true
        });
        return if ours { LRESULT(1) } else { pass() };
    }
    let Some(key) = key_of(e.vkCode) else { return pass() };
    // With Alt alone they are for the light. The keys of the computer for it only reach Windows, which is slow with them.
    let held = crate::desktop::down;
    let key = match key {
        Key::VolumeUp if held(VK_MENU) && !held(VK_SHIFT) => Key::BrightnessUp,
        Key::VolumeDown if held(VK_MENU) && !held(VK_SHIFT) => Key::BrightnessDown,
        k => k,
    };
    let ours = STATE.with_borrow_mut(|s| {
        let Some(s) = s.as_mut() else { return false };
        if up {
            return s.down.take_if(|d| *d == e.vkCode).is_some();
        }
        let again = s.down == Some(e.vkCode);
        if !again && !(s.wants)(key) {
            return false;
        }
        s.down = Some(e.vkCode);
        // Held down, the silence would come and go.
        if !(again && key == Key::Mute) {
            if matches!(key, Key::BrightnessUp | Key::BrightnessDown) && !again {
                // Or the app in front would open its menu when Alt is let go.
                crate::later::run(|| tap(VIRTUAL_KEY(0xE8)));
            }
            (s.tell)(Press { key, fine: held(VK_SHIFT) && held(VK_MENU) });
        }
        true
    });
    if ours {
        LRESULT(1)
    } else {
        pass()
    }
}

static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
pub fn is_running() -> bool {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|(_, t)| !t.is_finished())
}
pub fn stop() {
    if let Some((id, thread)) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
}
pub fn watch(wants: Wants, tell: Listener) -> AppResult<()> {
    stop();
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        crate::level::urgent();
        STATE.set(Some(State { wants, tell, down: None, row: None }));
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
    });
    let id = started.recv_timeout(Duration::from_secs(3)).ok().flatten();
    let id = id.ok_or_else(|| AppError::internal("음량 키를 살피지 못했습니다."))?;
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, thread));
    Ok(())
}
