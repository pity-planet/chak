//! A phone that is spoken to directly. Its pictures are drawn as they come, and the mouse and the trackpad are fingers on its
//! glass: two fingers on the trackpad are one there that goes along with them, and leaves when they leave, so that the phone
//! itself goes on as it does after a hand. Two that part or come together are two there.

use super::carry::{Heard, Page, What};
use super::hands::{self, Do, News, Order};
use super::screen::Screen;
use crate::drive::keys::Say;
use ol_core::vault::SecretVault;
use ol_near::live::{live, Copied, Finger, Give, Got};
use ol_near::pair::Keys;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

/// Points on the glass for one millimetre on the trackpad: a little more than the hand itself goes.
const GAIN: f64 = 8.5;
/// How far fingers go, in millimetres, before they mean something.
const MEANT: f64 = 0.7;
const PARTED: f64 = 3.0;
/// A tap of the trackpad is over at once; for the phone it lasts at least so long. The other button is a finger that rests.
const TAP: Duration = Duration::from_millis(45);
const REST: Duration = Duration::from_millis(620);
/// So high above the lower edge lies the bar that leads home. What is pulled from there begins at the very edge of the
/// glass, and the phone does what it does after a hand: home, the apps of before, or the next one.
const BAR: f64 = 34.0;
/// The line at the top, as a share of the height: under the clock its left part opens the notices, its right one the
/// controls. The app before stands just below the clock, and in the middle a press leads to the top.
const CLOCK: f64 = 0.037;
const SIGNS: f64 = 0.052;
/// So far a press may go and still be one.
const STAYS: f64 = 8.0;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Home,
    Notices,
    Controls,
}
fn side(p: Spot, size: Spot) -> Option<Side> {
    let (x, y) = (p.0 / size.0, p.1 / size.1);
    if on_bar(p, size) {
        Some(Side::Home)
    } else if x < 0.32 && y < CLOCK {
        Some(Side::Notices)
    } else if x > 0.68 && y < SIGNS {
        Some(Side::Controls)
    } else {
        None
    }
}
pub fn is_edge(p: Spot, size: Spot) -> bool {
    side(p, size).is_some()
}
/// Where a finger lands for a pull that begins here: at the very edge of the glass, if it is near one.
fn from_edge(p: Spot, size: Spot) -> Spot {
    if on_bar(p, size) {
        (p.0, size.1)
    } else if p.1 < size.1 * SIGNS {
        (p.0, 0.0)
    } else {
        p
    }
}
/// Beside the bar the lower edge belongs to the keyboard of the phone.
pub fn on_bar(p: Spot, size: Spot) -> bool {
    let middle = (0.24..0.76).contains(&(p.0 / size.0));
    p.1 > size.1 - if middle { BAR } else { 8.0 }
}
/// So long a finger rests before it has taken something up.
const HOLDS: Duration = Duration::from_millis(480);
const BEAT: Duration = Duration::from_millis(8);
/// For one notch of a wheel, which comes as two.
const NOTCH: f64 = 48.0;

/// Where the keys lie, and the image of Apple that the phone needs for its screen.
const KEYS: &str = "near";
fn vault() -> impl SecretVault {
    crate::CredentialVault::new("Operating Layer")
}
#[path = "phones.rs"]
mod phones;
pub use phones::{choose_phone, keep, keys, known, phones, remember};
pub fn image() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("local.operatinglayer.desktop").join("iphone-image")
}

static LINE: Mutex<Option<UnboundedSender<Give>>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
/// Where the phone is, and the window with its pictures.
static AT: Mutex<Option<IpAddr>> = Mutex::new(None);
static VIDEO: AtomicIsize = AtomicIsize::new(0);
static PULLED: Mutex<Option<PathBuf>> = Mutex::new(None);
/// What came out of the phone last, once.
pub fn pulled() -> Option<PathBuf> {
    PULLED.lock().unwrap_or_else(PoisonError::into_inner).take()
}
/// When the fingers of the trackpad moved something last, and when what the system makes of them did.
static FELT: Mutex<Option<Instant>> = Mutex::new(None);
static ROLLED: Mutex<Option<Instant>> = Mutex::new(None);
fn since(m: &Mutex<Option<Instant>>, ms: u64) -> bool {
    m.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|t| t.elapsed() < Duration::from_millis(ms))
}
fn mark(m: &Mutex<Option<Instant>>) {
    *m.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}
