//! What is done in the window of the phone, told to the phone. A phone only takes how far a mouse has moved, not where it
//! is. So the pointer is sent into the upper left corner when it comes in, and led from there to where it is here.

use crate::drive::keys::Say;
use crate::iphone::hid::Hid;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Where the pointer is on the screen of the phone, in its points, and what is pressed.
    Aim {
        x: f64,
        y: f64,
        buttons: u8,
    },
    /// It has come in from outside.
    Enter,
    Wheel(i32),
    Say(Say),
    /// How large it is, which changes when it is turned.
    Screen(f64, f64),
    /// Nothing is held any more.
    Free,
    /// Its screen is here, in this window of the receiver, or is gone. A phone with a keyboard hides its own, so it only
    /// has this one meanwhile.
    On(Option<isize>),
    /// To find the way to the mirroring on this phone, while it can be seen; and to go that way.
    Learn,
    Reach(Reach),
}
pub enum News {
    /// Whether the phone has taken the mouse.
    There(bool),
    Model(String),
    /// How far its pointer goes, for how far that of others does. Everybody can set that at the phone.
    Pace(f64),
    /// Where the button for the mirroring is and how high our name stands in its list; nothing where it was not found.
    Learnt(Option<Reach>),
}
/// The way to the mirroring on one phone, in its points: the button in the control centre, and the line with our name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub button: (f64, f64),
    pub row: f64,
}
/// Presses for the person what begins the mirroring. Siri and the shortcuts have no word for it.
struct Walk<'a> {
    hid: &'a Line,
    way: &'a mut Way,
}
impl Walk<'_> {
    fn go(&mut self, to: (f64, f64), buttons: u8) {
        let mut rested = true;
        loop {
            let known = self.way.known();
            let Some((dx, dy)) = self.way.next(to, rested) else { break };
            rested = !known;
            self.hid.mouse(buttons, dx, dy, 0);
            std::thread::sleep(if known { BEAT } else { ARRIVE });
        }
    }
    fn press(&mut self, at: (f64, f64)) {
        self.go(at, 0);
        std::thread::sleep(Duration::from_millis(260));
        self.hid.mouse(1, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(70));
        self.hid.mouse(0, 0, 0, 0);
    }
    fn key(&self, media: u16) {
        self.hid.say(&Say::Media(media));
        std::thread::sleep(Duration::from_millis(80));
        self.hid.say(&Say::Media(0));
    }
    /// From the home screen into the list of the mirroring.
    fn list(&mut self, button: (f64, f64)) {
        let (w, h) = self.way.screen;
        self.key(HOME);
        std::thread::sleep(Duration::from_millis(900));
        self.way.lose();
        self.go((w - 18.0, 17.0), 0);
        std::thread::sleep(Duration::from_millis(200));
        self.hid.mouse(1, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(60));
        self.go((w - 18.0, h * 0.5), 1);
        self.hid.mouse(0, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(1100));
        self.way.lose();
        self.press(button);
        std::thread::sleep(Duration::from_millis(1400));
    }
}
const HOME: u16 = 0x0223;
/// Where the button stands as long as nobody has moved it, as shares of the screen.
const BUTTON: (f64, f64) = (0.385, 0.406);
/// Our name in the picture: how high it stands, in points of the phone.
fn our_line(video: isize, screen: (f64, f64)) -> Option<f64> {
    let l = super::look(windows::Win32::Foundation::HWND(video as _))?;
    let r = super::glass::part(f64::from(l.wide), f64::from(l.tall), screen.0 / screen.1);
    let k = f64::from(r.right - r.left) / screen.0;
    let all = crate::media::lines(&l.px, l.wide, l.tall).ok()?;
    all.into_iter().find(|t| t.0.to_lowercase().contains("wildchak")).map(|t| (t.2 - f64::from(r.top)) / k)
}
/// How often the phone is told of a movement.
const BEAT: Duration = Duration::from_millis(8);
/// What follows the way into the corner too closely is lost in it.
const ARRIVE: Duration = Duration::from_millis(45);
/// So long the phone keeps its pointer where it was left. Later somebody may have touched the phone itself.
const KEEPS: Duration = Duration::from_secs(6);
/// How far the pointer goes for one, by how much is told at once, whichever way it goes. A phone makes large movements
/// larger; how quickly they follow each other changes nothing. Found on an iPhone 14 with the speed it comes with.
const GAIN: [(f64, f64); 9] = [
    (0.0, 0.84),
    (2.0, 0.84),
    (4.0, 0.99),
    (6.0, 1.10),
    (10.0, 1.22),
    (14.0, 1.28),
    (20.0, 1.30),
    (28.0, 1.38),
    (40.0, 1.68),
];
/// The most that is told at once.
const MOST: f64 = 30.0;
/// The first after a rest goes further by itself once.
const REST: Duration = Duration::from_millis(90);
/// The pointer is a disc that always is seen whole: its middle stays so far from every edge.
const DISC: (f64, f64) = (15.0, 16.0);
fn gain(m: f64) -> f64 {
    let at = GAIN.iter().position(|g| g.0 >= m).unwrap_or(GAIN.len() - 1).max(1);
    let ((a, low), (b, high)) = (GAIN[at - 1], GAIN[at]);
    low + (high - low) * ((m - a) / (b - a)).clamp(0.0, 1.0)
}

