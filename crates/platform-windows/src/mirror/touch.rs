//! A phone that is spoken to directly. Its pictures are drawn as they come, and the mouse and the trackpad are fingers on its
//! glass: two fingers on the trackpad are one there that goes along with them, and leaves when they leave, so that the phone
//! itself goes on as it does after a hand. Two that part or come together are two there.

use super::carry::Heard;
use super::hands::{self, Do, News, Order};
use super::screen::Screen;
use crate::drive::keys::Say;
use ol_core::vault::SecretVault;
use ol_near::live::{live, Copied, Finger, Give, Got};
use ol_near::pair::Keys;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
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
const BEAT: Duration = Duration::from_millis(8);
/// For one notch of a wheel, which comes as two.
const NOTCH: f64 = 48.0;

/// Where the keys lie, and the image of Apple that the phone needs for its screen.
const KEYS: &str = "near";
fn vault() -> impl SecretVault {
    crate::CredentialVault::new("Operating Layer")
}
pub fn keys() -> ol_core::AppResult<Option<Keys>> {
    Ok(vault().get(KEYS)?.and_then(|b| Keys::from_bytes(&b)))
}
pub fn keep(k: &Keys) -> ol_core::AppResult<()> {
    vault().set(KEYS, &k.to_bytes())
}
pub fn image() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("local.operatinglayer.desktop").join("iphone-image")
}

static LINE: Mutex<Option<UnboundedSender<Give>>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
fn give(g: Give) -> bool {
    let line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
    line.as_ref().is_some_and(|l| l.send(g).is_ok())
}
/// Its window was closed: the phone is let go.
pub fn enough() {
    WANTED.store(false, SeqCst);
}

