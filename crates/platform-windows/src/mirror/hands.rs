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
    /// Its screen is here, or is gone. A phone with a keyboard hides its own, so it only has this one meanwhile.
    On(bool),
}
/// How often the phone is told of a movement.
const BEAT: Duration = Duration::from_millis(8);
/// How far the pointer goes for one, by how much is told at once. A phone makes large movements larger; how quickly they
/// follow each other changes nothing. Found on an iPhone 14 with the speed it comes with, along the diagonal.
const GAIN: [(f64, f64); 10] = [
    (0.0, 0.90),
    (2.0, 0.90),
    (3.0, 1.10),
    (4.0, 1.18),
    (6.0, 1.29),
    (8.0, 1.37),
    (10.0, 1.39),
    (14.0, 1.40),
    (20.0, 1.59),
    (40.0, 2.14),
];
/// The most that is told at once.
const MOST: f64 = 24.0;
fn gain(x: f64, y: f64) -> f64 {
    let m = x.hypot(y) / std::f64::consts::SQRT_2;
    let at = GAIN.iter().position(|g| g.0 >= m).unwrap_or(GAIN.len() - 1).max(1);
    let ((a, low), (b, high)) = (GAIN[at - 1], GAIN[at]);
    low + (high - low) * ((m - a) / (b - a)).clamp(0.0, 1.0)
}

/// Where the pointer of the phone is by all that is known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    at: Option<(f64, f64)>,
    pub screen: (f64, f64),
}
impl Way {
    pub fn new(screen: (f64, f64)) -> Self {
        Self { at: None, screen }
    }
    /// It is not known any more.
    pub fn lose(&mut self) {
        self.at = None;
    }
    /// The next report on the way there. Nothing once it is there.
    pub fn next(&mut self, to: (f64, f64)) -> Option<(i32, i32)> {
        let Some(at) = self.at else {
            // Further than any screen is large: it stops at the corner.
            self.at = Some((0.0, 0.0));
            return Some((-4000, -4000));
        };
        let to = (to.0.clamp(0.0, self.screen.0 - 1.0), to.1.clamp(0.0, self.screen.1 - 1.0));
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        // The largest that does not go past it.
        let far = dx.hypot(dy);
        let (mut low, mut high) = (0.0, MOST * std::f64::consts::SQRT_2);
        for _ in 0..12 {
            let m = (low + high) / 2.0;
            if m * gain(m, 0.0) > far {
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
        let g = gain(x, y);
        let edge = |v: f64, most: f64| v.clamp(0.0, most - 1.0);
        self.at = Some((edge(at.0 + x * g, self.screen.0), edge(at.1 + y * g, self.screen.1)));
        Some((x as i32, y as i32))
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
    fn new(device: Option<&str>) -> Option<Self> {
        #[cfg(feature = "probe")]
        if std::env::var_os("OL_PHONE_STAND_IN").is_some() {
            return Some(Self::Paper);
        }
        let (d, line) = crate::iphone::find(device).ok()??;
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
pub fn run(from: &Receiver<Do>, device: Option<&str>, screen: (f64, f64), there: impl Fn(bool)) {
    // SAFETY: this thread is ours and ends with its work.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let (mut line, mut wanted) = (None, false);
    let mut told = Some(false);
    let mut tried = Instant::now();
    let mut way = Way::new(screen);
    let mut buttons = 0u8;
    let mut waiting: Option<Do> = None;
    loop {
        let heard = line.as_ref().is_some_and(Line::there);
        if told != Some(heard) {
            told = Some(heard);
            way.lose();
            there(heard);
        }
        if wanted && !heard && tried.elapsed() > Duration::from_secs(12) {
            // The phone was away, or its Bluetooth was off.
            drop(line.take());
            line = Line::new(device);
            tried = Instant::now();
        }
        let next = match waiting.take() {
            Some(d) => Some(d),
            None => match from.recv_timeout(Duration::from_millis(match (wanted, heard) {
                (false, _) => 3_600_000,
                (_, true) => 1000,
                _ => 300,
            })) {
                Ok(d) => Some(d),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        if let Some(Do::On(on)) = next {
            wanted = on;
            line = if on { Line::new(device) } else { None };
            tried = Instant::now();
            continue;
        }
        if let Some(Do::Screen(w, h)) = next {
            way.lose();
            way.screen = (w, h);
            continue;
        }
        let (Some(what), Some(hid)) = (next, line.as_ref().filter(|_| heard)) else { continue };
        match what {
            Do::Enter => way.lose(),
            Do::Screen(..) | Do::On(_) => {}
            Do::Aim { x, y, buttons: b } => {
                let mut to = (x, y);
                // All the way there first: a press belongs to its place.
                while let Some((dx, dy)) = way.next(to) {
                    let at = Instant::now();
                    hid.mouse(buttons, dx, dy, 0);
                    std::thread::sleep(BEAT.saturating_sub(at.elapsed()));
                    // Only the last of several places counts, as long as nothing else has happened.
                    while waiting.is_none() {
                        match from.try_recv() {
                            Ok(Do::Aim { x, y, buttons: n }) if n == b => to = (x, y),
                            Ok(other) => waiting = Some(other),
                            Err(_) => break,
                        }
                    }
                }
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
        for to in [(100.0, 300.0), (389.0, 5.0), (12.0, 840.0), (3.0, 2.0)] {
            let mut w = Way::new((390.0, 844.0));
            assert_eq!(w.next(to), Some((-4000, -4000)));
            let (mut at, mut n) = ((0.0, 0.0), 0);
            while let Some((x, y)) = w.next(to) {
                let g = gain(f64::from(x), f64::from(y));
                at = (at.0 + f64::from(x) * g, at.1 + f64::from(y) * g);
                n += 1;
                assert!(n < 60, "{to:?} takes too long");
            }
            assert!((at.0 - to.0).abs() < 2.0 && (at.1 - to.1).abs() < 2.0, "{to:?} became {at:?}");
        }
        // Beyond the screen it stays at its edge.
        let mut w = Way::new((390.0, 844.0));
        while w.next((9999.0, -5.0)).is_some() {}
        assert!(w.at.is_some_and(|p| (p.0 - 389.0).abs() < 1.0 && p.1 < 1.0));
    }
}