/// Where the pointer of the phone is by all that is known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    at: Option<(f64, f64)>,
    pub screen: (f64, f64),
    /// How far it goes on this phone for how far the table says.
    pub pace: f64,
    /// Where it was known to be last.
    sure: Option<(f64, f64)>,
    /// How far the last long ways went for how far they were to go.
    shares: [f64; 3],
}
impl Way {
    pub fn new(screen: (f64, f64), pace: f64) -> Self {
        Self {
            at: None,
            screen,
            pace: if pace.is_finite() { pace.clamp(0.3, 4.0) } else { 1.0 },
            sure: None,
            shares: [0.0; 3],
        }
    }
    /// It has been seen there. Three long ways in a row that were too far or too short by the same share are no chance:
    /// that is how this phone is set. Says whether that has changed.
    fn seen(&mut self, real: (f64, f64)) -> bool {
        let mut learnt = false;
        if let (Some(from), Some(at)) = (self.sure, self.at) {
            let far = |p: (f64, f64)| (p.0 - from.0).hypot(p.1 - from.1);
            // At an edge it stops, whatever it was told.
            let free = |v: f64, most: f64| (30.0..most - 30.0).contains(&v);
            if far(at) > 110.0 && free(real.0, self.screen.0) && free(real.1, self.screen.1) {
                self.shares.rotate_left(1);
                self.shares[2] = far(real) / far(at);
                let mean = self.shares.iter().sum::<f64>() / 3.0;
                if self.shares.iter().all(|s| (s / mean - 1.0).abs() < 0.05) && (mean - 1.0).abs() > 0.04 {
                    self.pace = (self.pace * mean).clamp(0.3, 4.0);
                    self.shares = [0.0; 3];
                    learnt = true;
                }
            }
        }
        (self.at, self.sure) = (Some(real), Some(real));
        learnt
    }
    /// It is not known any more.
    pub fn lose(&mut self) {
        (self.at, self.sure) = (None, None);
    }
    fn known(&self) -> bool {
        self.at.is_some()
    }
    /// Where it can be, next to where it should be.
    fn within(&self, p: (f64, f64)) -> (f64, f64) {
        (p.0.clamp(DISC.0, self.screen.0 - DISC.0), p.1.clamp(DISC.1, self.screen.1 - DISC.1))
    }
    /// The next report on the way there, after a rest or in the middle of a movement. Nothing once it is there.
    pub fn next(&mut self, to: (f64, f64), rested: bool) -> Option<(i32, i32)> {
        let Some(at) = self.at else {
            // Further than any screen is large: it stops at the corner.
            (self.at, self.sure) = (Some(DISC), Some(DISC));
            return Some((-4000, -4000));
        };
        let to = self.within(to);
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        let by = |m: f64| (gain(m) + f64::from(u8::from(rested))) * self.pace;
        // The largest that does not go past it.
        let far = dx.hypot(dy);
        let (mut low, mut high) = (0.0, MOST);
        for _ in 0..12 {
            let m = (low + high) / 2.0;
            if m * by(m) > far {
                high = m;
            } else {
                low = m;
            }
        }
        let k = low / far.max(1e-9);
        let (x, y) = ((dx * k).round(), (dy * k).round());
        if (x, y) == (0.0, 0.0) {
            return None;
        }
        let g = by(x.hypot(y));
        self.at = Some(self.within((at.0 + x * g, at.1 + y * g)));
        Some((x as i32, y as i32))
    }
}