/// Brings the phone each time it is asked for, and draws until it is gone. `shown` hears of the window with its pictures,
/// and of its end.
pub fn pictures(asked: &Receiver<()>, side: u32, shown: impl Fn(Option<isize>), tell: impl Fn(News)) {
    // SAFETY: this thread is ours and ends with its work.
    let _ =
        unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
    while asked.recv().is_ok() {
        WANTED.store(true, SeqCst);
        let mut tries = 0;
        while WANTED.load(SeqCst) && tries < 3 {
            tries += 1;
            let Some(keys) = keys().ok().flatten().filter(Keys::paired) else { break };
            let (to, from) = tokio::sync::mpsc::unbounded_channel();
            *LINE.lock().unwrap_or_else(PoisonError::into_inner) = Some(to);
            let (began, mut screen, mut seen) = (Instant::now(), None::<Screen>, false);
            let end = live(&keys, &image(), from, |got| {
                match got {
                    Got::Open(model) => {
                        eprintln!("phone: open after {} ms", began.elapsed().as_millis());
                        tell(News::Model(model));
                        tell(News::There(true));
                    }
                    Got::Picture(p) => {
                        if screen.is_none() {
                            screen = Screen::new(side).map_err(|e| eprintln!("phone: screen: {e}")).ok();
                        }
                        let Some(s) = screen.as_mut() else { return false };
                        match s.bare(p, began.elapsed().as_secs_f64()) {
                            Ok(n) if n > 0 && !seen => {
                                seen = true;
                                eprintln!("phone: seen after {} ms", began.elapsed().as_millis());
                                shown(Some(s.handle().0 as isize));
                            }
                            Ok(_) => {}
                            Err(e) => eprintln!("phone: picture: {e}"),
                        }
                        s.breathe();
                    }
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
                eprintln!("phone: {e}");
            }
            if seen {
                // It was there, and may come again at once.
                tries = tries.min(1);
            }
        }
        if WANTED.swap(false, SeqCst) {
            tell(News::Reached(false));
        }
        while asked.try_recv().is_ok() {}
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
}
impl Hand {
    fn new(out: impl Fn(Vec<Finger>) + 'static) -> Self {
        Self { size: (390.0, 844.0), on: Vec::new(), out: Box::new(out), pair: Pair::Off, ids: (0, 0) }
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
    /// Where the fingers are on the trackpad now, in millimetres, and where the pointer is. Says whether they are two
    /// that belong to the phone.
    fn pad(&mut self, f: &[(usize, f64, f64)], pointer: Spot) -> bool {
        let [a, b] = f else {
            if !matches!(std::mem::replace(&mut self.pair, Pair::Off), Pair::Off | Pair::Landed(..)) {
                self.lift();
            }
            return false;
        };
        let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let ids = (a.0, b.0);
        let (a, b) = ((a.1, a.2), (b.1, b.2));
        let now = mid(a, b);
        if self.pair == Pair::Off || self.ids != ids {
            self.lift();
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
                if gone > MEANT && parted < PARTED {
                    self.put(&[(0, self.within(pointer))]);
                    self.pair = Pair::Pan(mid(c, d));
                    return self.pad(f, pointer);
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
fn stroke(with: u8, key: u8) {
    give(Give::Keys([with, 0, 0, 0, 0, 0, 0, 0]));
    give(Give::Keys([with, 0, key, 0, 0, 0, 0, 0]));
    std::thread::sleep(Duration::from_millis(30));
    give(Give::Keys([0; 8]));
}
/// What comes from the window becomes what the phone feels.
pub fn run(from: &Receiver<Do>, tell: impl Fn(News)) {
    let mut hand = Hand::new(|all| {
        give(Give::Touch(all));
    });
    let mut pointer = (0.0, 0.0);
    // What the mouse holds down, since when, and until when it stays although it was let go.
    let (mut buttons, mut since, mut until) = (0u8, Instant::now(), None::<Instant>);
    // What the wheel still has to go.
    let (mut wheel, mut rested) = (0.0f64, 0u8);
    let mut held = 0u16;
    loop {
        let wait = match until {
            _ if wheel != 0.0 || rested > 0 => BEAT,
            Some(t) => t.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        let next = match from.recv_timeout(wait) {
            Ok(d) => Some(d),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if until.is_some_and(|t| t <= Instant::now()) || until.is_some() && matches!(next, Some(Do::Pad(..))) {
            until = None;
            hand.lift();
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
        match next {
            None => {}
            Some(Do::Screen(w, h)) => hand.size = (w, h),
            Some(Do::Aim { x, y, buttons: b }) => {
                pointer = (x, y);
                if b != 0 && buttons == 0 {
                    (until, wheel, rested) = (None, 0.0, 0);
                    hand.lift();
                    hand.put(&[(0, hand.within(pointer))]);
                    since = Instant::now();
                } else if b != 0 {
                    hand.put(&[(0, hand.within(pointer))]);
                } else if buttons != 0 {
                    let least = if buttons & 2 != 0 { REST } else { TAP };
                    until = Some(since + least);
                }
                buttons = b;
            }
            Some(Do::Pad(f)) if buttons == 0 => {
                if hand.pad(&f, pointer) {
                    (wheel, rested) = (0.0, 0);
                }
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
            Some(Do::Home) => {
                button(0x0223, true);
                std::thread::sleep(TAP);
                button(0x0223, false);
            }
            Some(Do::Free) => {
                (buttons, wheel, rested, until) = (0, 0.0, 0, None);
                hand.pair = Pair::Off;
                hand.lift();
                give(Give::Keys([0; 8]));
                if std::mem::take(&mut held) != 0 {
                    button(0x0223, false);
                }
            }
            Some(Do::Carry(order)) => carry(order, &tell),
            Some(_) => {}
        }
    }
}
fn carry(order: Order, tell: &impl Fn(News)) {
    match order {
        Order::Paste => {
            let what = match hands::copied_here() {
                Some(super::carry::What::Give(t)) => Some(Copied::Text(t)),
                Some(super::carry::What::Picture(p)) => Some(Copied::Picture(p)),
                _ => None,
            };
            if let Some(what) = what {
                let (done, is) = channel();
                if !give(Give::Put(what, done)) || is.recv_timeout(Duration::from_secs(5)) != Ok(true) {
                    return tell(News::NotCarried);
                }
                hands::same_now();
            }
            stroke(8, 0x19);
        }
        Order::Fetch => {
            let (to, from) = channel();
            give(Give::Take(to));
            let heard = match from.recv_timeout(Duration::from_secs(8)) {
                Ok(Some(Copied::Text(t))) if !t.is_empty() => Heard::Text(t),
                Ok(Some(Copied::Picture(p))) => {
                    let at = hands::downloads().join(format!("아이폰 사진 {}.png", hands::stamp()));
                    // Into the clipboard as a picture; as a file only where that does not work.
                    if crate::clipboard::set_picture(&p).is_some() {
                        hands::same_now();
                        return tell(News::Carried(Heard::Pasted(at)));
                    }
                    if std::fs::write(&at, &p).is_err() {
                        return;
                    }
                    Heard::Pasted(at)
                }
                // Nothing new there.
                _ => return,
            };
            hands::put_here(&heard);
            tell(News::Carried(heard));
        }
        Order::Files(_) | Order::Choose => tell(News::NotCarried),
    }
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
