//! Physical key substitutions on the original Copilot / Caps Lock hook.
use ol_core::{AppError, AppResult};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OURS: usize = 0x4f4c_4b59;
const EXT: u16 = 0x100;
pub const COPILOT: u16 = 0x200;
pub const CAPS: u16 = 0x3a;
pub const ALT: u16 = 0x38;
pub const HANGUL: u16 = 0x72;
const HANJA: u16 = 0x71;
const WIN: u16 = 0x15b;
const SHIFT: u16 = 0x2a;
const F23: u16 = 0x6e;
pub type Pair = (u16, u16);

pub fn valid(k: u16) -> bool {
    matches!(k, 1..=0x53 | 0x56..=0x58 | 0x64..=0x6f | HANJA | HANGUL | 0x11c | 0x11d | 0x135 | 0x137 | 0x138 | 0x147..=0x149 | 0x14b | 0x14d | 0x14f..=0x153 | 0x15b..=0x15d | COPILOT)
}

pub fn check(pairs: &[Pair]) -> AppResult<()> {
    for (i, &(from, to)) in pairs.iter().enumerate() {
        if !valid(from) || !valid(to) || from == to {
            return Err(AppError::invalid("서로 다른 키 두 개를 고르세요."));
        }
        if pairs[..i].iter().any(|p| p.0 == from) {
            return Err(AppError::invalid("이미 바꾼 키입니다. 기존 바꾸기를 먼저 끄거나 지우세요."));
        }
    }
    Ok(())
}

fn number(scan: u32, extended: bool, vk: u32) -> u16 {
    match (scan, vk) {
        (0x72 | 0xf2, _) | (0, 0x15) => HANGUL,
        (0x71 | 0xf1, _) | (0, 0x19) => HANJA,
        (0, 0x86) => F23,
        (1..=127, _) => scan as u16 | if extended { EXT } else { 0 },
        _ => 0,
    }
}

#[derive(Default)]
struct Mapping {
    pairs: Vec<Pair>,
    // Zero means swallowed until release, including repeats after cancellation.
    held: Vec<Pair>,
    prefix: Vec<u16>,
    capture: Option<Instant>,
    picked: Option<u16>,
    locked: bool,
}

type Output = Vec<(u16, bool)>;
impl Mapping {
    fn release(&mut self) -> Output {
        let mut out = vec![];
        for (_, target) in &mut self.held {
            if *target != 0 && !out.contains(&(*target, true)) {
                out.push((*target, true));
            }
            *target = 0;
        }
        self.capture = None;
        self.picked = None;
        self.prefix.clear();
        out
    }

    fn next(&mut self, key: u16, up: bool, modified: bool) -> Option<Output> {
        if let Some(i) = self.held.iter().position(|p| p.0 == key) {
            let target = self.held[i].1;
            if up {
                self.held.swap_remove(i);
                if self.capture.is_some() && self.prefix.contains(&key) {
                    self.picked = Some(key);
                    self.capture = None;
                }
                self.prefix.retain(|&k| k != key);
                if target != 0 && !self.held.iter().any(|p| p.1 == target) {
                    return Some(vec![(target, true)]);
                }
            } else if target != 0 && !matches!(target, HANGUL | HANJA | CAPS | 0x45 | 0x46) && key != COPILOT {
                return Some(vec![(target, false)]);
            }
            return Some(vec![]);
        }
        if up || self.locked || !valid(key) {
            return None;
        }
        let mut out = vec![];
        if key == COPILOT {
            // Windows and Shift may already have been remapped themselves.
            for k in [SHIFT, WIN] {
                if let Some((_, target)) = self.held.iter_mut().find(|p| p.0 == k) {
                    if *target != 0 {
                        out.push((*target, true));
                        *target = 0;
                    }
                } else {
                    out.push((k, true));
                    self.held.push((k, 0));
                }
            }
            self.prefix.clear();
        }
        if self.capture.is_some() {
            self.held.push((key, 0));
            if matches!(key, WIN | SHIFT) {
                self.prefix.push(key);
            } else {
                self.picked = Some(key);
                self.capture = None;
            }
            return Some(out);
        }
        let &(_, target) = self.pairs.iter().find(|p| p.0 == key)?;
        if key == CAPS && target == HANGUL && modified {
            return None;
        }
        if !self.held.iter().any(|p| p.1 == target) {
            out.insert(0, (target, false));
        }
        self.held.push((key, target));
        Some(out)
    }
}

static STATE: Mutex<Mapping> =
    Mutex::new(Mapping { pairs: vec![], held: vec![], prefix: vec![], capture: None, picked: None, locked: false });