/// Whether the fingers themselves are followed; what comes after them from the system is only its own swing.
pub fn felt() -> bool {
    since(&FELT, 2500)
}
/// Whether that goes on which the system makes of a trackpad. A single step of it may look like one of a wheel.
pub fn rolls() -> bool {
    since(&ROLLED, 250)
}
/// So long fingers may be missing and still be there.
const GAP: Duration = Duration::from_millis(20);
/// So long nothing comes once the fingers are off it.
const LIFT: Duration = Duration::from_millis(60);
const BROWSER: &str = "com.apple.mobilesafari";
fn give(g: Give) -> bool {
    let line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
    line.as_ref().is_some_and(|l| l.send(g).is_ok())
}
pub fn opening() -> bool {
    WANTED.load(SeqCst)
}
/// Its window was closed: the phone is let go.
pub fn enough() {
    WANTED.store(false, SeqCst);
    // Wake the reader even when the phone has stopped sending pictures.
    LINE.lock().unwrap_or_else(PoisonError::into_inner).take();
}

/// Brings the phone each time it is asked for, and draws until it is gone. `shown` hears of the window with its pictures,
/// and of its end.
pub fn pictures(asked: &Receiver<()>, side: u32, shown: impl Fn(Option<isize>), tell: impl Fn(News)) {
    // SAFETY: this thread is ours and ends with its work.
    let _ =
        unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
    // What came through here the last time. Whoever wanted it has it.
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("chak-phone"));
    // What an earlier run could not end, for example because the computer went to sleep.
    settle(1);
    while asked.recv().is_ok() {
        // Coalesce requests before opening. Do not discard a new open during stop/settle.
        while asked.try_recv().is_ok() {}
        WANTED.store(true, SeqCst);
        let mut tries = 0;
        let mut failure = None;
        let selected = keys().ok().flatten().filter(Keys::paired);
        while WANTED.load(SeqCst) && tries < 3 {
            tries += 1;
            let Some(keys) = selected.as_ref() else { break };
            let (to, from) = tokio::sync::mpsc::unbounded_channel();
            {
                let mut line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
                if !WANTED.load(SeqCst) {
                    break;
                }
                *line = Some(to);
            }
            let (began, mut screen, mut seen) = (Instant::now(), None::<Screen>, false);
            failure = None;
            let end = live(keys, &image(), from, |got| {
                match got {
                    Got::Open(model, at, glass) => {
                        if let Some(g) = glass {
                            super::kind::learn(&model, g.pixels, g.by, g.long);
                        }
                        *AT.lock().unwrap_or_else(PoisonError::into_inner) = Some(at);
                        eprintln!("phone: open after {} ms", began.elapsed().as_millis());
                        tell(News::Model(model));
                        tell(News::There(true));
                    }
                    Got::Picture(p, last) => {
                        if screen.is_none() {
                            screen = Screen::new(side).map_err(|e| eprintln!("phone: screen: {e}")).ok();
                        }
                        let Some(s) = screen.as_mut() else {
                            failure = Some(News::VideoFailed);
                            return false;
                        };
                        match s.bare(p, began.elapsed().as_secs_f64(), last && (!seen || super::glass::visible())) {
                            Ok(n) if n > 0 && !seen => {
                                seen = true;
                                eprintln!("phone: seen after {} ms", began.elapsed().as_millis());
                                VIDEO.store(s.handle().0 as isize, SeqCst);
                                shown(Some(s.handle().0 as isize));
                            }
                            Ok(_) => {}
                            Err(e) => {
                                eprintln!("phone: picture: {e}");
                                failure = Some(News::VideoFailed);
                                return false;
                            }
                        }
                        s.breathe();
                    }
                    Got::Fading => tell(News::Fading),
                    Got::Copied(c) => arrived(c),
                    Got::Quiet => {
                        if let Some(s) = screen.as_ref() {
                            s.breathe();
                        }
                    }
                }
                WANTED.load(SeqCst)
            });
            *LINE.lock().unwrap_or_else(PoisonError::into_inner) = None;
            tell(News::There(false));
            shown(None);
            // The window that is looked at goes only after nobody looks any more.
            std::thread::sleep(Duration::from_millis(60));
            drop(screen);
            if let Err(e) = end {
                if matches!(e.as_str(), "locked" | "developer-off" | "not-discovered") {
                    failure = Some(match e.as_str() {
                        "locked" => News::Locked,
                        "developer-off" => News::DeveloperOff,
                        _ => News::NotFound,
                    });
                    break;
                }
                if e == "pair-refused" {
                    failure = Some(News::PairFailed);
                    break;
                }
                if e.starts_with("developer-image:") {
                    failure = Some(News::ImageFailed);
                    break;
                }
                eprintln!("phone: stream interrupted");
            }
            if seen {
                // It was there, and may come again at once.
                tries = tries.min(1);
            }
        }
        if WANTED.swap(false, SeqCst) {
            tell(failure.unwrap_or(News::Reached(false)));
        }
        if let Some(k) = selected {
            ol_near::live::settle(&k, &image(), 3);
        }
    }
}
fn settle(tries: u32) {
    if let Some(keys) = keys().ok().flatten().filter(Keys::paired) {
        ol_near::live::settle(&keys, &image(), tries);
    }
}

