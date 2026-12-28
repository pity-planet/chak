//! The right button, held. A short press goes to the app under the pointer as always; one that stays opens the ring.
//! To know which it is, the press waits here until it is let go, moved or held for a moment. Only the right button is
//! touched, and only while the function is on. With a hidden pointer, in games, everything passes untouched.

use crate::desktop::modified;
use ol_core::platform::Selected;
use ol_core::{AppError, AppResult};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the ring hears. Places are pixels of the screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Held {
    /// Held long enough at this place.
    Open(f64, f64),
    /// Moved with the button still down.
    Moved(f64, f64),
    /// Let go there.
    Up(f64, f64),
}
pub type Listener = Arc<dyn Fn(Held) + Send + Sync>;

/// So long it has to stay, and so far it may tremble meanwhile.
const LONG: Duration = Duration::from_millis(330);
const STILL: f64 = 9.0;
/// Marks a press that was sent by this app and is meant for the app below.
const OURS: usize = 0x4f4c_5249;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Idle,
    /// Down since then, and nobody knows of it yet. The number tells one press from the next.
    Waits(u64, f64, f64),
    /// It went on to the app.
    Theirs,
    /// The ring is open.
    Ours,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Pass,
    Swallow,
    /// The press that waited goes on now.
    Down,
    /// It was short: the press that waited, and that it was let go.
    Click,
    Tell(Held),
}
#[derive(Debug, Default)]
struct Button {
    phase: Phase,
    count: u64,
}
impl Button {
    fn down(&mut self, x: f64, y: f64, plain: bool) -> Do {
        if !plain {
            self.phase = Phase::Theirs;
            return Do::Pass;
        }
        self.count += 1;
        self.phase = Phase::Waits(self.count, x, y);
        Do::Swallow
    }
    fn moved(&mut self, x: f64, y: f64) -> Do {
        match self.phase {
            Phase::Waits(_, x0, y0) if (x - x0).hypot(y - y0) > STILL => {
                self.phase = Phase::Theirs;
                Do::Down
            }
            Phase::Ours => Do::Tell(Held::Moved(x, y)),
            _ => Do::Pass,
        }
    }
    fn up(&mut self, x: f64, y: f64) -> Do {
        match std::mem::take(&mut self.phase) {
            Phase::Waits(..) => Do::Click,
            Phase::Ours => Do::Tell(Held::Up(x, y)),
            Phase::Idle | Phase::Theirs => Do::Pass,
        }
    }
    /// The time is over for that press.
    fn late(&mut self, count: u64) -> Option<Held> {
        match self.phase {
            Phase::Waits(n, x, y) if n == count => {
                self.phase = Phase::Ours;
                Some(Held::Open(x, y))
            }
            _ => None,
        }
    }
}

struct State {
    button: Arc<Mutex<Button>>,
    listener: Listener,
}
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn send(kinds: &[MOUSE_EVENT_FLAGS]) -> bool {
    let all: Vec<INPUT> = kinds
        .iter()
        .map(|k| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: *k, dwExtraInfo: OURS, ..Default::default() } },
        })
        .collect();
    // SAFETY: a sized list of inputs.
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) as usize == all.len() }
}
/// A press this app answers for: without keys held and with the pointer in sight.
fn plain() -> bool {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: a live output of the size given.
    let seen = unsafe { GetCursorInfo(&mut c) }.is_ok() && c.flags == CURSOR_SHOWING;
    seen && !modified()
}
extern "system" fn on_event(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    let kind = w.0 as u32;
    if code != HC_ACTION as i32 || !matches!(kind, WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEMOVE) {
        return pass();
    }
    // SAFETY: valid for the length of the call, as the system promises for this hook.
    let e = unsafe { *(l.0 as *const MSLLHOOKSTRUCT) };
    if e.dwExtraInfo == OURS {
        return pass();
    }
    let what = STATE.with_borrow(|s| {
        let s = s.as_ref()?;
        let (x, y) = (f64::from(e.pt.x), f64::from(e.pt.y));
        let mut b = s.button.lock().unwrap_or_else(PoisonError::into_inner);
        let what = match kind {
            WM_RBUTTONDOWN => b.down(x, y, plain()),
            WM_RBUTTONUP => b.up(x, y),
            _ => b.moved(x, y),
        };
        let count = b.count;
        drop(b);
        match what {
            Do::Tell(h) => (s.listener)(h),
            Do::Swallow => {
                let (button, tell) = (s.button.clone(), s.listener.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(LONG);
                    let open = button.lock().unwrap_or_else(PoisonError::into_inner).late(count);
                    if let Some(h) = open {
                        tell(h);
                    }
                });
            }
            _ => {}
        }
        Some(what)
    });
    match what {
        Some(Do::Down) => {
            crate::later::run(|| {
                send(&[MOUSEEVENTF_RIGHTDOWN]);
            });
            pass()
        }
        Some(Do::Click) => {
            crate::later::run(|| {
                send(&[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]);
            });
            LRESULT(1)
        }
        Some(Do::Swallow) => LRESULT(1),
        // A pointer that is not told of its way would stand still.
        Some(Do::Tell(Held::Up(..))) => LRESULT(1),
        _ => pass(),
    }
}

