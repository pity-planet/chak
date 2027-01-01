//! What is done in the window of the phone, told to the phone. A phone only takes how far a mouse has moved, not where it
//! is. So the pointer is sent into the upper left corner when it comes in, and led from there to where it is here.

use super::carry::{Heard, Page, What};
use crate::drive::keys::Say;
use crate::iphone::hid::Hid;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::{
    BluetoothLEDevice, BluetoothLEPreferredConnectionParameters, BluetoothLEPreferredConnectionParametersRequest,
};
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
    /// Something goes over to the phone or comes from it.
    Carry(Order),
    /// To its home screen.
    Home,
    /// The mouse and the keyboard are for this one from now on.
    Device(String),
    /// Two fingers on the trackpad: as one finger on the glass, so far in points of the phone.
    Pan(f64, f64),
    /// All fingers on the trackpad, each with a number and its place in millimetres. Only for a phone that takes fingers.
    Pad(Vec<(usize, f64, f64)>),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// What is copied here is put into the phone and pasted there, if the phone does not have it yet.
    Paste,
    /// What was copied there comes here.
    Fetch,
    Files(Vec<std::path::PathBuf>),
    Choose,
}
#[derive(Debug)]
pub enum News {
    Fading,
    /// Whether the phone has taken the mouse.
    There(bool),
    Model(String),
    /// How far its pointer goes, for how far that of others does. Everybody can set that at the phone.
    Pace(f64),
    /// Where the button for the mirroring is and how high our name stands in its list; nothing where it was not found.
    Learnt(Option<Reach>),
    /// Whether the phone came after that way was gone.
    Reached(bool),
    VideoFailed,
    ImageFailed,
    Locked,
    DeveloperOff,
    NotFound,
    PairFailed,
    Carried(Heard),
    /// It did not go: the phone did not open the page, or nothing was copied.
    NotCarried,
}
/// The way to the mirroring on one phone, in its points: the button in the control centre, and the line with our name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub button: (f64, f64),
    pub row: (f64, f64),
    /// Where it was in the network.
    pub at: std::net::IpAddr,
    /// How it lay then: a tablet has its button somewhere else when it is turned.
    pub screen: (f64, f64),
}
impl Reach {
    /// The same on a device that has been turned. The control centre hangs in the upper right corner either way.
    fn turned(self) -> Self {
        let screen = (self.screen.1, self.screen.0);
        let over = screen.0 - self.screen.0;
        Self { button: (self.button.0 + over, self.button.1), row: (self.row.0 + over, self.row.1), screen, ..self }
    }
}
impl std::fmt::Display for Reach {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (b, r, s) = (self.button, self.row, self.screen);
        write!(f, "{:.1} {:.1} {:.1} {:.1} {} {} {}", b.0, b.1, r.0, r.1, self.at, s.0, s.1)
    }
}
impl std::str::FromStr for Reach {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let [x, y, rx, ry, at, w, h] = match s.split(' ').collect::<Vec<_>>()[..] {
            // As it was written first.
            [x, y, row, at] => [x, y, "156", row, at, "390", "844"],
            [x, y, rx, ry, at, w, h] => [x, y, rx, ry, at, w, h],
            _ => return Err(()),
        };
        let n = |t: &str| t.parse::<f64>().ok().filter(|n| (0.0..5000.0).contains(n)).ok_or(());
        let (button, row, screen) = ((n(x)?, n(y)?), (n(rx)?, n(ry)?), (n(w)?, n(h)?));
        Ok(Self { button, row, at: at.parse().map_err(|_| ())?, screen })
    }
}
/// Presses for the person what begins the mirroring. Siri and the shortcuts have no word for it.
struct Walk<'a> {
    hid: &'a Line,
    way: &'a mut Way,
    /// How the phone was before it was led somewhere else.
    before: Option<super::Look>,
}
impl Walk<'_> {
    fn go(&mut self, to: (f64, f64), buttons: u8) {
        let mut rested = true;
        loop {
            let known = self.way.known();
            let Some((dx, dy)) = self.way.next(to, rested) else { break };
            rested = !known;
            self.hid.mouse(buttons, dx, dy, 0);
            std::thread::sleep(if known { BEAT } else { SETTLE });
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
    /// To the home screen, by the way a finger goes: up from the lower edge. It presses nothing, and it closes the
    /// control centre and what is open in it, which the key does not. Only phones with a real button need the key.
    fn home(&mut self, times: u8) {
        let (w, h) = self.way.screen;
        self.way.lose();
        for _ in 0..times {
            self.flick();
            std::thread::sleep(Duration::from_millis(620));
        }
        // The control centre does not come over what is still on its way.
        std::thread::sleep(Duration::from_millis(450));
        if w / h > 0.5 {
            // Short and wide: a phone with a real button, which knows no such way of a finger.
            self.key(HOME);
            std::thread::sleep(Duration::from_millis(700));
        }
    }
    /// Up from the lower edge, and let go while it still moves. One that has come to rest first asks for the open apps.
    fn flick(&mut self) {
        let (w, h) = self.way.screen;
        self.go((w * 0.5, h), 0);
        // Against the very edge, wherever it is taken to be: a little higher the way belongs to the app.
        for _ in 0..3 {
            self.hid.mouse(0, 0, 60, 0);
            std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(100));
        self.hid.mouse(1, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(30));
        for n in 0..12 {
            // Faster and faster, one report for every time the two speak.
            self.hid.mouse(1, 0, -(14 + n * 2), 0);
            std::thread::sleep(Duration::from_millis(15));
        }
        self.hid.mouse(0, 0, -40, 0);
        self.way.lose();
    }
    /// Whether the control centre is open, or the list in it, which lies over the button.
    fn covered(&self, video: isize) -> bool {
        button_seen(video, self.way.screen).is_some() || our_line(video, self.way.screen).is_some()
    }
    /// Shuts the control centre, once it can be seen that it is open. A press beside everything does that; without it
    /// the same press could mean something to the app below.
    fn shut(&mut self) {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(v) = video().filter(|v| self.covered(*v)) {
                // The list first, and then all of it.
                for _ in 0..4 {
                    self.way.lose();
                    self.press((self.way.screen.0 * 0.5, 52.0));
                    std::thread::sleep(Duration::from_millis(650));
                    if !self.covered(v) {
                        break;
                    }
                }
                note("the control centre is shut");
                return;
            }
        }
        note("the control centre was not seen");
    }
    /// To the home screen, as soon as the hand asks for it. Looked at, since a way of a finger may be lost.
    fn leave(&mut self) {
        let Some(v) = video() else { return self.home(2) };
        if self.covered(v) {
            for _ in 0..2 {
                self.way.lose();
                self.press((self.way.screen.0 * 0.5, 52.0));
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        for n in 0..3 {
            let Some(old) = Self::see(v) else { return };
            self.flick();
            for _ in 0..7 {
                std::thread::sleep(Duration::from_millis(80));
                if Self::see(v).is_some_and(|now| self.other(&old, &now) > 0.25) {
                    note(&format!("home, {n}"));
                    return;
                }
            }
        }
        note("home: nothing has changed");
    }
    /// Opens the control centre.
    fn open(&mut self, from_home: bool) {
        let (w, h) = self.way.screen;
        if from_home {
            self.home(2);
        }
        self.way.lose();
        self.go((w - 18.0, 17.0), 0);
        std::thread::sleep(Duration::from_millis(200));
        self.hid.mouse(1, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(60));
        self.go((w - 18.0, h * 0.5), 1);
        self.hid.mouse(0, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(1100));
        self.way.lose();
    }
    /// Finds the button and our name while the phone can be seen, whatever the person has put where.
    fn learn(&mut self, video: isize) -> Option<Reach> {
        self.open(true);
        // The pointer may lie on it, and the picture is behind.
        std::thread::sleep(Duration::from_millis(500));
        let button = button_seen(video, self.way.screen)?;
        self.press(button);
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(500));
            if let Some(row) = our_line(video, self.way.screen) {
                return Some(Reach { button, row, at: super::ask::shown()?, screen: self.way.screen });
            }
        }
        None
    }
    fn stroke(&self, with: u8, key: u8) {
        // As a hand does: the command first, then the key with it, and long enough. What goes down and up at once may
        // arrive as nothing.
        if with != 0 {
            self.hid.say(&Say::Keys([with, 0, 0, 0, 0, 0, 0, 0]));
            std::thread::sleep(Duration::from_millis(30));
        }
        self.hid.say(&Say::Keys([with, 0, key, 0, 0, 0, 0, 0]));
        std::thread::sleep(Duration::from_millis(45));
        self.hid.say(&Say::Keys([0; 8]));
        std::thread::sleep(Duration::from_millis(28));
    }
    fn see(video: isize) -> Option<super::Look> {
        super::look(windows::Win32::Foundation::HWND(video as _))
    }
    /// How much of the phone is another picture now.
    fn other(&self, a: &super::Look, b: &super::Look) -> f64 {
        let r = super::glass::part(f64::from(a.wide), f64::from(a.tall), self.way.screen.0 / self.way.screen.1);
        let all = super::find::Part { left: 0, top: 0, right: a.wide, bottom: a.tall };
        super::find::differs(a, b, &all).len() as f64
            / (f64::from(r.right - r.left) * f64::from(r.bottom - r.top) / 64.0)
    }
    /// Waits until nothing moves any more: a phone hears nothing while it goes from one thing to another.
    fn still(&self, video: isize) -> Option<super::Look> {
        let mut old = Self::see(video)?;
        for _ in 0..22 {
            std::thread::sleep(Duration::from_millis(130));
            let Some(now) = Self::see(video) else { continue };
            let still = self.other(&old, &now) < 0.02;
            old = now;
            if still {
                break;
            }
        }
        Some(old)
    }
    /// Does something and waits until so much of the screen has changed by it and is still again. Once more if nothing
    /// came of it.
    fn turns(&mut self, video: isize, much: f64, what: impl Fn(&mut Self)) -> bool {
        for _ in 0..2 {
            let Some(old) = self.still(video) else { return false };
            what(self);
            for _ in 0..14 {
                std::thread::sleep(Duration::from_millis(100));
                if Self::see(video).is_some_and(|now| self.other(&old, &now) > much) {
                    self.still(video);
                    return true;
                }
            }
        }
        false
    }
    /// A finger that goes from one place to another, shares of the screen, as fast as fingers do.
    fn drag(&mut self, from: (f64, f64), to: (f64, f64), steps: u8) {
        let (w, h) = self.way.screen;
        self.go((w * from.0, h * from.1), 0);
        std::thread::sleep(Duration::from_millis(120));
        self.hid.mouse(1, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(50));
        for n in 1..=steps {
            let k = f64::from(n) / f64::from(steps);
            self.go((w * (from.0 + (to.0 - from.0) * k), h * (from.1 + (to.1 - from.1) * k)), 1);
        }
        self.hid.mouse(0, 0, 0, 0);
    }
    /// The address the browser shows of the search it came with, at its upper or its lower end.
    fn address(&self, video: isize) -> Option<(f64, f64)> {
        let l = Self::see(video)?;
        let (w, h) = self.way.screen;
        let r = super::glass::part(f64::from(l.wide), f64::from(l.tall), w / h);
        let k = f64::from(r.right - r.left) / w;
        let all = crate::media::words(&l.px, l.wide, l.tall).ok()?;
        let all = all.into_iter().map(|t| (t.0, (t.1 - f64::from(r.left)) / k, (t.2 - f64::from(r.top)) / k));
        let mut all = all.filter(|t| t.2 > h * 0.78 || t.2 < h * 0.13);
        let name = |t: &str| {
            let t = t.trim_matches(|c: char| !c.is_alphanumeric());
            t.starts_with("0.0") || t.rsplit_once('.').is_some_and(|(a, b)| a.len() > 2 && (2..=3).contains(&b.len()))
        };
        all.find(|t| name(&t.0)).map(|t| (t.1, t.2))
    }
    /// To the home screen and into its search. Says whether that came.
    fn search(&mut self, video: isize) -> bool {
        self.before = self.still(video);
        for n in 0..3 {
            self.flick();
            std::thread::sleep(Duration::from_millis(450));
            let Some(old) = self.still(video) else { return false };
            // Down over the middle: that is the way into it on every phone.
            self.drag((0.5, 0.36), (0.5, 0.62), 10);
            for _ in 0..9 {
                std::thread::sleep(Duration::from_millis(90));
                if Self::see(video).is_some_and(|now| self.other(&old, &now) > 0.3) {
                    self.still(video);
                    return true;
                }
            }
            note(&format!("the search did not come, {n}"));
        }
        false
    }
    /// Digits and their signs, which are the same keys in every language.
    fn digits(&self, text: &str) {
        for c in text.chars() {
            let (with, key) = match c {
                '0' => (0, 0x27),
                '1'..='9' => (0, 0x1E + (c as u8 - b'1')),
                '.' => (0, 0x37),
                '/' => (0, 0x38),
                _ => (2, 0x33),
            };
            // Where one writes the phone hears every key, however short.
            self.hid.say(&Say::Keys([with, 0, key, 0, 0, 0, 0, 0]));
            std::thread::sleep(Duration::from_millis(20));
            self.hid.say(&Say::Keys([0; 8]));
            std::thread::sleep(Duration::from_millis(14));
        }
    }
    /// Opens a page of this computer on the phone: the browser by the search every phone has, and then its address. What
    /// the person had open there is one way back.
    fn visit(&mut self, video: isize, page: &Page) -> bool {
        // The search only comes over the home screen. Anywhere else the letters would go into what the person writes
        // there, so none is sent before the whole screen has changed.
        let began = Instant::now();
        let came = self.search(video);
        if !came {
            note("the search did not come");
            return false;
        }
        note(&format!("the search came after {} ms", began.elapsed().as_millis()));
        // What the search knows nothing of it offers to look for with the browser, and so that opens. It is an address of
        // nobody, in digits: letters may come out as those of another language, and what is put together of them then
        // swallows the keys that follow.
        self.digits("0.0.0.0");
        std::thread::sleep(Duration::from_millis(700));
        if !self.turns(video, 0.3, |me| me.stroke(0, 0x28)) {
            note("the browser did not open");
            return false;
        }
        note(&format!("the browser came after {} ms", began.elapsed().as_millis()));
        // Into the address. By a press, as the phone hears its commands by key only now and then.
        let Some(at) = (0..12).find_map(|_| {
            std::thread::sleep(Duration::from_millis(200));
            self.address(video)
        }) else {
            note("the address was not found");
            return false;
        };
        self.way.lose();
        if !self.turns(video, 0.15, |me| me.press(at)) {
            note("the address did not open");
            return false;
        }
        self.digits(&page.address());
        std::thread::sleep(Duration::from_millis(120));
        self.stroke(0, 0x28);
        page.heard.recv_timeout(Duration::from_secs(6)) == Ok(Heard::Ready)
    }
    /// The word that takes a file, in the question the browser of the phone asks: it stands alone in the last line.
    fn yes(&self, video: isize) -> Option<(f64, f64)> {
        yes(video, self.way.screen)
    }
    /// What the browser had before comes back, and then the app that was there before it.
    fn back(&mut self, video: isize) {
        self.way.lose();
        for _ in 0..2 {
            self.drag((0.0, 0.45), (0.75, 0.45), 9);
            std::thread::sleep(Duration::from_millis(650));
        }
        let now = self.still(video);
        // It was the browser itself.
        if self.before.as_ref().zip(now).is_some_and(|(a, b)| self.other(a, &b) < 0.15) {
            return;
        }
        self.drag((0.2, 1.0), (0.85, 1.0), 9);
        std::thread::sleep(Duration::from_millis(700));
    }
    /// Takes something over to the phone, or from there. What came is told as it comes. A page the person has to do with
    /// stays open and is given back.
    fn carry(&mut self, video: isize, what: What) -> Option<(Page, Option<Heard>)> {
        let page = super::ask::shown().and_then(|ip| Page::new(what.clone(), ip, downloads()).ok())?;
        let began = Instant::now();
        // Each step looks whether the one before it has come, so beginning anew does no harm.
        let was = self.still(video);
        let there = self.visit(video, &page) || self.visit(video, &page);
        self.before = was;
        note(&format!("the page opened: {there} after {} ms", began.elapsed().as_millis()));
        if !there {
            return None;
        }
        let (w, h) = self.way.screen;
        self.way.lose();
        let next = |time| page.heard.recv_timeout(Duration::from_millis(time));
        if what != What::Choose {
            std::thread::sleep(Duration::from_millis(120));
            self.press((w * 0.5, h * 0.42));
        }
        let got = match what {
            What::Give(_) | What::Picture(_) => Some(next(4000).ok().filter(|h| *h == Heard::Copied)?),
            What::Take => {
                next(3000).ok().filter(|h| *h == Heard::Focus)?;
                std::thread::sleep(Duration::from_millis(150));
                self.stroke(8, 0x19);
                Some(next(8000).ok()?)
            }
            What::Files(all) => {
                for n in 0..all.len() {
                    if n > 0 {
                        self.press((w * 0.5, h * 0.42));
                    }
                    // The phone asks for each whether it is to come. Where that is not found the person answers.
                    let Some(yes) = self.yes(video) else { break };
                    self.press(yes);
                    std::thread::sleep(Duration::from_millis(900));
                }
                // Small ones are there at once. The phone gets the others while the person goes on.
                let gone = (0..all.len()).take_while(|_| next(1500) == Ok(Heard::Gone)).count();
                (gone == all.len()).then_some(Heard::Gone)
            }
            What::Choose | What::Drop => None,
        };
        Some((page, got))
    }
    /// The way there without seeing anything. The phone tells by its question that the list is open; without that
    /// nothing more is pressed. The list may stand somewhat higher or lower than it did.
    fn reach(&mut self, r: Reach) -> bool {
        let shown = || super::ask::shown().is_some();
        if shown() {
            return true;
        }
        let Ok(ears) = super::ask::Ears::new() else { return false };
        // A key lights the screen, and the phone may know its person then; the way of the finger leads on from there.
        self.hid.say(&Say::Keys([0, 0, 0x29, 0, 0, 0, 0, 0]));
        std::thread::sleep(Duration::from_millis(60));
        self.hid.say(&Say::Keys([0; 8]));
        std::thread::sleep(Duration::from_millis(900));
        for (n, off) in [0.0, 0.0, 26.0].into_iter().enumerate() {
            // A tablet may have been turned since.
            let r = if n == 1 && r.screen.0 > 600.0 { r.turned() } else { r };
            self.way.screen = r.screen;
            // It comes over everything. Only when it did not, the way begins at the home screen.
            self.open(n > 0);
            ears.forget();
            self.press(r.button);
            if ears.wait(r.at, Duration::from_millis(1800)).is_none() {
                note(&format!("try {n}: the list did not open"));
                continue;
            }
            std::thread::sleep(Duration::from_millis(800));
            self.press((r.row.0, r.row.1 + off));
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(6) {
                std::thread::sleep(Duration::from_millis(200));
                if shown() {
                    // It asks for a moment who is there; only one that stays shows itself.
                    std::thread::sleep(Duration::from_millis(900));
                    if shown() {
                        note(&format!("try {n}: it came"));
                        self.shut();
                        return true;
                    }
                }
            }
            note(&format!("try {n}: pressed, and nothing came"));
        }
        self.home(1);
        false
    }
}
const HOME: u16 = 0x0223;
/// How the clipboard here was when the phone last had the same, or something newer of its own.
static SAME: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// Whether something was copied here since then.
pub fn newer_here() -> bool {
    crate::clipboard::count().is_some_and(|n| n != SAME.load(std::sync::atomic::Ordering::SeqCst))
}
pub fn same_now() {
    SAME.store(crate::clipboard::count().unwrap_or(0), std::sync::atomic::Ordering::SeqCst);
}
pub fn copied_here() -> Option<What> {
    use crate::clipboard::*;
    if let Some(t) = text().filter(|t| !t.is_empty()) {
        return Some(What::Give(t));
    }
    picture().map(What::Picture).or_else(|| Some(files()).filter(|f| !f.is_empty()).map(What::Files))
}
pub fn put_here(h: &Heard) {
    let _ = match h {
        Heard::Text(t) => crate::clipboard::set_text(t),
        Heard::Pasted(p) => std::fs::read(p)
            .ok()
            .and_then(|b| crate::clipboard::set_picture(&b))
            .or_else(|| crate::clipboard::set_files(std::slice::from_ref(p))),
        _ => return,
    };
    same_now();
}
/// Where the browsers of this person put what they get.
/// For the name of a file: now, in seconds.
pub fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
pub fn downloads() -> std::path::PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    // SAFETY: the text is ours and is given back.
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None) {
            let s = p.to_string();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast()));
            if let Ok(s) = s {
                return s.into();
            }
        }
    }
    std::env::temp_dir()
}
pub fn yes(video: isize, screen: (f64, f64)) -> Option<(f64, f64)> {
    const YES: [&str; 8] =
        ["다운로드", "Download", "ダウンロード", "下载", "下載", "Laden", "Télécharger", "Descargar"];
    let (w, h) = screen;
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(200));
        let Some(l) = super::look(windows::Win32::Foundation::HWND(video as _)) else { continue };
        let r = super::glass::part(f64::from(l.wide), f64::from(l.tall), w / h);
        let k = f64::from(r.right - r.left) / w;
        let all = crate::media::words(&l.px, l.wide, l.tall).unwrap_or_default();
        let all = all.into_iter().filter(|t| YES.contains(&t.0.trim()));
        if let Some(t) = all.max_by(|a, b| a.2.total_cmp(&b.2)) {
            return Some(((t.1 - f64::from(r.left)) / k, (t.2 - f64::from(r.top)) / k));
        }
    }
    note("the question for the file was not found");
    None
}
/// So long nothing comes from the trackpad once the fingers are off it.
const LIFT: Duration = Duration::from_millis(70);
/// Long enough in the corner that nothing of what follows is lost, from wherever it came.
const SETTLE: Duration = Duration::from_millis(320);
/// How far something got, for whoever looks for what went wrong. Never what was typed, copied or seen.
pub fn note(what: &str) {
    static BEGAN: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    eprintln!("phone {:.2}: {what}", BEGAN.elapsed().as_secs_f64());
}
/// The window of the receiver, which is there while a phone shows itself.
fn video() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    // SAFETY: a plain question.
    unsafe { FindWindowW(None, windows::core::w!("AirPlay Video Stream")) }.ok().map(|h| h.0 as isize)
}
fn button_seen(video: isize, screen: (f64, f64)) -> Option<(f64, f64)> {
    let l = super::look(windows::Win32::Foundation::HWND(video as _))?;
    let r = super::glass::part(f64::from(l.wide), f64::from(l.tall), screen.0 / screen.1);
    super::find::button(&l, f64::from(r.left), f64::from(r.right - r.left) / screen.0, screen)
}
/// Our name in the picture, a little into the word, in points of the phone.
fn our_line(video: isize, screen: (f64, f64)) -> Option<(f64, f64)> {
    let l = super::look(windows::Win32::Foundation::HWND(video as _))?;
    let r = super::glass::part(f64::from(l.wide), f64::from(l.tall), screen.0 / screen.1);
    let k = f64::from(r.right - r.left) / screen.0;
    let all = crate::media::lines(&l.px, l.wide, l.tall).ok()?;
    all.into_iter()
        .find(|t| t.0.to_lowercase().contains("wildchak"))
        .map(|t| ((t.1 - f64::from(r.left)) / k + 36.0, (t.2 - f64::from(r.top)) / k))
}
/// How often the phone is told of a movement.
const BEAT: Duration = Duration::from_millis(8);
/// What follows the way into the corner too closely is lost in it.
const ARRIVE: Duration = Duration::from_millis(120);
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
    /// With what holds the line open and quick.
    Phone(
        Hid,
        #[allow(dead_code)] BluetoothLEDevice,
        #[allow(dead_code)] Option<BluetoothLEPreferredConnectionParametersRequest>,
    ),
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
        // At rest the two may be silent for five times fifteen milliseconds, and a hand feels that. As long as this is
        // held they speak every time. An older Windows does not know it and goes on as before.
        let quick = BluetoothLEPreferredConnectionParameters::ThroughputOptimized()
            .and_then(|p| line.RequestPreferredConnectionParameters(&p))
            .ok();
        Some(Self::Phone(Hid::new(&d.id, true).ok()?, line, quick))
    }
    fn both(&self) -> (u32, u32) {
        match self {
            Self::Phone(h, ..) => h.heard_by(),
            #[cfg(feature = "probe")]
            Self::Paper => (1, 1),
        }
    }
    fn there(&self) -> bool {
        match self {
            Self::Phone(h, ..) => h.heard_by().0 > 0,
            #[cfg(feature = "probe")]
            Self::Paper => true,
        }
    }
    fn mouse(&self, buttons: u8, dx: i32, dy: i32, wheel: i32) {
        match self {
            Self::Phone(h, ..) => drop(h.mouse(buttons, dx, dy, wheel)),
            #[cfg(feature = "probe")]
            Self::Paper => eprintln!("mouse {buttons} {dx} {dy} {wheel}"),
        }
    }
    fn say(&self, s: &Say) {
        match (self, s) {
            (Self::Phone(h, ..), Say::Keys(k)) => {
                let at = Instant::now();
                let taken = h.keys(k);
                if !taken || at.elapsed() > Duration::from_millis(120) {
                    note(&format!(
                        "a key was taken: {taken} after {} ms, by {:?}",
                        at.elapsed().as_millis(),
                        h.heard_by()
                    ));
                }
            }
            (Self::Phone(h, ..), Say::Media(m)) => drop(h.media(*m)),
            #[cfg(feature = "probe")]
            (Self::Paper, s) => eprintln!("{s:?}"),
        }
    }
}
/// Until nobody can say anything any more. `there` hears whether the phone has taken the mouse.
pub fn run(from: &Receiver<Do>, device: Option<&str>, pace: f64, tell: impl Fn(News)) {
    // SAFETY: this thread is ours and ends with its work.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut device = device.map(str::to_owned);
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
    // Where a finger of the trackpad began, and whether it is on the glass.
    let (mut pan, mut down): (Option<(f64, f64)>, _) = (None, false);
    // A page of ours that the person has to do with, and until when.
    let (mut open, mut over): (Option<(Page, Instant)>, _) = (None, false);
    loop {
        let heard = line.as_ref().is_some_and(Line::there);
        if told != Some(heard) {
            told = Some(heard);
            note(&format!("mouse and keyboard taken: {:?}", line.as_ref().map(Line::both)));
            way.lose();
            tell(News::There(heard));
        }
        if wanted && !heard && tried.elapsed() > Duration::from_secs(12) {
            // The phone was away, or its Bluetooth was off.
            drop(line.take());
            line = Line::new(device.as_deref(), &tell);
            tried = Instant::now();
        }
        let next = match waiting.take() {
            Some(d) => Some(d),
            None => match from.recv_timeout(match (wanted, heard) {
                (false, _) => Duration::from_secs(3600),
                (_, true) if pan.is_some() => LIFT,
                (_, true) if sure < 2 && buttons == 0 => LOOK,
                (_, true) => Duration::from_secs(1),
                _ => Duration::from_millis(300),
            }) {
                Ok(d) => Some(d),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        if pan.is_some() && !matches!(next, Some(Do::Pan(..))) {
            // The fingers are off the trackpad. The pointer goes back to where the hand has it.
            if let Some(hid) = line.as_ref() {
                hid.mouse(0, 0, 0, 0);
                if let Some(start) = pan {
                    Walk { hid, way: &mut way, before: None }.go(start, 0);
                }
            }
            (pan, down) = (None, false);
        }
        if let Some(Do::On(on)) = next {
            wanted = on.is_some();
            eye = on.map(|video| Eye { video, before: None, was: None });
            if !wanted {
                line = None;
            } else if line.is_none() {
                line = Line::new(device.as_deref(), &tell);
            }
            tried = Instant::now();
            continue;
        }
        if let Some(Do::Device(id)) = next {
            note("another device");
            device = Some(id);
            line = None;
            if wanted {
                line = Line::new(device.as_deref(), &tell);
            }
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
                let mut walk = Walk { hid, way: &mut way, before: None };
                let found = walk.learn(eye.video);
                walk.shut();
                way.lose();
                tell(News::Learnt(found));
            } else {
                tell(News::Learnt(None));
            }
            continue;
        }
        if let Some((page, until)) = open.as_ref() {
            while let Ok(h) = page.heard.try_recv() {
                over = over || h == Heard::Done;
                tell(News::Carried(h));
            }
            if over || *until < Instant::now() {
                (open, over) = (None, false);
            }
        }
        if let Some(Do::Carry(order)) = next {
            let (Some(hid), Some(eye)) = (line.as_ref().filter(|_| heard), eye.as_ref()) else {
                tell(News::NotCarried);
                continue;
            };
            let paste = order == Order::Paste;
            let what = match order {
                Order::Paste => copied_here(),
                Order::Fetch => Some(What::Take),
                Order::Files(f) => Some(What::Files(f)),
                Order::Choose => Some(What::Choose),
            };
            let mut walk = Walk { hid, way: &mut way, before: None };
            // Nothing is copied here: then what the phone has itself is pasted.
            let done = what.map(|w| walk.carry(eye.video, w));
            match done {
                Some(None) => tell(News::NotCarried),
                Some(Some((page, None))) => {
                    // The person goes on there. The page stays for a while.
                    open = Some((page, Instant::now() + Duration::from_secs(900)));
                }
                Some(Some((page, Some(h)))) => {
                    drop(page);
                    walk.back(eye.video);
                    put_here(&h);
                    if paste && h == Heard::Copied {
                        same_now();
                        walk.stroke(8, 0x19);
                    } else {
                        tell(News::Carried(h));
                    }
                }
                None => walk.stroke(8, 0x19),
            }
            way.lose();
            continue;
        }
        if let Some(Do::Reach(r)) = next {
            // The phone has no mouse of ours while nothing is seen of it. The one made here stays for what follows: a phone
            // holds on to the first keyboard it is given, and is deaf to another one that comes right after it.
            if line.is_none() {
                line = Line::new(device.as_deref(), &tell);
                tried = Instant::now();
            }
            let there = line.as_ref().is_some_and(|hid| {
                let began = Instant::now();
                while !hid.there() && began.elapsed() < Duration::from_secs(8) {
                    std::thread::sleep(Duration::from_millis(60));
                }
                std::thread::sleep(Duration::from_millis(400));
                note(&format!("the phone has the mouse: {} after {} ms", hid.there(), began.elapsed().as_millis()));
                hid.there() && Walk { hid, way: &mut way, before: None }.reach(r)
            });
            way.lose();
            if !there && !wanted {
                line = None;
            }
            tell(News::Reached(there));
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
            Do::Screen(..) | Do::On(_) | Do::Learn | Do::Reach(_) | Do::Carry(_) | Do::Device(_) | Do::Pad(_) => {}
            Do::Home => {
                Walk { hid, way: &mut way, before: None }.leave();
                way.lose();
            }
            Do::Pan(mut dx, mut dy) => {
                left = Instant::now();
                // What has come meanwhile goes along: the finger never lags behind the hand.
                while waiting.is_none() {
                    match from.try_recv() {
                        Ok(Do::Pan(x, y)) => (dx, dy) = (dx + x, dy + y),
                        Ok(other) => waiting = Some(other),
                        Err(_) => break,
                    }
                }
                let start = *pan.get_or_insert(goal);
                let mut walk = Walk { hid, way: &mut way, before: None };
                let (w, h) = walk.way.screen;
                let at = walk.way.at.unwrap_or(start);
                let mut to = (at.0 + dx, at.1 + dy);
                let inside = |p: (f64, f64)| (14.0..w - 14.0).contains(&p.0) && (24.0..h - 40.0).contains(&p.1);
                if !down {
                    walk.go(start, 0);
                } else if !inside(to) {
                    // The finger has come to an end of the glass: it is lifted and begins anew.
                    hid.mouse(0, 0, 0, 0);
                    std::thread::sleep(BEAT);
                    let mid = (w * 0.5, if dy < 0.0 { h * 0.75 } else { h * 0.25 });
                    walk.go(
                        if dx.abs() > dy.abs() { (if dx < 0.0 { w * 0.8 } else { w * 0.2 }, start.1) } else { mid },
                        0,
                    );
                    down = false;
                }
                if !down {
                    let at = walk.way.at.unwrap_or(start);
                    hid.mouse(1, 0, 0, 0);
                    std::thread::sleep(BEAT);
                    down = true;
                    to = (at.0 + dx, at.1 + dy);
                }
                walk.go(to, 1);
            }
            Do::Aim { x, y, buttons: b } => {
                let mut to = (x, y);
                let mut rested = left.elapsed() > REST;
                // All the way there first: a press belongs to its place.
                loop {
                    let way_was_known = way.known();
                    let wait = if way_was_known { Duration::from_millis(4) } else { ARRIVE };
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
    /// Opens the control centre several times over and says how often it came, and where the drag began and ended.
    #[test]
    #[ignore = "needs an iPhone that shows its screen here, and moves it"]
    fn how_often_the_control_centre_comes() {
        // SAFETY: this thread is the test's own; plain questions.
        let video = unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            use windows::Win32::UI::{HiDpi::*, WindowsAndMessaging::FindWindowW};
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            FindWindowW(None, windows::core::w!("AirPlay Video Stream")).unwrap().0 as isize
        };
        let line = Line::new(None, &|_| {}).unwrap();
        while !line.there() {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(500));
        let mut way = Way::new((390.0, 844.0), 1.0);
        let words = || {
            let l = super::super::look(windows::Win32::Foundation::HWND(video as _)).unwrap();
            let all = crate::media::lines(&l.px, l.wide, l.tall).unwrap();
            let has = |w: &str| all.iter().any(|t| t.0.contains(w));
            (has("집중모드") || has("재생중"), all.len(), our_line(video, (390.0, 844.0)))
        };
        let how = std::env::var("OL_WAY").unwrap_or_default();
        let time = || {
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
            format!("{:.2}", at as f64 / 1000.0 % 1000.0)
        };
        for n in 0..5 {
            let mut walk = Walk { hid: &line, way: &mut way, before: None };
            walk.home(2);
            println!("{} home: {:?}", time(), words());
            walk.way.lose();
            if how.contains('a') {
                // First near it, then there: the last bit is slow and exact.
                walk.go((340.0, 60.0), 0);
                std::thread::sleep(Duration::from_millis(150));
            }
            walk.go((372.0, 17.0), 0);
            std::thread::sleep(Duration::from_millis(if how.contains('b') { 500 } else { 200 }));
            walk.hid.mouse(1, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(60));
            walk.go((372.0, 422.0), 1);
            std::thread::sleep(Duration::from_millis(40));
            walk.hid.mouse(0, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(1500));
            println!("{} {n}: {:?}", time(), words());
            if how == "stop" {
                // Only what is seen is pressed.
                std::thread::sleep(Duration::from_millis(900));
                let Some(at) = button_seen(video, (390.0, 844.0)) else { continue };
                println!("{} button at {at:?}", time());
                walk.press(at);
                println!("{} pressed", time());
                std::thread::sleep(Duration::from_millis(1800));
                let l = super::super::look(windows::Win32::Foundation::HWND(video as _)).unwrap();
                let k = f64::from(l.tall) / 844.0;
                let all = crate::media::lines(&l.px, l.wide, l.tall).unwrap();
                let Some(stop) = all.iter().find(|t| t.0.contains("미러링중단")) else { break };
                println!("{} stop at {:.0}", time(), stop.2 / k);
                walk.press((160.0, stop.2 / k));
                println!("{} pressed stop", time());
                break;
            }
        }
        Walk { hid: &line, way: &mut way, before: None }.key(HOME);
    }
    /// Learns the way, as the app does, while the phone shows itself; or goes the one that is given, without that.
    #[test]
    #[ignore = "needs an iPhone, and moves it"]
    fn it_goes_the_way_to_the_mirroring() {
        // SAFETY: this thread is the test's own; it tells how it counts pixels.
        unsafe {
            use windows::Win32::UI::HiDpi::*;
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let model = std::env::var("OL_MODEL").unwrap_or_else(|_| "iPhone14,7".into());
        super::super::kind::set(&model);
        let id = crate::iphone::devices().into_iter().find(|d| d.model == model).map(|d| d.id);
        let (to, from) = std::sync::mpsc::channel();
        match std::env::var("OL_WAY") {
            Ok(way) => {
                to.send(Do::Reach(way.parse().unwrap())).unwrap();
            }
            Err(_) => {
                to.send(Do::On(video())).unwrap();
                let to = to.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    let _ = to.send(Do::Learn);
                });
            }
        }
        drop(to);
        let began = Instant::now();
        run(&from, id.as_deref(), 1.0, |news| match news {
            News::Learnt(Some(way)) => println!("{} ms: way {way}", began.elapsed().as_millis()),
            news => println!("{} ms: {news:?}", began.elapsed().as_millis()),
        });
        println!("{} ms: done", began.elapsed().as_millis());
    }
    /// The one that is meant by `OL_MODEL`, and how large it is.
    fn meant() -> (Option<String>, (f64, f64)) {
        let model = std::env::var("OL_MODEL").unwrap_or_else(|_| "iPhone14,7".into());
        super::super::kind::set(&model);
        let id = crate::iphone::devices().into_iter().find(|d| d.model == model).map(|d| d.id);
        (id, super::super::kind::now().points)
    }
    /// How far it goes from the corner for steps of one size, one after the other.
    #[test]
    #[ignore = "needs a phone or a tablet that shows its screen here, and moves its pointer"]
    fn how_far_steps_go() {
        // SAFETY: this thread is the test's own; it tells how it counts pixels.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            use windows::Win32::UI::HiDpi::*;
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let ((id, screen), video) = (meant(), video().unwrap());
        let hid = Line::new(id.as_deref(), &|_| {}).unwrap();
        while !hid.there() {
            std::thread::sleep(Duration::from_millis(50));
        }
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        pause(500);
        for (x, y) in [(1, 2), (2, 4), (4, 7), (6, 13), (12, 26)] {
            for _ in 0..2 {
                hid.mouse(0, -4000, -4000, 0);
                pause(700);
                let old = Walk::see(video).unwrap();
                let step = f64::from(x).hypot(f64::from(y));
                let n = (420.0 / (step * gain(step))).round() as i32;
                for _ in 0..n {
                    hid.mouse(0, x, y, 0);
                    pause(8);
                }
                pause(600);
                let now = Walk::see(video).unwrap();
                let r = super::super::glass::part(f64::from(now.wide), f64::from(now.tall), screen.0 / screen.1);
                let k = f64::from(r.right - r.left) / screen.0;
                let all = super::super::find::Part { left: 0, top: 0, right: now.wide, bottom: now.tall };
                let found = super::super::find::spots(super::super::find::differs(&old, &now, &all), 7.0..=40.0 * k);
                let far: Vec<_> = found
                    .iter()
                    .map(|p| ((p.0 - f64::from(r.left)) / k, (p.1 - f64::from(r.top)) / k))
                    .filter(|p| p.0 > 30.0 && p.1 > 60.0)
                    .map(|p| format!("{:.0},{:.0} = {:.2}", p.0, p.1, p.0.hypot(p.1) / (f64::from(n) * step)))
                    .collect();
                println!("step {step:.1} x{n}, thought {:.2}: {far:?}", gain(step));
            }
        }
    }
    /// How long one movement takes until it can be seen here, and how many pictures come while it goes on.
    #[test]
    #[ignore = "needs an iPhone that shows its screen here, and moves its pointer"]
    fn how_long_a_movement_takes() {
        // SAFETY: this thread is the test's own; it tells how it counts pixels.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            use windows::Win32::UI::HiDpi::*;
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let video = windows::Win32::Foundation::HWND(video().unwrap() as _);
        let hid = Line::new(None, &|_| {}).unwrap();
        while !hid.there() {
            std::thread::sleep(Duration::from_millis(50));
        }
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        pause(500);
        // The receiver may just be giving its window another size.
        let look =
            || std::iter::repeat_with(|| super::super::look(video)).take(40).flatten().next().expect("a picture");
        hid.mouse(0, -4000, -4000, 0);
        pause(400);
        for _ in 0..40 {
            hid.mouse(0, 3, 7, 0);
            pause(8);
        }
        let at = Instant::now();
        look();
        println!("one look takes {} ms", at.elapsed().as_millis());
        let all = |l: &super::super::Look| super::super::find::Part { left: 0, top: 0, right: l.wide, bottom: l.tall };
        let (mut first, mut gaps) = (Vec::new(), Vec::new());
        for n in 0..12 {
            pause(500 + n * 13);
            let mut old = look();
            let (began, to) = (Instant::now(), if n % 2 == 0 { 24 } else { -24 });
            hid.mouse(0, to, 0, 0);
            let (mut seen, mut last) = (None, Instant::now());
            while began.elapsed() < Duration::from_millis(900) {
                let now = look();
                if !super::super::find::differs(&old, &now, &all(&now)).is_empty() {
                    if seen.is_none() {
                        seen = Some(began.elapsed().as_millis());
                    } else {
                        gaps.push(last.elapsed().as_millis());
                    }
                    last = Instant::now();
                    old = now;
                }
            }
            first.push(seen.map_or(-1, |s| s as i64));
        }
        println!("first seen after {first:?} ms, then pictures after {gaps:?} ms");
        // A long even way: how many pictures of it come.
        let (mut old, mut many) = (look(), 0);
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(2000) {
            hid.mouse(0, if (began.elapsed().as_millis() / 400).is_multiple_of(2) { 4 } else { -4 }, 0, 0);
            let now = look();
            if !super::super::find::differs(&old, &now, &all(&now)).is_empty() {
                many += 1;
                old = now;
            }
        }
        println!("{many} pictures in two seconds of movement");
    }
    #[test]
    fn a_way_is_told_and_read_again() {
        let way = "312.5 269.0 271.3 192.168.0.7".parse::<Reach>().unwrap();
        assert_eq!(way.to_string(), "312.5 269.0 156.0 271.3 192.168.0.7 390 844");
        assert_eq!(way.to_string().parse(), Ok(way));
        // The button of a tablet stays as far from the right side.
        let way = "700.0 200.0 500.0 210.0 192.168.0.7 744 1133".parse::<Reach>().unwrap().turned();
        assert_eq!((way.button, way.row, way.screen), ((1089.0, 200.0), (889.0, 210.0), (1133.0, 744.0)));
        assert!("312.5 269.0 271.3".parse::<Reach>().is_err() && "a b c d".parse::<Reach>().is_err());
    }
}