type Spot = (f64, f64);
fn mid(a: Spot, b: Spot) -> Spot {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}
fn far(a: Spot, b: Spot) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
/// What two fingers on the trackpad do.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pair {
    Off,
    /// They have landed, and nothing is known yet.
    Landed(Spot, Spot),
    Pan(Spot),
    /// Around where they were on the trackpad and on the glass.
    Zoom(Spot, Spot),
}
/// The fingers on the glass, in points. Each call is one moment for the phone.
struct Hand {
    size: Spot,
    on: Vec<(u8, Spot)>,
    out: Box<dyn Fn(Vec<Finger>)>,
    pair: Pair,
    /// Which two of the trackpad they are.
    ids: (usize, usize),
    /// How many moments they were told in, and how often one of them was missing in between.
    frames: u32,
    gaps: u32,
}
impl Hand {
    fn new(out: impl Fn(Vec<Finger>) + 'static) -> Self {
        Self {
            size: (390.0, 844.0),
            on: Vec::new(),
            out: Box::new(out),
            pair: Pair::Off,
            ids: (0, 0),

            frames: 0,
            gaps: 0,
        }
    }
    fn tell(&self, gone: &[(u8, Spot)]) {
        let one =
            |down: bool| move |&(id, p): &(u8, Spot)| Finger { id, x: p.0 / self.size.0, y: p.1 / self.size.1, down };
        let all: Vec<_> = self.on.iter().map(one(true)).chain(gone.iter().map(one(false))).collect();
        if !all.is_empty() {
            (self.out)(all);
        }
    }
    fn put(&mut self, all: &[(u8, Spot)]) {
        let gone: Vec<_> = self.on.iter().filter(|o| all.iter().all(|a| a.0 != o.0)).copied().collect();
        if gone.is_empty() && self.on == all {
            return;
        }
        self.on = all.to_vec();
        self.tell(&gone);
    }
    fn lift(&mut self) {
        self.put(&[]);
    }
    fn within(&self, p: Spot) -> Spot {
        (p.0.clamp(1.0, self.size.0 - 1.0), p.1.clamp(1.0, self.size.1 - 1.0))
    }
    /// One finger goes on so far. At the end of the glass another one takes over at the other side before it leaves, so
    /// that what it moves does not stop.
    fn go(&mut self, by: Spot) {
        let Some(&(id, at)) = self.on.first() else { return };
        let to = (at.0 + by.0, at.1 + by.1);
        if self.within(to) == to {
            return self.put(&[(id, to)]);
        }
        let (w, h) = self.size;
        let side = by.0.abs() > by.1.abs();
        let next = match (side, if side { by.0 > 0.0 } else { by.1 > 0.0 }) {
            (true, true) => (w * 0.2, at.1),
            (true, false) => (w * 0.8, at.1),
            (false, true) => (at.0, h * 0.25),
            (false, false) => (at.0, h * 0.75),
        };
        let (next, end) = ((1 - id.min(1), self.within(next)), (id, self.within(to)));
        self.put(&[end, next]);
        self.put(&[next]);
    }
    /// The fingers have left the trackpad.
    fn off(&mut self) {
        let was = std::mem::replace(&mut self.pair, Pair::Off);
        if !matches!(was, Pair::Off | Pair::Landed(..)) {
            self.lift();
        }
        if was != Pair::Off {
            let how = match was {
                Pair::Pan(_) => "moved",
                Pair::Zoom(..) => "zoomed",
                _ => "rested",
            };
            hands::note(&format!("two fingers {how}, {} moments, {} gaps", self.frames, self.gaps));
        }
        (self.frames, self.gaps) = (0, 0);
    }
    /// Where the fingers are on the trackpad now, in millimetres, and where the pointer is. Says whether they are two
    /// that belong to the phone.
    fn pad(&mut self, f: &[(usize, f64, f64)], pointer: Spot) -> bool {
        let [a, b] = f else {
            self.off();
            return false;
        };
        self.frames += 1;
        let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let ids = (a.0, b.0);
        let (a, b) = ((a.1, a.2), (b.1, b.2));
        let now = mid(a, b);
        if self.pair == Pair::Off || self.ids != ids {
            if self.pair != Pair::Off {
                self.off();
            }
            (self.pair, self.ids) = (Pair::Landed(a, b), ids);
            return true;
        }
        match self.pair {
            Pair::Landed(c, d) => {
                let (gone, parted) = (far(now, mid(c, d)), (far(a, b) - far(c, d)).abs());
                if parted > PARTED && parted > gone * 1.5 {
                    self.pair = Pair::Zoom(mid(c, d), pointer);
                    return self.pad(f, pointer);
                }
                if gone > MEANT && parted <= gone * 1.5 {
                    // What the system made of the same fingers may have begun already.
                    if self.on.is_empty() {
                        self.put(&[(0, from_edge(self.within(pointer), self.size))]);
                    }
                    self.pair = Pair::Pan(mid(c, d));
                    // Where it begins has to be a moment of its own, above all at an edge.
                    return true;
                }
            }
            Pair::Pan(was) => {
                self.pair = Pair::Pan(now);
                self.go(((now.0 - was.0) * GAIN, (now.1 - was.1) * GAIN));
            }
            Pair::Zoom(was, at) => {
                // Twice as near as they are, so that both find room around the pointer.
                let k = GAIN * 0.55;
                let one = |p: Spot| self.within((at.0 + (p.0 - was.0) * k, at.1 + (p.1 - was.1) * k));
                let both = [(0, one(a)), (1, one(b))];
                self.put(&both);
            }
            Pair::Off => {}
        }
        true
    }
}