/// Looks where the pointer really is once it has come to rest, and what of the picture is the phone.
struct Eye {
    video: isize,
    /// As it was at the last rest, and where the pointer was then.
    before: Option<super::Look>,
    was: Option<(f64, f64)>,
}
/// The picture is a moment behind.
const LOOK: Duration = Duration::from_millis(230);
impl Eye {
    /// Where it is, if something of its size has moved to near there.
    fn look(&mut self, near: (f64, f64), screen: (f64, f64)) -> Option<(f64, f64)> {
        let now = super::look(windows::Win32::Foundation::HWND(self.video as _))?;
        let old = self.before.take();
        let r = super::glass::part(f64::from(now.wide), f64::from(now.tall), screen.0 / screen.1);
        let k = f64::from(r.right - r.left) / screen.0;
        let at = |p: (f64, f64)| (f64::from(r.left) + p.0 * k, f64::from(r.top) + p.1 * k);
        let found = old.and_then(|old| {
            let (x, y) = at(near);
            let reach = 120.0 * k;
            let part = super::find::Part {
                left: (x - reach) as i32,
                top: (y - reach) as i32,
                right: (x + reach) as i32,
                bottom: (y + reach) as i32,
            };
            let all = super::find::spots(super::find::differs(&old, &now, &part), 18.0 * k..=32.0 * k);
            // It has gone from one place and come to another; the one it has gone from is known.
            let all = all.into_iter().map(|p| ((p.0 - f64::from(r.left)) / k, (p.1 - f64::from(r.top)) / k));
            let was = self.was;
            let new: Vec<_> = all.filter(|p| was.is_none_or(|w| (w.0 - p.0).hypot(w.1 - p.1) > 16.0)).collect();
            let [one] = new[..] else { return None };
            Some(one)
        });
        self.was = Some(found.unwrap_or(near));
        self.before = Some(now);
        found
    }
}

