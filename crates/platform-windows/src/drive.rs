//! Return from a computer with Ctrl+Alt+period, or from a phone with Ctrl+Alt.
//! While input is forwarded, Windows sees none of it. What is typed is handed on and forgotten.

pub mod far;
pub mod keys;

use crate::iphone::hid::Hid;
use keys::{Held, Key, Say, Whose};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;

/// So long the phone may take until it has the mouse.
const PATIENCE: Duration = Duration::from_secs(12);
/// Nobody has touched anything for so long.
const IDLE: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// From now on the phone has them.
    Began,
    /// They are back, as it was wanted.
    Ended,
    /// The phone went away.
    Lost,
    /// It did not take them.
    Refused,
}
pub enum Out {
    Mouse { buttons: u8, dx: i32, dy: i32, wheel: i32 },
    Say(Say),
    End,
}
/// Another computer, as the app reaches it.
pub trait Far: Send {
    fn there(&self) -> bool;
    fn tell(&self, o: &Out) -> bool;
}
/// Where they go. `Paper` is for a test.
pub enum To {
    /// The chosen one, if there is one.
    Phone(Option<String>),
    Tablet {
        only: String,
        side: u8,
        width: i32,
        height: i32,
        along: u16,
        live: Arc<dyn Fn() -> bool + Send + Sync>,
    },
    Paper,
    Far(Box<dyn Far>, Whose),
}
struct Hands {
    to: Sender<Out>,
    held: Held,
    buttons: u8,
    /// Keys that went down here. The end of any other belongs to Windows, or it would hold it for ever.
    down: HashSet<(u32, bool)>,
    /// The return chord was pressed: it is over as soon as they are let go.
    leaving: bool,
    /// Parts of a point that were too small to be told, and parts of a notch.
    rest: (f64, f64),
    turn: i32,
    by: f64,
    caps: bool,
    whose: Whose,
}
thread_local! { static HANDS: RefCell<Option<Hands>> = const { RefCell::new(None) }; }
static ON: AtomicBool = AtomicBool::new(false);
static TO: Mutex<Option<Sender<Out>>> = Mutex::new(None);

pub fn is_on() -> bool {
    ON.load(SeqCst)
}
pub fn stop() {
    if let Some(to) = TO.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        let _ = to.send(Out::End);
    }
}