fn state() -> std::sync::MutexGuard<'static, Mapping> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn input(k: u16, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if k & EXT != 0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let vk = match k {
        HANGUL => VK_HANGUL,
        HANJA => VK_HANJA,
        _ => {
            flags |= KEYEVENTF_SCANCODE;
            VIRTUAL_KEY(0)
        }
    };
    let ki = KEYBDINPUT { wVk: vk, wScan: k & 255, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn queue(out: Output) {
    if out.is_empty() {
        return;
    }
    crate::later::run(move || {
        let mut all = vec![];
        for (k, up) in out {
            if k == COPILOT {
                if up {
                    all.extend([F23, SHIFT, WIN].map(|n| input(n, true)))
                } else {
                    all.extend([WIN, SHIFT, F23].map(|n| input(n, false)))
                }
            } else {
                all.push(input(k, up))
            }
        }
        // SAFETY: a contiguous batch of initialized keyboard inputs.
        unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
    });
}

/// The media hook can be ahead of us for the function row.
pub(crate) fn media_first(e: &KBDLLHOOKSTRUCT) -> bool {
    e.dwExtraInfo == OURS || remap(e)
}

fn remap(e: &KBDLLHOOKSTRUCT) -> bool {
    if e.flags.0 & LLKHF_INJECTED.0 != 0 || e.dwExtraInfo == OURS {
        return false;
    }
    let mut s = state();
    if s.locked || (s.capture.is_none() && s.pairs.is_empty() && s.held.is_empty()) {
        return false;
    }
    let mut key = number(e.scanCode, e.flags.0 & LLKHF_EXTENDED.0 != 0, e.vkCode);
    let up = e.flags.0 & LLKHF_UP.0 != 0;
    if s.capture.is_some() {
        let mut pid = 0;
        // SAFETY: reads the foreground owner only during explicit key selection.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        if pid != std::process::id() || s.capture.is_some_and(|t| Instant::now() >= t) {
            s.capture = None;
            s.prefix.clear();
        }
    }
    let down = crate::desktop::down;
    if key == F23
        && (s.held.iter().any(|p| p.0 == COPILOT)
            || ((s.capture.is_some() || s.pairs.iter().any(|p| p.0 == COPILOT))
                && [WIN, SHIFT].iter().all(|&k| {
                    s.prefix.contains(&k)
                        || s.held.iter().any(|p| p.0 == k)
                        || down(if k == WIN { VK_LWIN } else { VK_LSHIFT })
                })))
    {
        key = COPILOT;
    }
    let modified = key == CAPS && [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down);
    if let Some(mut out) = s.next(key, up, modified) {
        // The original Korean make-only keys report a single high-bit scan.
        if !up && matches!(e.scanCode, 0xf1 | 0xf2) && matches!(key, HANGUL | HANJA) {
            out.extend(s.next(key, true, false).unwrap_or_default());
        }
        queue(out);
        true
    } else {
        false
    }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the record is valid only during HC_ACTION.
    if code == HC_ACTION as i32 && remap(unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) }) {
        return LRESULT(1);
    }
    // SAFETY: pass through the original event.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Wait for the last key-up before the process exits.
pub fn shutdown() {
    let _ = set(vec![], false);
    let (tx, rx) = std::sync::mpsc::channel();
    crate::later::run(move || {
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_secs(1));
}

pub fn picked() -> Option<u16> {
    state().picked.take()
}
pub fn lock(locked: bool) {
    let mut s = state();
    s.locked = locked;
    if locked {
        queue(s.release());
        s.held.clear();
    }
}
// The forwarding hook is installed at the start of a drive. Move this
// existing hook to the front so only its tagged output reaches that hook.
pub fn driving(on: bool) -> AppResult<()> {
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    queue(state().release());
    if on && running.is_some() {
        stop(&mut running);
        start(&mut running)?;
    }
    Ok(())
}

type Worker = Option<(u32, JoinHandle<()>)>;
static RUNNING: Mutex<Worker> = Mutex::new(None);
pub fn set(pairs: Vec<Pair>, capture: bool) -> AppResult<()> {
    check(&pairs)?;
    let on = capture || !pairs.is_empty();
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let mut s = state();
        queue(s.release());
        s.pairs = pairs;
        s.capture = capture.then(|| Instant::now() + Duration::from_secs(15));
        if !on {
            s.held.clear();
        }
    }
    if running.as_ref().is_some_and(|(_, t)| !t.is_finished()) == on {
        return Ok(());
    }
    stop(&mut running);
    if on {
        start(&mut running)?;
    }
    Ok(())
}

fn stop(running: &mut Worker) {
    if let Some((id, thread)) = running.take() {
        // SAFETY: only asks that thread to leave its loop.
        if unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
            let _ = thread.join();
        }
    }
}