/// The phone, or for a test paper: a phone that is made up never moves the real one.
enum Line {
    /// With what holds the line open.
    Phone(Hid, #[allow(dead_code)] windows::Devices::Bluetooth::BluetoothLEDevice),
    #[cfg(feature = "probe")]
    Paper,
}
impl Line {
    fn new(device: Option<&str>, tell: &impl Fn(News)) -> Option<Self> {
        #[cfg(feature = "probe")]
        if std::env::var_os("OL_PHONE_STAND_IN").is_some() {
            return Some(Self::Paper);
        }
        let (d, line) = crate::iphone::find(device).ok()??;
        if !d.model.is_empty() {
            tell(News::Model(d.model.clone()));
        }
        Some(Self::Phone(Hid::new(&d.id, true).ok()?, line))
    }
    fn there(&self) -> bool {
        match self {
            Self::Phone(h, _) => h.heard_by().0 > 0,
            #[cfg(feature = "probe")]
            Self::Paper => true,
        }
    }
    fn mouse(&self, buttons: u8, dx: i32, dy: i32, wheel: i32) {
        match self {
            Self::Phone(h, _) => drop(h.mouse(buttons, dx, dy, wheel)),
            #[cfg(feature = "probe")]
            Self::Paper => eprintln!("mouse {buttons} {dx} {dy} {wheel}"),
        }
    }
    fn say(&self, s: &Say) {
        match (self, s) {
            (Self::Phone(h, _), Say::Keys(k)) => drop(h.keys(k)),
            (Self::Phone(h, _), Say::Media(m)) => drop(h.media(*m)),
            #[cfg(feature = "probe")]
            (Self::Paper, s) => eprintln!("{s:?}"),
        }
    }
}
/// Until nobody can say anything any more. `there` hears whether the phone has taken the mouse.
pub fn run(from: &Receiver<Do>, device: Option<&str>, pace: f64, tell: impl Fn(News)) {
    // SAFETY: this thread is ours and ends with its work.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let (mut line, mut wanted) = (None, false);
    let mut told = Some(false);
    let mut tried = Instant::now();
    let mut way = Way::new(super::kind::now().points, pace);
    let mut buttons = 0u8;
    // When the pointer was moved last.
    let mut left = Instant::now();
    let mut eye: Option<Eye> = None;
    // Where it is to be, and how often that was made sure of since.
    let (mut goal, mut sure) = ((0.0, 0.0), 2);
    let mut waiting: Option<Do> = None;
    loop {
        let heard = line.as_ref().is_some_and(Line::there);
        if told != Some(heard) {
            told = Some(heard);
            way.lose();
            tell(News::There(heard));
        }
        if wanted && !heard && tried.elapsed() > Duration::from_secs(12) {
            // The phone was away, or its Bluetooth was off.
            drop(line.take());
            line = Line::new(device, &tell);
            tried = Instant::now();
        }
        let next = match waiting.take() {
            Some(d) => Some(d),
            None => match from.recv_timeout(match (wanted, heard) {
                (false, _) => Duration::from_secs(3600),
                (_, true) if sure < 2 && buttons == 0 => LOOK,
                (_, true) => Duration::from_secs(1),
                _ => Duration::from_millis(300),
            }) {
                Ok(d) => Some(d),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        if let Some(Do::On(on)) = next {
            wanted = on.is_some();
            eye = on.map(|video| Eye { video, before: None, was: None });
            line = if wanted { Line::new(device, &tell) } else { None };
            tried = Instant::now();
            continue;
        }
        if let Some(Do::Screen(w, h)) = next {
            way.lose();
            way.screen = (w, h);
            continue;
        }
        if let Some(Do::Learn) = next {
            if let (Some(hid), Some(eye)) = (line.as_ref().filter(|_| heard), eye.as_ref()) {
                let mut walk = Walk { hid, way: &mut way };
                let button = (walk.way.screen.0 * BUTTON.0, walk.way.screen.1 * BUTTON.1);
                walk.list(button);
                // Longer than the picture is behind.
                std::thread::sleep(Duration::from_millis(600));
                let row = our_line(eye.video, walk.way.screen);
                walk.key(HOME);
                way.lose();
                tell(News::Learnt(row.map(|row| Reach { button, row })));
            } else {
                tell(News::Learnt(None));
            }
            continue;
        }
        if let Some(Do::Reach(r)) = next {
            // The phone has no mouse of ours while nothing is seen of it: for this way only.
            let own = if line.is_none() { Line::new(device, &tell) } else { None };
            if let Some(hid) = line.as_ref().or(own.as_ref()) {
                let began = Instant::now();
                while !hid.there() && began.elapsed() < Duration::from_secs(8) {
                    std::thread::sleep(Duration::from_millis(60));
                }
                if hid.there() {
                    std::thread::sleep(Duration::from_millis(400));
                    let mut walk = Walk { hid, way: &mut way };
                    walk.list(r.button);
                    walk.press((walk.way.screen.0 * 0.5, r.row));
                    std::thread::sleep(Duration::from_millis(1200));
                    walk.key(HOME);
                }
                way.lose();
            }
            continue;
        }
        let next = match (next, eye.as_mut().filter(|_| sure < 2 && buttons == 0 && heard)) {
            (None, Some(eye)) => {
                sure += 1;
                let Some(at) = way.at else { continue };
                let Some(real) = eye.look(at, way.screen) else { continue };
                if way.seen(real) {
                    tell(News::Pace(way.pace));
                }
                if (real.0 - at.0).hypot(real.1 - at.1) < 2.5 {
                    continue;
                }
                // A small way that is not looked at again by itself.
                Some(Do::Aim { x: goal.0, y: goal.1, buttons })
            }
            (next, _) => {
                if matches!(next, Some(Do::Aim { .. })) {
                    sure = 0;
                }
                next
            }
        };
        let (Some(what), Some(hid)) = (next, line.as_ref().filter(|_| heard)) else { continue };
        match what {
            Do::Enter if left.elapsed() > KEEPS => way.lose(),
            Do::Enter => {}
            Do::Screen(..) | Do::On(_) | Do::Learn | Do::Reach(_) => {}
            Do::Aim { x, y, buttons: b } => {
                let mut to = (x, y);
                let mut rested = left.elapsed() > REST;
                // All the way there first: a press belongs to its place.
                loop {
                    let way_was_known = way.known();
                    let wait = if way_was_known { BEAT } else { ARRIVE };
                    let Some((dx, dy)) = way.next(to, rested) else { break };
                    rested = !way_was_known;
                    let at = Instant::now();
                    hid.mouse(buttons, dx, dy, 0);
                    std::thread::sleep(wait.saturating_sub(at.elapsed()));
                    // Only the last of several places counts, as long as nothing else has happened.
                    while waiting.is_none() {
                        match from.try_recv() {
                            Ok(Do::Aim { x, y, buttons: n }) if n == b => to = (x, y),
                            Ok(other) => waiting = Some(other),
                            Err(_) => break,
                        }
                    }
                }
                (left, goal) = (Instant::now(), to);
                if b != buttons {
                    buttons = b;
                    hid.mouse(b, 0, 0, 0);
                }
            }
            Do::Wheel(n) => hid.mouse(buttons, 0, 0, n),
            Do::Say(s) => hid.say(&s),
            Do::Free => {
                buttons = 0;
                hid.mouse(0, 0, 0, 0);
                hid.say(&Say::Keys([0; 8]));
                hid.say(&Say::Media(0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_from_the_corner_to_its_place() {
        for to in [(100.0, 300.0), (370.0, 25.0), (22.0, 820.0), (17.0, 19.0)] {
            let mut w = Way::new((390.0, 844.0), 1.0);
            assert_eq!(w.next(to, true), Some((-4000, -4000)));
            let (mut at, mut n) = (DISC, 0);
            while let Some((x, y)) = w.next(to, n == 0) {
                let g = gain(f64::from(x).hypot(f64::from(y))) + if n == 0 { 1.0 } else { 0.0 };
                at = (at.0 + f64::from(x) * g, at.1 + f64::from(y) * g);
                n += 1;
                assert!(n < 60, "{to:?} takes too long");
            }
            assert!((at.0 - to.0).abs() < 2.0 && (at.1 - to.1).abs() < 2.0, "{to:?} became {at:?}");
        }
        // Beyond the screen it stays at its edge.
        let mut w = Way::new((390.0, 844.0), 1.0);
        while w.next((9999.0, -5.0), false).is_some() {}
        assert!(w.at.is_some_and(|p| (p.0 - 375.0).abs() < 1.0 && (p.1 - 16.0).abs() < 1.0));
    }
    #[test]
    fn it_learns_how_far_the_pointer_of_this_phone_goes() {
        // One whose pointer was set to go half as far again.
        let mut w = Way::new((390.0, 844.0), 1.0);
        let mut real = DISC;
        w.next((195.0, 420.0), true);
        for to in [(150.0, 300.0), (230.0, 440.0), (140.0, 330.0), (240.0, 460.0)].repeat(3) {
            let mut first = true;
            while let Some((x, y)) = w.next(to, first) {
                let g = (gain(f64::from(x).hypot(f64::from(y))) + f64::from(u8::from(first))) * 1.5;
                real = w.within((real.0 + f64::from(x) * g, real.1 + f64::from(y) * g));
                first = false;
            }
            w.seen(real);
        }
        assert!((w.pace - 1.5).abs() < 0.12, "{}", w.pace);
    }
}
