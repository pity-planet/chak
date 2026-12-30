//! The screen of an iPhone in a window of this computer. The phone sends it by AirPlay to a receiver, a program of its own
//! that lies beside the app. What it shows is taken out of its window and put into one of ours that has the form of the
//! phone and nothing else, and what is done in there goes to the phone as a mouse and a keyboard.
//!
//! That window belongs to a helper, this same program started with a word: it is then a window like that of any other app
//! for everything that handles windows, and whatever happens to the receiver happens there.

mod ask;
pub mod cable;
mod carry;
mod find;
mod glass;
mod hands;
pub mod kind;
mod receiver;
mod screen;
mod software;
mod touch;
pub mod valeria;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HELPER: &str = "--phone-window";
/// In place of a device: the phone that is spoken to directly.
pub const NEAR: &str = "near";
pub use hands::downloads;
pub use screen::video_status;
pub use software::{install as install_video, offered as video_offered};
pub use touch::{choose_phone, image, keep, keys, known, phones, remember};
pub mod setup;
/// Whether there is a phone that has agreed to that.
pub fn near() -> bool {
    keys().ok().flatten().is_some_and(|k| k.paired())
}

/// Whether the program that takes the picture is there at all.
pub fn receiver_there() -> bool {
    receiver::program().is_some()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Fading,
    /// The phone shows its screen, in this window.
    Shown(isize),
    Moved,
    /// It lies on its side now, or stands again.
    Turned,
    Gone,
    /// The mouse and the keyboard have reached the phone, or have not.
    Hands(bool),
    /// How narrow its picture is: it tells a tablet from a phone, whichever one was chosen.
    Narrow(f64),
    /// Which phone it is, as Apple counts them.
    Model(String),
    /// How far its pointer goes, for how far that of others does.
    Pace(f64),
    /// The way to its mirroring, for `reach`; nothing where it was not found.
    Learnt(Option<String>),
    /// Whether the phone came after `reach`.
    Reached(bool),
    VideoFailed,
    ImageFailed,
    Locked,
    DeveloperOff,
    NotFound,
    PairFailed,
    Carried(Load),
    /// Somebody has pulled at a corner: how large it is now, for how large it is in the hand.
    Sized(f64),
}
/// What came from the phone, or went there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Text,
    Picture,
    /// Its name; it lies where downloads do.
    File(String),
    /// A file has gone over whole.
    Gone,
    /// A picture from here is what was copied there now.
    Copied,
    /// It did not work.
    Nothing,
}
struct Running {
    child: Child,
    to: ChildStdin,
}
#[derive(Default)]
struct Now {
    window: isize,
    lies: bool,
    running: Option<Running>,
    turn: u64,
}
static NOW: Mutex<Now> = Mutex::new(Now { window: 0, lies: false, running: None, turn: 0 });
fn now() -> MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits for the phone from now on. `device` is the one that was chosen for the mouse.
pub fn start(device: Option<&str>, model: &str, pace: f64, caps: bool, heard: Arc<dyn Fn(Said) + Send + Sync>) {
    stop();
    kind::set(model);
    let made = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args([HELPER, device.unwrap_or("-"), if caps { "1" } else { "0" }])
            .args([SIZE.load(Ordering::SeqCst).to_string().as_str(), if model.is_empty() { "-" } else { model }])
            .arg(pace.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
    });
    let Ok(mut child) = made else { return };
    let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else { return };
    let turn = {
        let mut n = now();
        n.turn += 1;
        n.running = Some(Running { child, to });
        n.turn
    };
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            let mut n = now();
            if n.turn != turn {
                return;
            }
            let word: Vec<&str> = line.split(' ').collect();
            let said = match word[..] {
                ["narrow", n] => Said::Narrow(n.parse().unwrap_or(0.0)),
                ["shown", h, lies] => {
                    (n.window, n.lies) = (h.parse().unwrap_or(0), lies == "1");
                    Said::Shown(n.window)
                }
                ["turned", lies] => {
                    n.lies = lies == "1";
                    Said::Turned
                }
                ["gone"] => {
                    n.window = 0;
                    Said::Gone
                }
                ["model", m] => {
                    kind::set(m);
                    Said::Model(m.to_owned())
                }
                ["learnt", x, y, row, at] => Said::Learnt(Some(format!("{x} {y} {row} {at}"))),
                ["learnt"] => Said::Learnt(None),
                ["carried", what, ..] => Said::Carried(match what {
                    "text" => Load::Text,
                    "picture" => Load::Picture,
                    "gone" => Load::Gone,
                    "copied" => Load::Copied,
                    "file" => Load::File(line.splitn(3, ' ').nth(2).unwrap_or_default().to_owned()),
                    _ => Load::Nothing,
                }),
                ["video-failed"] => Said::VideoFailed,
                ["fading"] => Said::Fading,
                ["locked"] => Said::Locked,
                ["developer-off"] => Said::DeveloperOff,
                ["not-found"] => Said::NotFound,
                ["pair-failed"] => Said::PairFailed,
                ["image-failed"] => Said::ImageFailed,
                ["reached", there] => Said::Reached(there == "1"),
                ["pace", n] => Said::Pace(n.parse().unwrap_or(1.0)),
                ["moved"] => Said::Moved,
                ["sized", n] => Said::Sized(n.parse().unwrap_or(100.0) / 100.0),
                ["hands", on] => Said::Hands(on == "1"),
                _ => continue,
            };
            drop(n);
            heard(said);
        }
        let mut n = now();
        if n.turn == turn && std::mem::take(&mut n.window) != 0 {
            drop(n);
            heard(Said::Gone);
        }
    });
}
pub fn stop() {
    let old = {
        let mut n = now();
        n.turn += 1;
        n.window = 0;
        n.running.take()
    };
    if let Some(mut r) = old {
        // It ends when nobody speaks to it any more; what it has started ends with it.
        drop(r.to);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let _ = r.child.kill();
            let _ = r.child.wait();
        });
    }
}
/// The window with the screen of the phone, while there is one.
pub fn monitor_id() -> Option<String> {
    let h = HWND(window()? as _);
    // SAFETY: only querying the output of the mirror window.
    crate::displays::info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }).map(|d| d.id)
}
pub fn window() -> Option<isize> {
    Some(now().window).filter(|h| *h != 0)
}
/// As the other parts of the app know windows.
pub fn id() -> Option<String> {
    window().and_then(|h| crate::windows::id_of(HWND(h as _)))
}
pub fn is(id: &str) -> bool {
    window().is_some_and(|h| crate::logic::Key::parse(id).is_some_and(|k| k.0 as isize == h))
}
/// How wide and how high it is, as a share of each other.
pub fn form() -> (f64, f64) {
    let (w, h) = kind::now().pixels;
    if now().lies {
        (h, w)
    } else {
        (w, h)
    }
}
/// How large it is here for how large it is in the hand, in hundredths.
static SIZE: AtomicU32 = AtomicU32::new(100);
pub const SIZES: (f64, f64) = (0.6, 2.0);
pub fn set_size(size: f64) {
    SIZE.store((size.clamp(SIZES.0, SIZES.1) * 100.0).round() as u32, Ordering::SeqCst);
    say(&format!("size {}", SIZE.load(Ordering::SeqCst)));
}
/// So many pixels of the screen at this place are as long as the phone. A screen that does not say how large it is, or
/// says nonsense, counts as one on which a point is as large as on the phone.
pub fn real(x: f64, y: f64, scale: f64) -> f64 {
    let at = POINT { x: x as i32, y: y as i32 };
    let mut m = MONITORINFOEXW::default();
    m.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: a live output of the size that is told, and a drawing place that is given back.
    let per = unsafe {
        let screen = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(screen, (&raw mut m).cast());
        let dc = CreateDCW(None, PCWSTR(m.szDevice.as_ptr()), None, None);
        let (px, mm) = (GetDeviceCaps(Some(dc), DESKTOPVERTRES), GetDeviceCaps(Some(dc), VERTSIZE));
        let _ = DeleteDC(dc);
        f64::from(px) / f64::from(mm.max(1))
    };
    // Between 60 and 500 to an inch.
    if (2.4..=19.7).contains(&per) {
        kind::now().long * per
    } else {
        kind::now().points.1 * scale
    }
}
/// How long it is to be on the screen at this place, where there is so much room.
pub fn long_side(x: f64, y: f64, scale: f64, room: f64) -> f64 {
    (real(x, y, scale) * f64::from(SIZE.load(Ordering::SeqCst)) / 100.0).min(room).round()
}