fn button(media: u16, down: bool) {
    // The home button of the phone has another number than the key for it.
    give(Give::Button(0x0C, if media == 0x0223 { 0x40 } else { media }, down));
}
fn home() {
    button(0x0223, true);
    std::thread::sleep(TAP);
    button(0x0223, false);
}
/// A finger that goes from here to there, as shares of the glass.
fn swipe(from: Spot, to: Spot) {
    for i in 0..=13 {
        let k = f64::from(i) / 13.0;
        touch(&[(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, true)]);
        std::thread::sleep(Duration::from_millis(11));
    }
    touch(&[(to.0, to.1, false)]);
}
/// What a press at an edge does, and what is open afterwards. The same press again closes it.
fn edge(which: Side, opened: Option<Side>) -> Option<Side> {
    if which == Side::Home {
        home();
        return None;
    }
    if opened.is_some() {
        swipe((0.5, 1.0), (0.5, 0.45));
        if opened == Some(which) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(380));
    }
    let x = if which == Side::Notices { 0.2 } else { 0.9 };
    swipe((x, 0.0), (x, 0.6));
    Some(which)
}
fn stroke(with: u8, key: u8) {
    give(Give::Keys([with, 0, 0, 0, 0, 0, 0, 0]));
    give(Give::Keys([with, 0, key, 0, 0, 0, 0, 0]));
    std::thread::sleep(Duration::from_millis(30));
    give(Give::Keys([0; 8]));
}
/// What comes from the window becomes what the phone feels.
pub fn run(from: &Receiver<Do>, tell: impl Fn(News) + Clone + Send + 'static, here: impl Fn()) {
    let mut hand = Hand::new(|all| {
        give(Give::Touch(all));
    });
    let mut pointer = (0.0, 0.0);
    // What the mouse holds down, since when, and until when it stays although it was let go.
    let (mut buttons, mut since, mut until) = (0u8, Instant::now(), None::<Instant>);
    // What the wheel still has to go.
    let (mut wheel, mut rested) = (0.0f64, 0u8);
    let mut held = 0u16;
    // Until when the fingers may still come back to the trackpad.
    let mut gone: Option<Instant> = None;
    // Three fingers mean something else, and the last two of them nothing.
    let mut three = false;
    // What was pressed at an edge and is still where it was, and which of them that has opened.
    let (mut pressed, mut opened): (Option<(Side, Spot)>, Option<Side>) = (None, None);
    // Whether the finger has rested where it landed, as it does to take something up.
    let (mut landed, mut lifted) = ((0.0, 0.0), false);
    loop {
        let wait = match until.into_iter().chain(gone).min() {
            _ if wheel != 0.0 || rested > 0 => BEAT,
            Some(t) => t.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        let next = match from.recv_timeout(wait) {
            Ok(d) => Some(d),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if until.is_some_and(|t| t <= Instant::now()) {
            until = None;
            hand.lift();
        }
        if gone.is_some_and(|t| t <= Instant::now()) {
            gone = None;
            hand.off();
        }
        if next.is_none() && (wheel != 0.0 || rested > 0) {
            if hand.on.is_empty() {
                hand.put(&[(0, hand.within(pointer))]);
            }
            let step = if wheel.abs() < 2.0 { wheel } else { wheel * 0.22 };
            wheel -= step;
            hand.go((0.0, step));
            // It comes to rest before it leaves: a wheel has no swing.
            rested = if wheel == 0.0 { rested.saturating_sub(1) } else { 6 };
            if rested == 0 {
                hand.lift();
            }
            continue;
        }
        if let Some(Do::Pad(f)) = &next {
            if f.len() > 2 && !three {
                three = true;
                gone = None;
                hand.off();
            }
            three &= !f.is_empty();
        }
        match next {
            None => {}
            Some(Do::Screen(w, h)) => hand.size = (w, h),
            Some(Do::Aim { x, y, buttons: b }) => {
                pointer = (x, y);
                let at_edge = side(pointer, hand.size).filter(|_| b == 1 && buttons == 0);
                if let Some(which) = at_edge {
                    (until, gone, wheel, rested) = (None, None, 0.0, 0);
                    hand.pair = Pair::Off;
                    hand.lift();
                    pressed = Some((which, pointer));
                } else if let Some((which, from)) = pressed {
                    if b == 0 {
                        pressed = None;
                        opened = edge(which, opened);
                    } else if far(from, pointer) > STAYS {
                        // It is pulled: from now on it is a finger like any other, only that it came from the edge.
                        (pressed, opened) = (None, None);
                        (landed, lifted, since) = (from, true, Instant::now());
                        hand.put(&[(0, from_edge(from, hand.size))]);
                        // Two places within one moment are only the last one for the phone.
                        std::thread::sleep(Duration::from_millis(14));
                        hand.put(&[(0, hand.within(pointer))]);
                    }
                } else if b != 0 && buttons == 0 {
                    opened = None;
                    (until, gone, wheel, rested) = (None, None, 0.0, 0);
                    hand.pair = Pair::Off;
                    hand.lift();
                    hand.put(&[(0, hand.within(pointer))]);
                    since = Instant::now();
                    (landed, lifted) = (pointer, false);
                } else if b != 0 {
                    lifted = lifted || far(landed, pointer) > 9.0 && since.elapsed() > HOLDS;
                    let (w, h) = hand.size;
                    let out = !(-36.0..=w + 36.0).contains(&x) || !(-36.0..=h + 36.0).contains(&y);
                    if lifted && far(landed, pointer) > 9.0 && out && b & 1 != 0 {
                        let at = hand.within(pointer);
                        hand.on.clear();
                        pull((at.0 / w, at.1 / h), &tell, &here);
                        while from.try_recv().is_ok() {}
                        (buttons, lifted) = (0, false);
                        continue;
                    }
                    hand.put(&[(0, hand.within(pointer))]);
                } else if buttons != 0 {
                    let least = if buttons & 2 != 0 { REST } else { TAP };
                    until = Some(since + least);
                }
                buttons = b;
            }
            // One moment without them is no end yet: a trackpad may leave one out.
            Some(Do::Pad(f)) if buttons == 0 && f.len() != 2 => {
                if hand.pair != Pair::Off && gone.is_none() {
                    gone = Some(Instant::now() + GAP);
                }
            }
            Some(Do::Pad(f)) if buttons == 0 && !three => {
                if gone.take().is_some() {
                    hand.gaps += 1;
                }
                if hand.pad(&f, pointer) {
                    (wheel, rested) = (0.0, 0);
                    if !matches!(hand.pair, Pair::Landed(..)) {
                        until = None;
                        mark(&FELT);
                    }
                }
            }
            Some(Do::Pan(x, y)) if buttons == 0 && matches!(hand.pair, Pair::Off | Pair::Landed(..)) => {
                mark(&ROLLED);
                (wheel, rested) = (0.0, 0);
                if hand.on.is_empty() {
                    hand.put(&[(0, hand.within(pointer))]);
                }
                hand.go((x, y));
                until = Some(Instant::now() + LIFT);
            }
            Some(Do::Wheel(n)) if buttons == 0 => (wheel, rested) = (wheel + f64::from(n) * NOTCH, 6),
            Some(Do::Say(Say::Keys(k))) => {
                give(Give::Keys(k));
            }
            Some(Do::Say(Say::Media(m))) => {
                if held != 0 {
                    button(held, false);
                }
                if m != 0 {
                    button(m, true);
                }
                held = m;
            }
            Some(Do::Home) => home(),
            Some(Do::Free) => {
                (buttons, wheel, rested, until, pressed) = (0, 0.0, 0, None, None);
                hand.pair = Pair::Off;
                hand.lift();
                give(Give::Keys([0; 8]));
                if std::mem::take(&mut held) != 0 {
                    button(0x0223, false);
                }
            }
            Some(Do::Carry(order)) => carry(order, hand.size, &tell),
            Some(_) => {}
        }
    }
}
/// Something was copied on the phone: it is copied here as well.
fn arrived(c: Copied) {
    let heard = match c {
        Copied::Text(t) => Heard::Text(t),
        Copied::Thing(kind, b) => {
            if kind == "public.png" && crate::clipboard::set_picture(&b).is_some() {
                hands::same_now();
                return;
            }
            // Anything else as a file, which every app here can take.
            let folder = std::env::temp_dir().join("chak-phone");
            let end = ol_near::live::ending(&kind).unwrap_or("bin");
            let at = folder.join(format!("아이폰 {}.{end}", hands::stamp()));
            if std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&at, &b)).is_err() {
                return;
            }
            let _ = crate::clipboard::set_files(std::slice::from_ref(&at));
            hands::same_now();
            return;
        }
    };
    hands::put_here(&heard);
}
fn put(what: Copied) -> bool {
    let (done, is) = channel();
    give(Give::Put(what, done)) && is.recv_timeout(Duration::from_secs(20)) == Ok(true)
}
fn carry(order: Order, size: Spot, tell: &(impl Fn(News) + Clone + Send + 'static)) {
    match order {
        Order::Paste => {
            let what = match hands::copied_here() {
                Some(What::Give(t)) => Some(Copied::Text(t)),
                Some(What::Picture(p)) => Some(Copied::Thing("public.png".into(), p)),
                Some(What::Files(f)) => return carry(Order::Files(f), size, tell),
                _ => None,
            };
            if let Some(what) = what {
                if !put(what) {
                    return tell(News::NotCarried);
                }
                hands::same_now();
            }
            stroke(8, 0x19);
        }
        Order::Fetch => {
            let (to, from) = channel();
            give(Give::Take(to));
            if let Ok(Some(c)) = from.recv_timeout(Duration::from_secs(8)) {
                arrived(c);
            }
        }
        Order::Files(all) => {
            // One picture goes to where the person is writing. Everything else goes to the files of the phone.
            let one = all.first().filter(|_| all.len() == 1).and_then(|p| {
                let end = p.extension()?.to_string_lossy().to_lowercase();
                let kind = match end.as_str() {
                    "png" => "public.png",
                    "jpg" | "jpeg" => "public.jpeg",
                    "gif" => "com.compuserve.gif",
                    "heic" => "public.heic",
                    _ => return None,
                };
                let small = std::fs::metadata(p).is_ok_and(|m| m.len() < 24 << 20);
                Some(Copied::Thing(kind.into(), std::fs::read(p).ok().filter(|_| small)?))
            });
            if let Some(one) = one {
                if put(one) {
                    stroke(8, 0x19);
                    return tell(News::Carried(Heard::Copied));
                }
            }
            if !files(all, size, tell) {
                tell(News::NotCarried);
            }
        }
        Order::Choose => {
            if let Some(page) = page(What::Choose, hands::downloads()) {
                // The person goes on there. What comes is told as it comes.
                let tell = tell.clone();
                std::thread::spawn(move || {
                    while let Ok(h) = page.heard.recv_timeout(Duration::from_secs(900)) {
                        if h == Heard::Done {
                            break;
                        }
                        tell(News::Carried(h));
                    }
                });
            } else {
                tell(News::NotCarried);
            }
        }
    }
}
/// A page of ours in the browser of the phone, once it is there.
fn page(what: What, into: PathBuf) -> Option<Page> {
    let at = (*AT.lock().unwrap_or_else(PoisonError::into_inner))?;
    let page = Page::new(what, at, into).map_err(|e| eprintln!("phone: page: {:?}", e.kind())).ok()?;
    let began = Instant::now();
    give(Give::Open(BROWSER.into(), Some(format!("http://{}", page.address()))));
    let there = page.heard.recv_timeout(Duration::from_secs(9)) == Ok(Heard::Ready);
    hands::note(&format!("the page opened: {there} after {} ms", began.elapsed().as_millis()));
    there.then_some(page)
}
fn touch(all: &[(f64, f64, bool)]) {
    let one = |(i, f): (usize, &(f64, f64, bool))| Finger { id: i as u8, x: f.0, y: f.1, down: f.2 };
    give(Give::Touch(all.iter().enumerate().map(one).collect()));
}
/// The finger that is on the glass goes there.
fn glide(from: Spot, to: Spot) {
    for i in 1..=12 {
        let k = f64::from(i) / 12.0;
        touch(&[(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, true)]);
        std::thread::sleep(Duration::from_millis(14));
    }
}
fn tap(x: f64, y: f64) {
    touch(&[(x, y, true)]);
    std::thread::sleep(TAP);
    touch(&[(x, y, false)]);
}
type Seen = Option<super::Look>;
fn seen() -> Seen {
    super::look(windows::Win32::Foundation::HWND(VIDEO.load(SeqCst) as _))
}
/// Whether both show about the same. Only the middle counts: beside the picture there is nothing.
fn same(a: &Seen, b: &Seen) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    if (a.wide, a.tall) != (b.wide, b.tall) {
        return false;
    }
    let (mut n, mut other) = (0, 0);
    for y in (a.tall / 5..a.tall * 4 / 5).step_by(9) {
        for x in (a.wide * 2 / 5..a.wide * 3 / 5).step_by(9) {
            let at = ((y * a.wide + x) * 4) as usize;
            n += 1;
            other += i32::from((0..3).any(|c| a.px[at + c].abs_diff(b.px[at + c]) > 28));
        }
    }
    other * 8 < n
}
/// Closes our page and goes to what the person had before it.
fn back(was: &Seen) {
    stroke(8, 0x1A);
    std::thread::sleep(Duration::from_millis(500));
    let now = seen();
    if same(was, &now) {
        // It was the browser itself.
        return;
    }
    // The way back that the phone shows at its upper left corner.
    tap(0.075, 0.044);
    std::thread::sleep(Duration::from_millis(700));
    if same(&now, &seen()) {
        // There is none: it was the home screen.
        home();
    }
}
/// Under a name that is free. Says which.
pub fn into_downloads(p: &std::path::Path) -> Option<String> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    let (stem, end) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let folder = hands::downloads();
    let mut all = (1..1000).map(|n| if n == 1 { name.clone() } else { format!("{stem} ({n}){end}") });
    let free = all.find(|n| !folder.join(n).exists())?;
    // Perhaps on another disk.
    let to = folder.join(&free);
    std::fs::rename(p, &to).or_else(|_| std::fs::copy(p, &to).map(|_| ())).ok()?;
    Some(free)
}
/// Files go over with their names, to where the phone keeps what it has loaded.
fn files(all: Vec<PathBuf>, size: Spot, tell: &(impl Fn(News) + Clone + Send + 'static)) -> bool {
    let many = all.len();
    let was = seen();
    let Some(page) = page(What::Files(all), hands::downloads()) else { return false };
    std::thread::sleep(Duration::from_millis(150));
    for n in 0..many {
        tap(0.5, 0.42);
        // The phone asks for each whether it is to come. Where that is not found the person answers.
        let Some((x, y)) = hands::yes(VIDEO.load(SeqCst), size) else { break };
        tap(x / size.0, y / size.1);
        std::thread::sleep(Duration::from_millis(if n + 1 < many { 900 } else { 300 }));
    }
    let tell = tell.clone();
    let gone = move |time| (0..many).take_while(|_| page.heard.recv_timeout(time) == Ok(Heard::Gone)).count() == many;
    // Small ones are there at once. The phone gets the others while the person goes on.
    std::thread::spawn(move || {
        tell(if gone(Duration::from_secs(1800)) { News::Carried(Heard::Gone) } else { News::NotCarried });
    });
    std::thread::sleep(Duration::from_millis(500));
    back(&was);
    true
}
/// A finger holds something and has left the glass: it lets it go over a page of ours, which sends it here.
fn pull(from: Spot, tell: &impl Fn(News), here: &impl Fn()) {
    let was = seen();
    // A finger that rests gets a menu first. What it holds comes along only once it is well beside that menu, and at the
    // right side or above there is always room.
    let (side, top) = ((0.985, from.1), (0.5, 0.035));
    glide(from, side);
    std::thread::sleep(Duration::from_millis(120));
    glide(side, top);
    std::thread::sleep(Duration::from_millis(160));
    let folder = std::env::temp_dir().join("chak-phone").join(hands::stamp().to_string());
    let page = std::fs::create_dir_all(&folder).ok().and_then(|()| page(What::Drop, folder));
    let Some(page) = page else {
        touch(&[(top.0, top.1, false)]);
        return tell(News::NotCarried);
    };
    std::thread::sleep(Duration::from_millis(350));
    glide(top, (0.5, 0.5));
    std::thread::sleep(Duration::from_millis(250));
    touch(&[(0.5, 0.5, false)]);
    let (mut time, mut all) = (Duration::from_secs(6), Vec::new());
    while let Ok(h) = page.heard.recv_timeout(time) {
        time = Duration::from_secs(600);
        match h {
            Heard::Done => break,
            Heard::File(p) => all.push(p),
            Heard::Text(t) => {
                hands::put_here(&Heard::Text(t.clone()));
                tell(News::Carried(Heard::Text(t)));
            }
            _ => {}
        }
    }
    // SAFETY: only reads the state of the button.
    let holds = unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
    };
    match &all[..] {
        [one] if holds => {
            *PULLED.lock().unwrap_or_else(PoisonError::into_inner) = Some(one.clone());
            here();
        }
        _ => {
            for n in all.iter().filter_map(|p| into_downloads(p)) {
                tell(News::Carried(Heard::File(n.into())));
            }
        }
    }
    back(&was);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Told = Rc<RefCell<Vec<Vec<Finger>>>>;
    fn hand() -> (Hand, Told) {
        let told: Told = Rc::default();
        let t = told.clone();
        (Hand::new(move |f| t.borrow_mut().push(f)), told)
    }
    fn two(x: f64, y: f64, apart: f64) -> [(usize, f64, f64); 2] {
        [(3, x - apart / 2.0, y), (4, x + apart / 2.0, y)]
    }
    #[test]
    fn two_fingers_are_one_on_the_glass_and_leave_with_it() {
        let (mut h, told) = hand();
        for i in 0..6 {
            assert!(h.pad(&two(50.0, 60.0 - f64::from(i) * 2.0, 20.0), (195.0, 600.0)));
        }
        // It began at the pointer and went up as far as the hand.
        assert_eq!(told.borrow()[0], [Finger { id: 0, x: 0.5, y: 600.0 / 844.0, down: true }]);
        let last = told.borrow().last().unwrap()[0];
        assert!((last.y * 844.0 - (600.0 - 10.0 * GAIN)).abs() < 0.01 && last.down);
        // One of them has left: so has the finger there, at the same place.
        assert!(!h.pad(&[(4, 60.0, 50.0)], (195.0, 600.0)));
        let end = told.borrow().last().unwrap().clone();
        assert_eq!((end.len(), end[0].down, end[0].y), (1, false, last.y));
        // Landing alone is nothing.
        let n = told.borrow().len();
        h.pad(&two(50.0, 60.0, 20.0), (1.0, 1.0));
        h.pad(&[], (1.0, 1.0));
        assert_eq!(told.borrow().len(), n);
    }
    #[test]
    fn at_the_end_another_finger_takes_over_before_it_leaves() {
        let (mut h, told) = hand();
        h.put(&[(0, (100.0, 20.0))]);
        h.go((0.0, -40.0));
        let t = told.borrow();
        let both = &t[1];
        assert!(both.len() == 2 && both.iter().all(|f| f.down) && both[1].id == 1);
        assert_eq!(t[2].iter().map(|f| (f.id, f.down)).collect::<Vec<_>>(), [(1, true), (0, false)]);
    }
    #[test]
    fn what_is_pulled_from_an_edge_begins_there() {
        let (mut h, told) = hand();
        for i in 0..8 {
            h.pad(&two(50.0, 60.0 - f64::from(i), 20.0), (195.0, 832.0));
        }
        assert_eq!(told.borrow()[0], [Finger { id: 0, x: 0.5, y: 1.0, down: true }]);
        let size = (390.0, 844.0);
        assert_eq!(side((40.0, 24.0), size), Some(Side::Notices));
        assert_eq!(side((350.0, 26.0), size), Some(Side::Controls));
        // The way back to the app before, the middle, and what an app has at its top.
        assert_eq!([(29.0, 37.0), (195.0, 20.0), (350.0, 60.0), (30.0, 830.0)].map(|p| side(p, size)), [None; 4]);
        assert_eq!(side((195.0, 822.0), size), Some(Side::Home));
        assert_eq!(from_edge((300.0, 20.0), size), (300.0, 0.0));
    }
    #[test]
    fn fingers_that_part_are_two() {
        let (mut h, told) = hand();
        for i in 0..6 {
            h.pad(&two(50.0, 40.0, 15.0 + f64::from(i) * 3.0), (195.0, 400.0));
        }
        let last = told.borrow().last().unwrap().clone();
        assert!(last.len() == 2 && last.iter().all(|f| f.down));
        assert!((last[0].x + last[1].x - 1.0).abs() < 1e-6 && last[1].x > last[0].x);
    }
}