impl Hands {
    fn new(to: Sender<Out>, by: f64, caps: bool, whose: Whose) -> Self {
        Hands {
            to,
            held: Held::default(),
            buttons: 0,
            down: HashSet::new(),
            leaving: false,
            rest: (0.0, 0.0),
            turn: 0,
            by,
            caps,
            whose,
        }
    }
    fn key(&mut self, e: &KBDLLHOOKSTRUCT) -> bool {
        let (up, extended) = (e.flags.0 & LLKHF_UP.0 != 0, e.flags.0 & LLKHF_EXTENDED.0 != 0);
        let place = (e.scanCode, extended);
        if up && !self.down.remove(&place) {
            return false;
        }
        if !up {
            self.down.insert(place);
        }
        if self.leaving {
            if self.down.is_empty() {
                let _ = self.to.send(Out::End);
            }
            return true;
        }
        let held = |scan| self.down.contains(&(scan, false)) || self.down.contains(&(scan, true));
        let chord = held(0x1d) && held(0x38);
        // Consume before HID translation. Extended 53 is Delete.
        if self.whose != Whose::Phone
            && chord
            && !up
            && ((!extended && matches!(e.scanCode, 0x34 | 0x53)) || matches!(e.vkCode, 0xbe | 0x6e))
        {
            self.leaving = true;
            return true;
        }
        let Some(key) = keys::at(e.scanCode, extended, e.vkCode as u16, self.caps, self.whose) else { return true };
        for s in self.held.next(key, up) {
            let _ = self.to.send(Out::Say(s));
        }
        if self.whose == Whose::Phone && chord && !matches!(key, Key::Language | Key::Plain(0x90)) {
            self.leaving = true;
        }

        true
    }
    fn mouse(&mut self, what: u32, e: &MSLLHOOKSTRUCT) -> bool {
        let button = match what {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONUP => 4,
            _ => 0,
        };
        let (mut dx, mut dy, mut wheel) = (0, 0, 0);
        match what {
            WM_MOUSEMOVE => {
                let mut at = POINT::default();
                // SAFETY: a live output.
                let _ = unsafe { GetCursorPos(&mut at) };
                let x = f64::from(e.pt.x - at.x) * self.by + self.rest.0;
                let y = f64::from(e.pt.y - at.y) * self.by + self.rest.1;
                (dx, dy) = (x.trunc() as i32, y.trunc() as i32);
                self.rest = (x.fract(), y.fract());
                if (dx, dy) == (0, 0) {
                    return true;
                }
            }
            WM_MOUSEWHEEL => {
                self.turn += i32::from((e.mouseData >> 16) as i16);
                // The phone goes further for one than Windows does for a whole notch. A computer gets it as it is.
                let one = if self.whose == Whose::Phone { 60 } else { 1 };
                wheel = self.turn / one;
                self.turn %= one;
                if wheel == 0 {
                    return true;
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => self.buttons |= button,
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP if self.buttons & button == 0 => return false,
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => self.buttons &= !button,
            _ => return true,
        }
        let _ = self.to.send(Out::Mouse { buttons: self.buttons, dx, dy, wheel });
        true
    }
}
fn with(f: impl FnOnce(&mut Hands) -> bool) -> bool {
    HANDS.with_borrow_mut(|h| h.as_mut().is_some_and(f))
}
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: valid for the length of the call, as the system promises for this hook.
    if code == HC_ACTION as i32 && with(|h| h.key(unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) })) {
        return LRESULT(1);
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, w, l) }
}
unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: as above.
    if code == HC_ACTION as i32 && with(|h| h.mouse(w.0 as u32, unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) })) {
        return LRESULT(1);
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Both hooks on a thread of their own, until the guard goes.
struct Hooks(u32, Option<std::thread::JoinHandle<()>>);
impl Hooks {
    fn new(to: Sender<Out>, by: f64, caps: bool, whose: Whose) -> Option<Self> {
        let (ready, started) = channel();
        let thread = std::thread::spawn(move || {
            let hands = Hands::new(to, by, caps, whose);
            HANDS.set(Some(hands));
            // SAFETY: static functions; the hooks live as long as the loop of this thread and are taken away after it.
            unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0);
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0);
                let fine = keys.is_ok() && mouse.is_ok();
                let _ = ready.send(fine.then(|| GetCurrentThreadId()));
                let mut m = MSG::default();
                while fine && GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    DispatchMessageW(&m);
                }
                for h in [keys, mouse].into_iter().flatten() {
                    let _ = UnhookWindowsHookEx(h);
                }
            }
        });
        let id = started.recv_timeout(Duration::from_secs(3)).ok().flatten()?;
        Some(Self(id, Some(thread)))
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.1.take() {
            let _ = t.join();
        }
    }
}

/// Where the reports go: to the phone, or for a test onto paper.
enum Ear {
    Phone(Hid),
    Paper,
    Far(Box<dyn Far>),
}
impl Ear {
    fn there(&self) -> bool {
        match self {
            Self::Phone(h) => h.heard_by().0 > 0,
            Self::Paper => true,
            Self::Far(f) => f.there(),
        }
    }
    fn tell(&self, o: &Out) -> bool {
        match (self, o) {
            (_, Out::End) => true,
            (Self::Far(f), o) => f.tell(o),
            (Self::Phone(h), Out::Mouse { buttons, dx, dy, wheel }) => h.mouse(*buttons, *dx, *dy, *wheel),
            (Self::Phone(h), Out::Say(Say::Keys(k))) => h.keys(k),
            (Self::Phone(h), Out::Say(Say::Media(m))) => h.media(*m),
            (Self::Paper, Out::Mouse { buttons, dx, dy, wheel }) => {
                eprintln!("phone mouse {buttons} {dx} {dy} {wheel}");
                true
            }
            (Self::Paper, Out::Say(s)) => {
                eprintln!("phone {s:?}");
                true
            }
        }
    }
}