/// The round corners of the phone, for a window that is so wide and so high.
pub fn radius(w: f64, h: f64) -> f64 {
    let k = kind::now();
    w.min(h) * k.radius / k.points.0
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// It hangs in something that gives it its edge, or stands by itself.
    Card,
    Free,
    /// To the home screen of the phone, to the apps that were used last, and to its search.
    Home,
    Apps,
    Search,
}
pub fn ask(what: Ask) -> bool {
    let word = match what {
        Ask::Card => "card",
        Ask::Free => "free",
        Ask::Home => "home",
        Ask::Apps => "apps",
        Ask::Search => "search",
    };
    say(word)
}
fn say(word: &str) -> bool {
    let mut n = now();
    n.running.as_mut().is_some_and(|r| writeln!(r.to, "{word}").and_then(|()| r.to.flush()).is_ok())
}
/// Finds out where the phone, which is seen now, has its button for the mirroring.
pub fn learn() -> bool {
    say("learn")
}
/// Brings the phone that is spoken to directly.
pub fn open() -> bool {
    say("open")
}
/// Presses that button on a phone that is not seen, by what was learnt.
pub fn reach(way: &str) -> bool {
    say(&format!("reach {way}"))
}
/// Another one shows itself than the one that was chosen: the mouse and the keyboard go to that from now on.
pub fn change(device: &str, model: &str) -> bool {
    kind::set(model);
    say(&format!("device\t{device}\t{model}"))
}
pub use ask::overhear;
/// What was copied on the phone comes here. That takes the phone to a page of this app for a moment.
pub fn fetch() -> bool {
    say("fetch")
}
/// The person chooses on the phone what comes here.
pub fn choose() -> bool {
    say("choose")
}
pub fn send(files: &[std::path::PathBuf]) -> bool {
    let all: Vec<_> = files.iter().map(|p| p.to_string_lossy()).filter(|p| !p.contains(['\t', '\n'])).collect();
    !all.is_empty() && say(&format!("files\t{}", all.join("\t")))
}
/// The helper itself, which never becomes an app.
pub fn serve() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(6).collect();
    #[cfg(feature = "probe")]
    if args.first().is_some_and(|a| a == glass::STAND_IN) {
        glass::stand_in();
        return true;
    }
    let [word, device, caps, size, model, pace] = &args[..] else { return false };
    if word != HELPER {
        return false;
    }
    SIZE.store(size.parse().unwrap_or(100), Ordering::SeqCst);
    kind::set(model);
    glass::run(Some(device.clone()).filter(|d| d != "-"), pace.parse().unwrap_or(1.0), caps == "1");
    true
}

