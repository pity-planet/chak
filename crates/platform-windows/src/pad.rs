//! A screen of this computer on a tablet, a phone or any computer with a browser, and what a hand does there done here.
//! Nothing is installed on the other side. It is here only while the person has it on, under an address with a long
//! number, and for the first device that comes with that number.

use ol_core::{window::Rect, AppError, AppResult};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat, BitmapPropertySet, BitmapTypedValue,
};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PAGE: &str = include_str!("pad.html");
/// Wider pictures only take longer: a tablet shows no more of them.
const WIDEST: i32 = 1920;
const EACH: Duration = Duration::from_millis(33);

struct Inner {
    path: String,
    /// The first one that came with the right number.
    guest: Mutex<Option<IpAddr>>,
    over: AtomicBool,
    /// How many look at the moment.
    eyes: AtomicUsize,
    /// Which of the screens.
    which: AtomicUsize,
    told: Box<dyn Fn() + Send + Sync>,
}
pub struct Pad {
    inner: Arc<Inner>,
    port: u16,
}
impl Pad {
    /// `told` hears when somebody begins to look or stops. `here` keeps it to this computer, for a demo.
    pub fn new(here: bool, told: impl Fn() + Send + Sync + 'static) -> AppResult<Self> {
        let failed = |_| AppError::internal("화면을 보낼 준비를 하지 못했습니다. 다시 켜세요.");
        let l = TcpListener::bind((if here { "127.0.0.1" } else { "0.0.0.0" }, 0)).map_err(failed)?;
        let port = l.local_addr().map_err(failed)?.port();
        let inner = Arc::new(Inner {
            path: format!("/{}", number()),
            guest: Mutex::default(),
            over: AtomicBool::new(false),
            eyes: AtomicUsize::new(0),
            which: AtomicUsize::new(0),
            told: Box::new(told),
        });
        let me = inner.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                if me.over.load(SeqCst) {
                    return;
                }
                let me = me.clone();
                std::thread::spawn(move || answer(&me, c));
            }
        });
        Ok(Self { inner, port })
    }
    /// For this address of the computer.
    pub fn address(&self, own: &str) -> String {
        format!("http://{own}:{}{}", self.port, self.inner.path)
    }
    pub fn watched(&self) -> bool {
        self.inner.eyes.load(SeqCst) > 0
    }
    /// The next screen of this computer.
    pub fn next(&self) {
        self.inner.which.fetch_add(1, SeqCst);
    }
}
impl Drop for Pad {
    fn drop(&mut self) {
        self.inner.over.store(true, SeqCst);
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(200));
    }
}
/// The addresses of this computer in the networks it is in.
pub(crate) fn own() -> Vec<std::net::Ipv4Addr> {
    use std::net::ToSocketAddrs;
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let all = (name.as_str(), 0).to_socket_addrs().map(|a| a.collect::<Vec<_>>()).unwrap_or_default();
    all.into_iter().filter_map(|a| if let IpAddr::V4(v) = a.ip() { Some(v) } else { None }).collect()
}
/// The system gives every hasher keys of its own by chance.
fn number() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}
fn screen(which: usize) -> Option<Rect> {
    let all = crate::displays::list().ok()?;
    all.get(which % all.len().max(1)).map(|d| d.frame)
}
fn answer(me: &Inner, c: TcpStream) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = c.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = c.set_nodelay(true);
    let Ok(from) = c.peer_addr().map(|a| a.ip()) else { return };
    let Ok(mut out) = c.try_clone() else { return };
    // SAFETY: this thread is ours. Places are counted in the points of the screen itself.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut r = BufReader::new(c);
    // One connection asks many times.
    while let Some((how, path, long)) = head(&mut r) {
        if me.over.load(SeqCst) {
            return;
        }
        let rest = path.strip_prefix(me.path.as_str()).map(|r| r.split('?').next().unwrap_or_default().to_owned());
        let known = rest.is_some() && {
            let mut g = me.guest.lock().unwrap_or_else(PoisonError::into_inner);
            *g.get_or_insert(from) == from
        };
        let ok = match (known, how.as_str(), rest.as_deref()) {
            (true, "GET", Some("" | "/")) => reply(&mut out, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            (true, "GET", Some("/see")) => return see(me, out),
            (true, "POST", Some("/do")) if long < 1 << 16 => {
                let mut b = String::new();
                if (&mut r).take(long).read_to_string(&mut b).is_err() {
                    return;
                }
                if let Some(s) = screen(me.which.load(SeqCst)) {
                    b.lines().filter_map(deed).for_each(|d| act(&d, &s));
                }
                reply(&mut out, "200 OK", "text/plain", b"")
            }
            _ => {
                let _ = reply(&mut out, "404 Not Found", "text/plain", b"");
                return;
            }
        };
        if ok.is_err() {
            return;
        }
    }
}
fn head(r: &mut impl BufRead) -> Option<(String, String, u64)> {
    let mut r = r.take(16 << 10);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut first = line.split_whitespace().map(str::to_owned);
    let (how, path) = (first.next()?, first.next()?);
    let mut long = 0;
    loop {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let l = line.trim_end();
        if l.is_empty() {
            return Some((how, path, long));
        }
        if let Some((_, v)) = l.split_once(':').filter(|k| k.0.eq_ignore_ascii_case("content-length")) {
            long = v.trim().parse().ok()?;
        }
    }
}
fn reply(out: &mut TcpStream, code: &str, kind: &str, b: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n",
        b.len()
    );
    out.write_all(&[head.as_bytes(), b].concat())
}
/// One picture after the other, as long as somebody looks. Always the latest: one that takes long to arrive makes the next
/// one later, and never puts others behind it.
fn see(me: &Inner, mut out: TcpStream) {
    // SAFETY: this thread is ours and ends with its work.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    me.eyes.fetch_add(1, SeqCst);
    (me.told)();
    let begun = out.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=f\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n--f\r\n",
    );
    let (mut last, mut sent) = (0, Instant::now());
    while begun.is_ok() && !me.over.load(SeqCst) {
        let at = Instant::now();
        let Some((w, h, px)) = screen(me.which.load(SeqCst)).and_then(|s| picture(&s)) else {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        let now = sum(&px);
        // Nothing has changed: only now and then, so that one who has gone is noticed.
        if now != last || sent.elapsed() > Duration::from_secs(2) {
            let Ok(b) = packed(w, h, &px) else { break };
            let head = format!("Content-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", b.len());
            // The mark of the next one goes along, or the browser shows this one only when the next has come.
            if out.write_all(&[head.as_bytes(), &b, b"\r\n--f\r\n"].concat()).is_err() {
                break;
            }
            (last, sent) = (now, Instant::now());
        }
        std::thread::sleep(EACH.saturating_sub(at.elapsed()));
    }
    me.eyes.fetch_sub(1, SeqCst);
    (me.told)();
}
fn sum(px: &[u8]) -> u64 {
    let all = px.as_chunks::<8>().0;
    all.iter().fold(0, |a: u64, c| (a.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95))
}
/// The screen with the pointer, blue first, smaller by a whole number.
fn picture(r: &Rect) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = (r.w as i32, r.h as i32);
    let k = ((w + WIDEST - 1) / WIDEST).max(1);
    let (sw, sh) = (w / k, h / k);
    // SAFETY: everything made here is given back here; the picture is as large as is told.
    unsafe {
        let from = GetDC(None);
        let dc = CreateCompatibleDC(Some(from));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let out = made.ok().filter(|_| !bits.is_null()).and_then(|b| {
            let old = SelectObject(dc, b.into());
            SetStretchBltMode(dc, if k > 1 { HALFTONE } else { COLORONCOLOR });
            let ok = StretchBlt(dc, 0, 0, sw, sh, Some(from), r.x as i32, r.y as i32, w, h, SRCCOPY).as_bool();
            let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING {
                let mut i = ICONINFO::default();
                if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
                    let to = |v: i32, o: f64, hot: u32| (v - o as i32 - hot as i32) / k;
                    let (x, y) = (to(c.ptScreenPos.x, r.x, i.xHotspot), to(c.ptScreenPos.y, r.y, i.yHotspot));
                    let size = GetSystemMetrics(SM_CXCURSOR) / k;
                    let _ = DrawIconEx(dc, x, y, c.hCursor.into(), size, size, 0, None, DI_NORMAL);
                    let _ = DeleteObject(i.hbmMask.into());
                    let _ = DeleteObject(i.hbmColor.into());
                }
            }
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits.cast::<u8>(), (sw * sh * 4) as usize).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            ok.then_some((sw as u32, sh as u32, px))
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, from);
        out
    }
}
fn packed(w: u32, h: u32, px: &[u8]) -> windows::core::Result<Vec<u8>> {
    let to = InMemoryRandomAccessStream::new()?;
    let how = BitmapPropertySet::new()?;
    let fine = windows::Foundation::PropertyValue::CreateSingle(0.5)?;
    how.Insert(
        windows::core::h!("ImageQuality"),
        &BitmapTypedValue::Create(&fine, windows::Foundation::PropertyType::Single)?,
    )?;
    let e = BitmapEncoder::CreateWithEncodingOptionsAsync(BitmapEncoder::JpegEncoderId()?, &to, &how)?.join()?;
    e.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w, h, 96.0, 96.0, px)?;
    e.FlushAsync()?.join()?;
    let long = to.Size()? as u32;
    let r = DataReader::CreateDataReader(&to.GetInputStreamAt(0)?)?;
    r.LoadAsync(long)?.join()?;
    let mut b = vec![0; long as usize];
    r.ReadBytes(&mut b)?;
    Ok(b)
}
#[derive(Debug, PartialEq)]
enum Deed {
    Move(f64, f64),
    Down(f64, f64),
    Up(f64, f64),
    Right(f64, f64),
    Wheel(i32),
    /// Where the key is, and whether it goes down.
    Key(u16, bool, bool),
}
fn deed(l: &str) -> Option<Deed> {
    let w: Vec<&str> = l.split(' ').collect();
    let n = |i: usize| w.get(i)?.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(0.0, 1.0));
    Some(match *w.first()? {
        "m" => Deed::Move(n(1)?, n(2)?),
        "d" => Deed::Down(n(1)?, n(2)?),
        "u" => Deed::Up(n(1)?, n(2)?),
        "r" => Deed::Right(n(1)?, n(2)?),
        "k" => {
            let (scan, more) = place(w.get(1)?)?;
            Deed::Key(scan, more, *w.get(2)? == "1")
        }
        "w" => Deed::Wheel(w.get(1)?.parse::<i32>().ok()?.clamp(-1200, 1200)),
        _ => return None,
    })
}
/// Where the key of that name is on a keyboard, and whether it belongs to those that were added later. Letters come by their
/// place as well, so the language set here decides what they write.
fn place(code: &str) -> Option<(u16, bool)> {
    let row = |keys: &str, first: u16, c: &str| keys.find(c).map(|i| (first + i as u16, false));
    if let Some(c) = code.strip_prefix("Key").filter(|c| c.len() == 1) {
        return row("QWERTYUIOP", 0x10, c).or_else(|| row("ASDFGHJKL", 0x1E, c)).or_else(|| row("ZXCVBNM", 0x2C, c));
    }
    if let Some(c) = code.strip_prefix("Digit").filter(|c| c.len() == 1) {
        return row("1234567890", 0x02, c);
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => Some((0x3A + n, false)),
            11 | 12 => Some((0x4C + n, false)),
            _ => None,
        };
    }
    Some(match code {
        "Escape" => (0x01, false),
        "Minus" => (0x0C, false),
        "Equal" => (0x0D, false),
        "Backspace" => (0x0E, false),
        "Tab" => (0x0F, false),
        "BracketLeft" => (0x1A, false),
        "BracketRight" => (0x1B, false),
        "Enter" => (0x1C, false),
        "ControlLeft" => (0x1D, false),
        "Semicolon" => (0x27, false),
        "Quote" => (0x28, false),
        "Backquote" => (0x29, false),
        "ShiftLeft" => (0x2A, false),
        "Backslash" => (0x2B, false),
        "Comma" => (0x33, false),
        "Period" => (0x34, false),
        "Slash" => (0x35, false),
        "ShiftRight" => (0x36, false),
        "AltLeft" => (0x38, false),
        "Space" => (0x39, false),
        // On a Mac it changes the language; here the key beside the space bar does that.
        "CapsLock" | "Lang1" => (0x38, true),
        "NumpadEnter" => (0x1C, true),
        "ControlRight" => (0x1D, true),
        "AltRight" => (0x38, true),
        "Home" => (0x47, true),
        "ArrowUp" => (0x48, true),
        "PageUp" => (0x49, true),
        "ArrowLeft" => (0x4B, true),
        "ArrowRight" => (0x4D, true),
        "End" => (0x4F, true),
        "ArrowDown" => (0x50, true),
        "PageDown" => (0x51, true),
        "Insert" => (0x52, true),
        "Delete" => (0x53, true),
        "MetaLeft" => (0x5B, true),
        "MetaRight" => (0x5C, true),
        _ => return None,
    })
}
fn act(d: &Deed, s: &Rect) {
    let one = |flags: MOUSE_EVENT_FLAGS, at: Option<(f64, f64)>, wheel: i32| {
        // SAFETY: plain questions.
        let m = |i| f64::from(unsafe { GetSystemMetrics(i) });
        let (dx, dy) = at.map_or((0, 0), |(x, y)| {
            let part = |v: f64, from: f64, all: f64| ((v - from + 0.5) * 65_536.0 / all.max(1.0)) as i32;
            (
                part(s.x + x * (s.w - 1.0), m(SM_XVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN)),
                part(s.y + y * (s.h - 1.0), m(SM_YVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN)),
            )
        });
        let place =
            if at.is_some() { MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK } else { flags };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: wheel as u32, dwFlags: place | flags, ..Default::default() },
            },
        }
    };
    let none = MOUSE_EVENT_FLAGS(0);
    let all = match *d {
        Deed::Move(x, y) => vec![one(none, Some((x, y)), 0)],
        Deed::Down(x, y) => vec![one(MOUSEEVENTF_LEFTDOWN, Some((x, y)), 0)],
        Deed::Up(x, y) => vec![one(MOUSEEVENTF_LEFTUP, Some((x, y)), 0)],
        Deed::Right(x, y) => vec![one(MOUSEEVENTF_RIGHTDOWN, Some((x, y)), 0), one(MOUSEEVENTF_RIGHTUP, None, 0)],
        Deed::Wheel(n) => vec![one(MOUSEEVENTF_WHEEL, None, n)],
        Deed::Key(scan, more, down) => {
            let mut how = KEYEVENTF_SCANCODE;
            if more {
                how |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                how |= KEYEVENTF_KEYUP;
            }
            let ki = KEYBDINPUT { wScan: scan, dwFlags: how, ..Default::default() };
            vec![INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }]
        }
    };
    // SAFETY: structures of the size that is told.
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_there_is_a_hand_here() {
        assert_eq!(deed("m 0.5 1.5"), Some(Deed::Move(0.5, 1.0)));
        assert_eq!(deed("w -30000"), Some(Deed::Wheel(-1200)));
        assert_eq!(deed("d nan 0"), None);
        assert_eq!(deed("x 1 1"), None);
        assert_eq!(deed("k KeyC 1"), Some(Deed::Key(0x2E, false, true)));
        assert_eq!(deed("k F12 0"), Some(Deed::Key(0x58, false, false)));
        assert_eq!(deed("k ArrowUp 1"), Some(Deed::Key(0x48, true, true)));
        assert_eq!(deed("k Power 1"), None);
    }
    #[test]
    fn a_picture_is_packed_small() {
        // SAFETY: this thread is the test's own.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let px: Vec<u8> = (0..640 * 400u32).flat_map(|i| [(i / 640) as u8, (i % 256) as u8, 90, 255]).collect();
        let b = packed(640, 400, &px).unwrap();
        assert!(b.starts_with(&[0xFF, 0xD8]) && b.len() < px.len() / 10, "{}", b.len());
    }
    #[test]
    fn only_the_number_opens_it() {
        let p = Pad::new(true, || {}).unwrap();
        let ask = |path: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
            c.write_all(format!("GET {path} HTTP/1.1\r\n\r\n").as_bytes()).unwrap();
            let mut b = [0; 40];
            let n = c.read(&mut b).unwrap();
            String::from_utf8_lossy(&b[..n]).into_owned()
        };
        assert!(ask("/").starts_with("HTTP/1.1 404") && ask("/123/see").starts_with("HTTP/1.1 404"));
        assert!(ask(&p.inner.path).starts_with("HTTP/1.1 200"));
    }
    /// How many pictures of a moving screen come in a second, and how large they are.
    #[test]
    #[ignore = "looks at the real screen for some seconds; nothing is kept"]
    fn how_quick_it_is() {
        let p = Pad::new(true, || {}).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
        c.write_all(format!("GET {}/see HTTP/1.1\r\n\r\n", p.inner.path).as_bytes()).unwrap();
        c.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let (began, mut b, mut bytes, mut many) = (Instant::now(), vec![0; 1 << 20], 0, 0);
        while began.elapsed() < Duration::from_secs(4) {
            // The pointer goes round, so that something changes.
            let a = began.elapsed().as_secs_f64() * 6.0;
            act(&Deed::Move(0.5 + a.cos() * 0.05, 0.5 + a.sin() * 0.05), &screen(0).unwrap());
            if let Ok(n) = c.read(&mut b) {
                bytes += n;
                many += b[..n].windows(10).filter(|w| *w == b"image/jpeg").count();
            }
        }
        println!("{} pictures a second, {} KB each", many / 4, bytes / many.max(1) / 1024);
        let at = Instant::now();
        // SAFETY: this thread is the test's own.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (w, h, px) = picture(&screen(0).unwrap()).unwrap();
        let shot = at.elapsed();
        packed(w, h, &px).unwrap();
        println!("{w}x{h}: seen in {} ms, packed in {} ms", shot.as_millis(), (at.elapsed() - shot).as_millis());
    }
}