/// `by` is how many points over there one pixel here is worth.
pub fn start(goal: To, by: f64, caps: bool, told: Arc<dyn Fn(Told) + Send + Sync>) -> AppResult<()> {
    if ON.swap(true, SeqCst) {
        return Err(AppError::new(ErrorCode::Conflict, "이미 다른 기기를 조작하고 있습니다."));
    }
    let (to, from) = channel();
    *TO.lock().unwrap_or_else(PoisonError::into_inner) = Some(to.clone());
    std::thread::spawn(move || {
        // SAFETY: this thread is ours and ends with its work.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let end = run(to, &from, goal, by, caps, &told);
        TO.lock().unwrap_or_else(PoisonError::into_inner).take();
        ON.store(false, SeqCst);
        told(end);
    });
    Ok(())
}
fn run(
    to: Sender<Out>,
    from: &Receiver<Out>,
    goal: To,
    by: f64,
    caps: bool,
    told: &Arc<dyn Fn(Told) + Send + Sync>,
) -> Told {
    let mut pad = None;
    let mut _phone = None;
    let (ear, whose) = match goal {
        To::Paper => (Ear::Paper, Whose::Phone),
        To::Far(f, whose) => (Ear::Far(f), whose),
        To::Tablet { only, side, width, height, along, live } => {
            let Ok(Some((device, phone))) = crate::iphone::find(Some(&only)) else { return Told::Refused };
            if device.id != only || !device.model.starts_with("iPad") {
                return Told::Refused;
            }
            let Ok(h) = Hid::new(&only, true) else { return Told::Refused };
            _phone = Some(phone);
            pad = Some((TabletMotion::new(side, width, height, along), live));
            (Ear::Phone(h), Whose::Tablet)
        }
        To::Phone(wanted) => {
            let Ok(Some((device, phone))) = crate::iphone::find(wanted.as_deref()) else { return Told::Refused };
            let Ok(h) = Hid::new(&device.id, true) else { return Told::Refused };
            // Holding the phone keeps the line to it open.
            _phone = Some(phone);
            (Ear::Phone(h), Whose::Phone)
        }
    };
    let began = Instant::now();
    if matches!(ear, Ear::Far(_)) && (!ear.there() || crate::adapter::locked()) {
        return Told::Lost;
    }
    while !matches!(ear, Ear::Far(_)) && !ear.there() {
        if began.elapsed() > PATIENCE {
            return Told::Refused;
        }
        if let Ok(Out::End) = from.recv_timeout(Duration::from_millis(100)) {
            return Told::Ended;
        }
    }
    if pad.is_some() {
        let Ear::Phone(h) = &ear else { return Told::Refused };
        if h.heard_by() != (1, 1) || crate::adapter::locked() || pad.as_ref().is_some_and(|(_, ok)| !ok()) {
            return Told::Refused;
        }
    }
    let Some(hooks) = Hooks::new(to, by, caps, whose) else { return Told::Refused };
    told(Told::Began);
    let mut last = Instant::now();
    let end = 'on: loop {
        if matches!(ear, Ear::Far(_)) && !ear.there() {
            break Told::Lost;
        }
        if pad.as_ref().is_some_and(|(_, live)| !live() || !ear.there() || crate::adapter::locked()) {
            break Told::Lost;
        }
        let mut next = match from.recv_timeout(if matches!(ear, Ear::Far(_)) || pad.is_some() {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(1)
        }) {
            Ok(o) => Some(o),
            Err(RecvTimeoutError::Disconnected) => break Told::Ended,
            Err(RecvTimeoutError::Timeout) => {
                if !ear.there() {
                    break Told::Lost;
                }
                // Behind the lock nobody could take them back.
                if last.elapsed() > IDLE || crate::adapter::locked() {
                    break Told::Ended;
                }
                continue;
            }
        };
        last = Instant::now();
        while let Some(mut now) = next.take() {
            // What has moved while the last one was on its way goes as one.
            if let Out::Mouse { buttons, dx, dy, wheel } = &mut now {
                for o in from.try_iter().take(64) {
                    match o {
                        Out::Mouse { buttons: b, dx: x, dy: y, wheel: w } if b == *buttons => {
                            (*dx, *dy, *wheel) = (*dx + x, *dy + y, *wheel + w);
                        }
                        other => {
                            next = Some(other);
                            break;
                        }
                    }
                }
            }
            if matches!(now, Out::End) {
                break 'on Told::Ended;
            }
            if matches!(ear, Ear::Far(_)) && (!ear.there() || crate::adapter::locked()) {
                break 'on Told::Ended;
            }
            if let Some((motion, live)) = &mut pad {
                if !live() || crate::adapter::locked() {
                    break 'on Told::Ended;
                }
                if let Out::Mouse { buttons, dx, dy, .. } = &now {
                    if motion.back(*buttons, *dx, *dy, began.elapsed()) {
                        break 'on Told::Ended;
                    }
                }
            }
            if !ear.tell(&now) && (pad.is_some() || matches!(ear, Ear::Far(_)) || !ear.there()) {
                break 'on Told::Lost;
            }
        }
    };
    drop(hooks);
    // Nothing stays pressed over there.
    for o in [Out::Say(Say::Keys([0; 8])), Out::Say(Say::Media(0)), Out::Mouse { buttons: 0, dx: 0, dy: 0, wheel: 0 }] {
        ear.tell(&o);
    }
    end
}

