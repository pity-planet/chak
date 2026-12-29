//! The screen of an iPhone in a window of this computer. The phone sends it by AirPlay to a receiver, a program of its own
//! that lies beside the app. What it shows is taken out of its window and put into one of ours that has the form of the
//! phone and nothing else, and what is done in there goes to the phone as a mouse and a keyboard.
//!
//! That window belongs to a helper, this same program started with a word: it is then a window like that of any other app
//! for everything that handles windows, and whatever happens to the receiver happens there.

mod glass;
mod hands;
mod receiver;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HELPER: &str = "--phone-window";
/// Of a phone that has not said which one it is.
const FORM: (f64, f64) = (1170.0, 2532.0);

/// Whether the program that takes the picture is there at all.
pub fn receiver_there() -> bool {
    receiver::program().is_some()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// The phone shows its screen, in this window.
    Shown(isize),
    /// It lies on its side now, or stands again.
    Turned,
    Gone,
    /// The mouse and the keyboard have reached the phone, or have not.
    Hands(bool),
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
pub fn start(device: Option<&str>, caps: bool, heard: Arc<dyn Fn(Said) + Send + Sync>) {
    stop();
    let made = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args([HELPER, device.unwrap_or("-"), if caps { "1" } else { "0" }])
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
    if now().lies {
        (FORM.1, FORM.0)
    } else {
        FORM
    }
}
/// The round corners of the phone, for a window that is so wide and so high.
pub fn radius(w: f64, h: f64) -> f64 {
    w.min(h) * 47.0 / 390.0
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
    let mut n = now();
    n.running.as_mut().is_some_and(|r| writeln!(r.to, "{word}").and_then(|()| r.to.flush()).is_ok())
}
/// The helper itself, which never becomes an app.
pub fn serve() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(3).collect();
    #[cfg(feature = "probe")]
    if args.first().is_some_and(|a| a == glass::STAND_IN) {
        glass::stand_in();
        return true;
    }
    let [word, device, caps] = &args[..] else { return false };
    if word != HELPER {
        return false;
    }
    glass::run(Some(device.clone()).filter(|d| d != "-"), caps == "1");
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

/// Whether the phone lies on its side, in the square window of the receiver: what is beside the picture is black. Nothing
/// where that cannot be told.
fn lies(l: &Look) -> Option<bool> {
    let lit = |x: (f64, f64), y: (f64, f64)| {
        let at = |v: f64, all: i32| (v * f64::from(all)) as i32;
        let (mut all, mut some) = (0u32, 0u32);
        for j in (at(y.0, l.tall)..at(y.1, l.tall)).step_by(7) {
            for i in (at(x.0, l.wide)..at(x.1, l.wide)).step_by(7) {
                let p = ((j * l.wide + i) * 4) as usize;
                all += 1;
                some += u32::from(l.px[p..p + 3].iter().any(|c| *c > 10));
            }
        }
        f64::from(some) / f64::from(all.max(1)) > 0.01
    };
    let middle = (0.30, 0.70);
    let beside = lit((0.02, 0.24), middle) || lit((0.76, 0.98), middle);
    let above = lit(middle, (0.02, 0.24)) || lit(middle, (0.76, 0.98));
    (beside != above).then_some(beside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iphone::hid::Hid;
    use std::time::Duration;

    /// How many points at once, how often, and how many times.
    const STEPS: [(i32, u64, i32); 14] = [
        (1, 8, 200),
        (2, 8, 100),
        (3, 8, 66),
        (4, 8, 50),
        (6, 8, 33),
        (8, 8, 25),
        (10, 8, 20),
        (10, 24, 20),
        (14, 8, 12),
        (20, 8, 8),
        (20, 24, 8),
        (30, 8, 5),
        (40, 8, 3),
        (60, 8, 2),
    ];
    fn nap(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    /// Blocks of eight that differ, in points of a phone 844 high.
    fn differs(a: &Look, b: &Look) -> Vec<(f64, f64)> {
        let k = 844.0 / f64::from(a.tall);
        let left = (f64::from(a.wide) - f64::from(a.tall) * 1170.0 / 2532.0) / 2.0;
        let mut all = Vec::new();
        for y in 0..a.tall / 8 {
            for x in 0..a.wide / 8 {
                let mut d = 0i32;
                for j in 0..8 {
                    for i in 0..8 {
                        let at = (((y * 8 + j) * a.wide + x * 8 + i) * 4) as usize;
                        d += (0..3).map(|c| (i32::from(a.px[at + c]) - i32::from(b.px[at + c])).abs()).sum::<i32>();
                    }
                }
                if d > 64 * 3 * 5 {
                    all.push(((f64::from(x * 8 + 4) - left) * k, f64::from(y * 8 + 4) * k));
                }
            }
        }
        all
    }
    /// The pointer went down along the diagonal: where it is there now, and how large it seems.
    fn found(moved: &[(f64, f64)], still: &[(f64, f64)]) -> String {
        let new: Vec<_> = moved
            .iter()
            .filter(|p| {
                p.0 > 30.0
                    && (p.0 - p.1).abs() < 26.0
                    && !still.iter().any(|s| (s.0 - p.0).abs() + (s.1 - p.1).abs() < 9.0)
            })
            .collect();
        if new.is_empty() {
            return "nothing".into();
        }
        let of = |f: fn(&(f64, f64)) -> f64| {
            let mut v: Vec<f64> = new.iter().map(|p| f(p)).collect();
            v.sort_by(f64::total_cmp);
            (v[0], v[v.len() / 2], v[v.len() - 1])
        };
        let (x, y) = (of(|p| p.0), of(|p| p.1));
        format!("{} blocks x {:.0}..{:.0} mid {:.0}  y {:.0}..{:.0} mid {:.0}", new.len(), x.0, x.2, x.1, y.0, y.2, y.1)
    }

    /// Moves the pointer of the phone by known steps and finds it in the picture. Presses nothing.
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
        nap(600);
        let still = look(h).unwrap();
        nap(300);
        let lit = still.px.as_chunks::<4>().0.iter().filter(|p| p[..3].iter().any(|c| *c > 12)).count();
        println!("lit {} of {}", lit, still.px.len() / 4);
        let mut noise = differs(&still, &look(h).unwrap());
        println!("{}x{}, by itself: {}", still.wide, still.tall, noise.len());
        for (step, wait, n) in STEPS {
            for _ in 0..6 {
                hid.mouse(0, -400, -400, 0);
                nap(16);
            }
            nap(450);
            let a = look(h).unwrap();
            nap(200);
            noise.extend(differs(&a, &look(h).unwrap()));
            let t = std::time::Instant::now();
            for _ in 0..n {
                hid.mouse(0, step, step, 0);
                nap(wait);
            }
            let took = t.elapsed();
            nap(450);
            let there = found(&differs(&a, &look(h).unwrap()), &noise);
            println!("{n} x {step} = {} every {wait} ms ({took:.0?}): {there}", n * step);
        }
    }
}