fn start(running: &mut Worker) -> AppResult<()> {
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        crate::level::urgent();
        // SAFETY: a static function; the hook lives as long as the loop of this thread and is taken away after it.
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0);
            // Ensure PostThreadMessage can immediately reach this thread.
            let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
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
    let id = id.ok_or_else(|| AppError::internal("키의 역할을 바꾸지 못했습니다."))?;
    *running = Some((id, thread));
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_positions_and_duplicates() {
        assert_eq!(number(0x38, true, 0x15), 0x138);
        assert_eq!(number(0x1d, true, 0x19), 0x11d);
        assert_eq!(number(0xf2, false, 0x15), HANGUL);
        assert_eq!(number(0xf1, false, 0x19), HANJA);
        assert_ne!(number(0x52, true, 0), number(0x52, false, 0));
        assert!(check(&[(CAPS, HANGUL), (CAPS, ALT)]).is_err());
        assert!(check(&[(COPILOT, ALT), (0x15d, 0x152)]).is_ok());
    }
    #[test]
    fn capture_takes_one_physical_key_including_the_copilot_prefix() {
        let mut m = Mapping { capture: Some(Instant::now()), ..Default::default() };
        for k in [WIN, SHIFT, COPILOT] {
            assert_eq!(m.next(k, false, false), Some(vec![]));
        }
        assert_eq!(m.picked.take(), Some(COPILOT));
        assert!(m.capture.is_none());
        for k in [COPILOT, SHIFT, WIN] {
            assert_eq!(m.next(k, true, false), Some(vec![]));
        }
        assert_eq!(m.next(30, false, false), None);
        assert_eq!(m.picked, None);
    }

    #[test]
    fn sent_keys_do_not_chain_or_loop() {
        let mut m = Mapping { pairs: vec![(0x152, 0x138), (0x138, 0x152)], ..Default::default() };
        assert_eq!(m.next(0x152, false, false), Some(vec![(0x138, false)]));
        let sent = KBDLLHOOKSTRUCT {
            scanCode: 0x38,
            flags: LLKHF_EXTENDED | LLKHF_INJECTED,
            dwExtraInfo: OURS,
            ..Default::default()
        };
        assert!(!remap(&sent));
        assert_eq!(m.next(0x152, true, false), Some(vec![(0x138, true)]));
        assert_eq!(m.next(0x152, true, false), None);
    }

    #[test]
    fn repeat_shared_target_and_reset() {
        let mut m = Mapping { pairs: vec![(1, 2), (2, 3), (4, 2)], ..Default::default() };
        assert_eq!(m.next(1, false, false), Some(vec![(2, false)]));
        assert_eq!(m.next(1, false, false), Some(vec![(2, false)]));
        assert_eq!(m.next(4, false, false), Some(vec![]));
        assert_eq!(m.next(1, true, false), Some(vec![]));
        assert_eq!(m.release(), vec![(2, true)]);
        assert_eq!(m.next(4, false, false), Some(vec![]));
        assert_eq!(m.next(4, true, false), Some(vec![]));
        assert!(m.release().is_empty());
    }
    #[test]
    fn changing_the_list_releases_each_modifier_once_and_ignores_repeats_until_up() {
        let mut m = Mapping { pairs: vec![(CAPS, 0x11d), (0x15d, 0x138)], ..Default::default() };
        for k in [CAPS, 0x15d] {
            assert!(m.next(k, false, false).is_some());
        }
        assert_eq!(m.release(), vec![(0x11d, true), (0x138, true)]);
        m.pairs = vec![(CAPS, ALT)];
        assert_eq!(m.next(CAPS, false, false), Some(vec![]));
        assert_eq!(m.next(CAPS, true, false), Some(vec![]));
        assert_eq!(m.next(CAPS, false, false), Some(vec![(ALT, false)]));
        assert_eq!(m.next(CAPS, true, false), Some(vec![(ALT, true)]));
    }
    #[test]
    fn caps_and_copilot_keep_their_shortcuts() {
        let mut m = Mapping { pairs: vec![(CAPS, HANGUL), (COPILOT, ALT)], ..Default::default() };
        assert_eq!(m.next(CAPS, false, true), None);
        assert_eq!(m.next(CAPS, false, false), Some(vec![(HANGUL, false)]));
        assert_eq!(m.next(CAPS, false, true), Some(vec![]));
        assert_eq!(m.next(CAPS, true, true), Some(vec![(HANGUL, true)]));
        assert_eq!(m.next(COPILOT, false, false), Some(vec![(ALT, false), (SHIFT, true), (WIN, true)]));
        assert_eq!(m.next(COPILOT, false, false), Some(vec![]));
        assert_eq!(m.next(COPILOT, true, false), Some(vec![(ALT, true)]));
        for k in [WIN, SHIFT] {
            assert_eq!(m.next(k, true, false), Some(vec![]));
        }
    }
}