struct TabletMotion {
    side: u8,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    first: Option<Duration>,
}
impl TabletMotion {
    fn new(side: u8, width: i32, height: i32, along: u16) -> Self {
        let at = |n: i32| (i64::from(n) * i64::from(along) / 65536) as i32;
        let (x, y) = match side {
            1 => (width, at(height)),
            2 => (at(width), height),
            3 => (0, at(height)),
            _ => (at(width), 0),
        };
        Self { side, x, y, width, height, first: None }
    }
    fn back(&mut self, buttons: u8, dx: i32, dy: i32, now: Duration) -> bool {
        self.x = self.x.saturating_add(dx).clamp(0, self.width);
        self.y = self.y.saturating_add(dy).clamp(0, self.height);
        let out = match self.side {
            1 => self.x == self.width && dx > 0,
            2 => self.y == self.height && dy > 0,
            3 => self.x == 0 && dx < 0,
            4 => self.y == 0 && dy < 0,
            _ => false,
        };
        if !out || buttons != 0 {
            self.first = None;
            return false;
        }
        now.saturating_sub(*self.first.get_or_insert(now)) >= Duration::from_millis(550)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tablet_returns_only_after_pushing_back() {
        for (side, x, y) in [(1, 10, 0), (2, 0, 10), (3, -10, 0), (4, 0, -10)] {
            let mut motion = TabletMotion::new(side, 1200, 800, 32768);
            assert!(!motion.back(1, x, y, Duration::ZERO));
            assert!(!motion.back(0, x, y, Duration::from_millis(600)));
            assert!(motion.back(0, x, y, Duration::from_millis(1200)));
        }
    }
    #[test]
    fn return_chords() {
        for (whose, scan, vk) in [
            (Whose::Windows, 0x53, 0),
            (Whose::Mac, 0x34, 0x15),
            (Whose::Tablet, 0x34, 0xbe),
            (Whose::Windows, 0, 0xbe),
            (Whose::Windows, 0, 0x6e),
            (Whose::Phone, 0, 0),
        ] {
            let (to, from) = channel();
            let mut hands = Hands::new(to, 1., false, whose);
            let mut keys = vec![0x38, 0x1d];
            if whose != Whose::Phone {
                keys.push(scan);
            }
            for &code in &keys {
                assert!(!hands.leaving);
                assert!(hands.key(&KBDLLHOOKSTRUCT {
                    scanCode: code,
                    vkCode: if code == scan { vk } else { 0 },
                    ..Default::default()
                }));
            }
            assert!(hands.leaving);
            assert_eq!(from.try_iter().count(), 2);
            for code in keys {
                assert!(hands.key(&KBDLLHOOKSTRUCT { scanCode: code, flags: LLKHF_UP, ..Default::default() }));
            }
            assert!(hands.down.is_empty());
            assert!(matches!(from.try_recv(), Ok(Out::End)));
        }
    }
    #[test]
    fn local_escape_waits_for_release_even_with_an_unmapped_key() {
        let (to, from) = channel();
        let mut hands = Hands::new(to, 1., false, Whose::Windows);
        let key = |scan, flags| KBDLLHOOKSTRUCT { scanCode: scan, flags, ..Default::default() };
        let plain = KBDLLHOOKSTRUCT::default().flags;
        assert!(!hands.key(&key(0x1d, LLKHF_UP)));
        assert!(hands.key(&key(0x1d, plain)));
        assert!(hands.key(&key(0x38, plain)));
        assert!(!hands.leaving);
        for modifiers in [1, 5] {
            assert!(matches!(from.try_recv(), Ok(Out::Say(Say::Keys([m, 0, 0, 0, 0, 0, 0, 0]))) if m == modifiers));
        }
        assert!(hands.key(&key(0x34, plain)));
        assert!(hands.key(&key(0x34, plain)));
        assert!(hands.leaving);
        assert!(hands.key(&key(0x34, LLKHF_UP)));
        assert!(from.try_recv().is_err());
        assert!(hands.key(&key(0xff, plain)));
        assert!(hands.key(&key(0x38, LLKHF_UP)));
        assert!(hands.key(&key(0x1d, LLKHF_UP)));
        assert!(!from.try_iter().any(|out| matches!(out, Out::End)));
        assert!(hands.key(&key(0xff, LLKHF_UP)));
        assert!(matches!(from.try_recv(), Ok(Out::End)));
    }
}