/// What a window shows, four bytes for each pixel, even where it is covered. Never kept.
pub(crate) struct Look {
    pub wide: i32,
    pub tall: i32,
    pub px: Vec<u8>,
}
pub(crate) fn look(h: HWND) -> Option<Look> {
    let mut r = RECT::default();
    // SAFETY: every object is given back in the order it was made; the buffer is as large as the header says.
    unsafe {
        GetClientRect(h, &mut r).ok()?;
        let (wide, tall) = (r.right, r.bottom);
        if wide < 2 || tall < 2 {
            return None;
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let map = CreateCompatibleBitmap(screen, wide, tall);
        let old = SelectObject(dc, map.into());
        let fine =
            windows::Win32::Storage::Xps::PrintWindow(h, dc, windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(3));
        SelectObject(dc, old);
        let mut px = vec![0u8; (wide * tall * 4) as usize];
        let mut head = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                biHeight: -tall,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(dc, map, 0, tall as u32, Some(px.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS);
        let _ = DeleteObject(map.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (fine.as_bool() && lines == tall).then_some(Look { wide, tall, px })
    }
}

/// How much of its square the picture fills, across and down. What is black beside it does not count.
fn fills(l: &Look) -> (f64, f64) {
    let (mut x, mut y) = ((l.wide, 0), (l.tall, 0));
    for j in (0..l.tall).step_by(6) {
        for i in (0..l.wide).step_by(6) {
            let p = ((j * l.wide + i) * 4) as usize;
            if l.px[p..p + 3].iter().any(|c| *c > 12) {
                (x, y) = ((x.0.min(i), x.1.max(i)), (y.0.min(j), y.1.max(j)));
            }
        }
    }
    let part = |v: (i32, i32), all: i32| f64::from((v.1 - v.0 + 6).max(0)) / f64::from(all.max(1));
    (part(x, l.wide), part(y, l.tall))
}
/// Whether the phone or the tablet lies on its side: it fills its square in one direction only. Nothing where that cannot
/// be told, as with a dark picture.
fn lies(l: &Look) -> Option<bool> {
    let (w, h) = fills(l);
    match () {
        () if h > 0.93 && w < 0.9 => Some(false),
        () if w > 0.93 && h < 0.9 => Some(true),
        () => None,
    }
}
/// How narrow it is for how long it is, whichever way it lies.
fn narrow(l: &Look) -> Option<f64> {
    let (w, h) = fills(l);
    lies(l).map(|on_side| if on_side { h / w } else { w / h })
}
/// Whether a picture so narrow can be of that model and not of the other one.
pub fn is_of(narrow: f64, model: &str) -> bool {
    let k = kind::of(model);
    (narrow / (k.pixels.0 / k.pixels.1) - 1.0).abs() < 0.035
}

#[cfg(test)]
mod tests {
    use super::find::{differs, spots, Part};
    use super::*;
    use crate::iphone::hid::Hid;
    use std::time::Duration;

    fn nap(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    /// Moves the pointer of the phone by known steps, across, down and both, and finds it in the picture. Presses nothing.
    #[test]
    #[ignore = "needs an iPhone that shows its screen here"]
    fn how_far_a_step_goes() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: this thread is the test's own; a plain question.
        let h = unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
            FindWindowW(None, windows::core::w!("AirPlay Video Stream")).unwrap()
        };
        let (device, _phone) = crate::iphone::find(None).unwrap().unwrap();
        let hid = Hid::new(&device.id, true).map_err(|e| e.message()).unwrap();
        for _ in 0..200 {
            if hid.heard_by().0 > 0 {
                break;
            }
            nap(50);
        }
        println!("{} mouse taken {}", device.model, hid.heard_by().0 > 0);
        nap(500);
        let ways = [
            (2, 0, 100),
            (4, 0, 60),
            (6, 0, 40),
            (10, 0, 20),
            (14, 0, 14),
            (20, 0, 9),
            (28, 0, 6),
            (40, 0, 4),
            (0, 4, 100),
            (0, 10, 40),
            (0, 20, 20),
            (0, 28, 12),
            (0, 40, 8),
            (3, 3, 70),
            (10, 10, 16),
            (14, 14, 12),
            (20, 20, 8),
            (28, 28, 5),
            (5, 15, 25),
            (10, 30, 12),
        ];
        for (dx, dy, n) in ways {
            for _ in 0..3 {
                hid.mouse(0, -400, -400, 0);
                nap(16);
            }
            nap(330);
            let a = look(h).unwrap();
            for _ in 0..n {
                hid.mouse(0, dx, dy, 0);
                nap(8);
            }
            nap(380);
            let b = look(h).unwrap();
            let all = Part { left: 0, top: 0, right: b.wide, bottom: b.tall };
            let still = differs(&b, &look(h).unwrap(), &all);
            let moved = differs(&a, &b, &all).difference(&still).copied().collect();
            let k = 844.0 / f64::from(b.tall);
            let left = (f64::from(b.wide) - f64::from(b.tall) * 1170.0 / 2532.0) / 2.0;
            let at: Vec<String> = spots(moved, 14.0 / k..=40.0 / k)
                .into_iter()
                .map(|p| ((p.0 - left) * k, p.1 * k))
                .filter(|p| p.0 + p.1 > 34.0)
                .map(|p| {
                    let g = p.0.hypot(p.1) / f64::from(n) / f64::from(dx).hypot(f64::from(dy));
                    format!("{:.0},{:.0} (by {g:.3})", p.0, p.1)
                })
                .collect();
            println!("{n} x ({dx},{dy}): {}", at.join("  "));
        }
    }
}