/// An ordinary right click at a place, for the menu of the app there.
pub fn click(x: f64, y: f64) -> AppResult<()> {
    // SAFETY: plain numbers.
    let there = unsafe { SetCursorPos(x as i32, y as i32) }.is_ok();
    if there && send(&[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]) {
        return Ok(());
    }
    Err(AppError::internal("메뉴를 열지 못했습니다."))
}

static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
pub fn is_on() -> bool {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|(_, t)| !t.is_finished())
}
pub fn stop() {
    if let Some((id, thread)) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
}
pub fn start(listener: Listener) -> AppResult<()> {
    stop();
    let failed = || AppError::internal("마우스 버튼을 살피지 못했습니다.");
    let (ready, started) = channel();
    let thread = std::thread::Builder::new()
        .name("hold".into())
        .spawn(move || {
            let button = Arc::<Mutex<Button>>::default();
            STATE.set(Some(State { button: button.clone(), listener }));
            // SAFETY: a static function; the hook lives as long as the loop of this thread and is taken away after it.
            unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_event), Some(module.into()), 0);
                let _ = ready.send(hook.is_ok().then(|| GetCurrentThreadId()));
                let Ok(hook) = hook else { return };
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    DispatchMessageW(&m);
                }
                let _ = UnhookWindowsHookEx(hook);
            }
            // A press that still waits belongs to the app below.
            if matches!(button.lock().unwrap_or_else(PoisonError::into_inner).phase, Phase::Waits(..)) {
                send(&[MOUSEEVENTF_RIGHTDOWN]);
            }
        })
        .map_err(|_| failed())?;
    let id = started.recv_timeout(Duration::from_secs(3)).ok().flatten().ok_or_else(failed)?;
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, thread));
    Ok(())
}

/// What lies under the pointer: the file in the Explorer or on the desktop there, with all others that are chosen when it
/// is one of them; in any other app the text that is chosen.
pub fn under(x: f64, y: f64) -> Selected {
    let p = POINT { x: x as i32, y: y as i32 };
    // SAFETY: only asks which window is there.
    let (h, front) = unsafe { (GetAncestor(WindowFromPoint(p), GA_ROOT), GetForegroundWindow()) };
    if crate::selection::explorer(h) || crate::selection::desktop(h) {
        return crate::selection::at(h, p);
    }
    if h != front {
        return Selected::Nothing;
    }
    match crate::selection::read() {
        Ok(Selected::Text(t)) => Selected::Text(t),
        _ => Selected::Nothing,
    }
}

/// Opens the window of Windows that sends files to a device nearby or to an app.
pub fn airdrop(paths: &[PathBuf]) -> AppResult<()> {
    let paths = paths.to_vec();
    crate::share::show(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_short_press_reaches_the_app_whole() {
        let mut b = Button::default();
        assert_eq!([b.down(5.0, 5.0, true), b.moved(7.0, 6.0), b.up(7.0, 6.0)], [Do::Swallow, Do::Pass, Do::Click]);
        // Its time runs out later and means nothing any more, also not for the next press.
        assert_eq!(b.late(1), None);
        b.down(5.0, 5.0, true);
        assert_eq!(b.late(1), None);
    }
    #[test]
    fn a_held_one_is_ours_to_the_end() {
        let mut b = Button::default();
        b.down(50.0, 60.0, true);
        assert_eq!(b.late(1), Some(Held::Open(50.0, 60.0)));
        assert_eq!(b.moved(90.0, 60.0), Do::Tell(Held::Moved(90.0, 60.0)));
        assert_eq!(b.up(120.0, 60.0), Do::Tell(Held::Up(120.0, 60.0)));
        assert_eq!(b.up(120.0, 60.0), Do::Pass);
    }
    #[test]
    fn dragging_and_presses_with_a_key_are_theirs() {
        let mut b = Button::default();
        b.down(0.0, 0.0, true);
        assert_eq!([b.moved(12.0, 0.0), b.moved(19.0, 0.0)], [Do::Down, Do::Pass]);
        assert_eq!((b.late(1), b.up(19.0, 0.0)), (None, Do::Pass));
        assert_eq!([b.down(0.0, 0.0, false), b.moved(1.0, 0.0), b.up(1.0, 0.0)], [Do::Pass; 3]);
    }
}
