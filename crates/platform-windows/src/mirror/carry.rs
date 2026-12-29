//! What goes between this computer and the phone without anything installed there. No app may read what was copied on a
//! phone, but a page may when its person pastes into it. So this app opens a page of its own on the phone for a moment and
//! presses for the person. The page is here only for that moment, under an address that is used once, and only for the
//! phone that shows itself here.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

const PAGE: &str = include_str!("carry.html");
/// More of a text than anybody copies.
const TEXT: u64 = 8 << 20;
const FILE: u64 = 8 << 30;

/// What the page is for.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Give(String),
    /// A picture as PNG.
    Picture(Vec<u8>),
    Take,
    Files(Vec<PathBuf>),
    /// The person chooses on the phone what comes here.
    Choose,
    /// A finger holds something and lets it go over the page.
    Drop,
}
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// The page is there and waits for a press.
    Ready,
    Focus,
    Copied,
    Text(String),
    /// What was copied is a picture or a file, which lies here now.
    Pasted(PathBuf),
    File(PathBuf),
    /// One of the files has gone over whole.
    Gone,
    Done,
}
struct Inner {
    what: What,
    path: String,
    only: IpAddr,
    into: PathBuf,
    over: AtomicBool,
}
pub struct Page {
    inner: Arc<Inner>,
    at: SocketAddr,
    pub heard: Receiver<Heard>,
}
impl Page {
    /// Files come into this folder.
    pub fn new(what: What, only: IpAddr, into: PathBuf) -> std::io::Result<Self> {
        let l = TcpListener::bind((if cfg!(test) { "127.0.0.1" } else { "0.0.0.0" }, 0))?;
        let port = l.local_addr()?.port();
        // The address of this computer as the phone sees it. Nothing is sent for that.
        let s = std::net::UdpSocket::bind("0.0.0.0:0")?;
        s.connect((only, 9))?;
        let at = SocketAddr::new(s.local_addr()?.ip(), port);
        let inner = Arc::new(Inner {
            what,
            path: format!("/{}", number() % 9_000_000 + 1_000_000),
            only,
            into,
            over: AtomicBool::new(false),
        });
        let (to, heard) = channel();
        let me = inner.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                if me.over.load(Ordering::SeqCst) {
                    return;
                }
                if c.peer_addr().is_ok_and(|p| p.ip() == me.only) {
                    let (me, to) = (me.clone(), to.clone());
                    std::thread::spawn(move || answer(&me, c, &to));
                }
            }
        });
        Ok(Self { inner, at, heard })
    }
    /// Only digits and signs: those are the same keys in every language the phone may be typing in.
    pub fn address(&self) -> String {
        format!("{}{}", self.at, self.inner.path)
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.inner.over.store(true, Ordering::SeqCst);
        // Wakes the one that listens, so that it ends.
        let _ =
            TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.at.port())), Duration::from_millis(200));
    }
}
/// Digits nobody can guess: the system gives every hasher keys of its own by chance.
fn number() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish() % 9_000_000_000 + 1_000_000_000
}
fn answer(me: &Inner, c: TcpStream, to: &Sender<Heard>) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = c.set_write_timeout(Some(Duration::from_secs(20)));
    let Ok(out) = c.try_clone() else { return };
    let mut r = BufReader::new(c);
    let Some((how, path, long)) = head(&mut r) else { return };
    let Some(rest) = path.strip_prefix(me.path.as_str()).filter(|r| r.is_empty() || r.starts_with('/')) else {
        reply(out, "404 Not Found", "text/plain", &[], 0);
        return;
    };
    let (rest, name) = rest.split_once('?').unwrap_or((rest, ""));
    let ok = |heard: Option<Heard>| {
        if let Some(h) = heard {
            let _ = to.send(h);
        }
        reply(&out, "200 OK", "text/plain", &[], 0);
    };
    match (how.as_str(), rest) {
        ("GET", "" | "/") => {
            // The page may be kept nowhere: it is another one the next time.
            let page = PAGE.replacen("/*WHAT*/null", &words(&me.what), 1);
            reply(&out, "200 OK", "text/html; charset=utf-8", page.as_bytes(), page.len() as u64);
        }
        ("GET", "/picture") => match &me.what {
            What::Picture(p) => reply(&out, "200 OK", "image/png", p, p.len() as u64),
            _ => reply(&out, "404 Not Found", "text/plain", &[], 0),
        },
        ("GET", n) if n.starts_with("/get/") => {
            let What::Files(all) = &me.what else { return };
            let Some(path) = n[5..].parse::<usize>().ok().and_then(|n| all.get(n)) else { return };
            if send(&out, path).is_ok() {
                let _ = to.send(Heard::Gone);
            }
        }
        ("POST", "/ready") => ok(Some(Heard::Ready)),
        ("POST", "/focus") => ok(Some(Heard::Focus)),
        ("POST", "/copied") => ok(Some(Heard::Copied)),
        ("POST", "/done") => ok(Some(Heard::Done)),
        ("POST", "/text") if long <= TEXT => {
            let mut b = Vec::new();
            if r.take(long).read_to_end(&mut b).is_ok() && b.len() as u64 == long {
                ok(Some(Heard::Text(String::from_utf8_lossy(&b).into_owned())));
            }
        }
        ("POST", "/file" | "/pasted") if long <= FILE && matches!(me.what, What::Take | What::Choose | What::Drop) => {
            match take(&mut r, long, &me.into, &plain(name)) {
                Ok(p) => ok(Some(if rest == "/file" { Heard::File(p) } else { Heard::Pasted(p) })),
                Err(_) => reply(&out, "500 Error", "text/plain", &[], 0),
            }
        }
        _ => reply(&out, "404 Not Found", "text/plain", &[], 0),
    }
}
/// How, where, and how much follows.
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
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                long = v.trim().parse().ok()?;
            }
        }
    }
}
fn reply(mut out: impl Write, code: &str, kind: &str, body: &[u8], long: u64) {
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {long}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    );
    let _ = out.write_all(head.as_bytes()).and_then(|()| out.write_all(body)).and_then(|()| out.flush());
}
fn send(mut out: &TcpStream, path: &Path) -> std::io::Result<()> {
    let mut f = std::fs::File::open(path)?;
    let long = f.metadata()?.len();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {long}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        coded(&name)
    );
    out.write_all(head.as_bytes())?;
    std::io::copy(&mut f, &mut out)?;
    out.flush()
}
/// Whole, or not at all: it has its name only once everything has come.
fn take(r: &mut impl Read, long: u64, into: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(into)?;
    let part = into.join(format!(".{}.part", number()));
    let mut f = std::fs::File::create_new(&part)?;
    let done = std::io::copy(&mut r.take(long), &mut f).and_then(|n| {
        if n == long {
            f.sync_all()
        } else {
            Err(std::io::ErrorKind::UnexpectedEof.into())
        }
    });
    drop(f);
    let name = safe(name);
    let (stem, end) = name.rsplit_once('.').filter(|n| !n.0.is_empty()).map_or((&*name, ""), |(a, b)| (a, b));
    let named = |n: u32| {
        let n = if n < 2 { String::new() } else { format!(" ({n})") };
        into.join(if end.is_empty() { format!("{stem}{n}") } else { format!("{stem}{n}.{end}") })
    };
    let moved = done.and_then(|()| {
        // A link to it is refused where something is; a move would put itself in its place.
        for p in (1..1000).map(named) {
            match std::fs::hard_link(&part, &p) {
                Ok(()) => return Ok(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                // A drive without links.
                Err(_) if !p.exists() => return std::fs::copy(&part, &p).map(|_| p),
                Err(_) => {}
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    });
    let _ = std::fs::remove_file(&part);
    moved
}
/// Only a name, and one that Windows takes.
fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let s: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').trim_start_matches('.').chars().take(120).collect::<String>();
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let taken = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    if s.is_empty() || taken {
        format!("iPhone_{s}")
    } else {
        s
    }
}
fn coded(s: &str) -> String {
    let plain = |b: &u8| b.is_ascii_alphanumeric() || b"-._~".contains(b);
    s.as_bytes().iter().map(|b| if plain(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn plain(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let two = s.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(two.unwrap_or(b[i]));
        i += if two.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// For the page, in the words of its language. Nothing in it can end the script it stands in.
fn words(w: &What) -> String {
    let s = |t: &str| {
        let mut out = String::from('"');
        for c in t.chars() {
            match c {
                '"' | '\\' | '<' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out + "\""
    };
    match w {
        What::Give(t) => format!("{{kind:\"give\",text:{}}}", s(t)),
        What::Picture(_) => "{kind:\"give\",picture:true}".into(),
        What::Take => "{kind:\"take\"}".into(),
        What::Choose => "{kind:\"choose\"}".into(),
        What::Drop => "{kind:\"drop\"}".into(),
        What::Files(all) => {
            let n: Vec<_> = all.iter().map(|p| s(&p.file_name().unwrap_or_default().to_string_lossy())).collect();
            format!("{{kind:\"files\",names:[{}]}}", n.join(","))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn ask(p: &Page, how: &str, rest: &str, body: &[u8]) -> (String, Vec<u8>) {
        let mut c = TcpStream::connect(("127.0.0.1", p.at.port())).unwrap();
        let head =
            format!("{how} {}{rest} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", p.inner.path, body.len());
        c.write_all(head.as_bytes()).unwrap();
        c.write_all(body).unwrap();
        let mut all = Vec::new();
        let _ = c.read_to_end(&mut all);
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0);
        (String::from_utf8_lossy(&all[..at]).into_owned(), all.split_off((at + 4).min(all.len())))
    }
    fn page(what: What, into: &Path) -> Page {
        Page::new(what, IpAddr::V4(Ipv4Addr::LOCALHOST), into.into()).unwrap()
    }
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("chak-carry-{name}-{}", number()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_text_goes_over_whole_and_cannot_break_out() {
        let d = folder("a");
        let p = page(What::Give("안녕\n\"</script>\\ 👋".into()), &d);
        assert!(p.address().chars().all(|c| c.is_ascii_digit() || ".:/".contains(c)), "{}", p.address());
        let (_, b) = ask(&p, "GET", "", b"");
        let b = String::from_utf8(b).unwrap();
        assert!(b.contains("안녕\\u000a\\u0022\\u003c/script>\\u005c 👋") && b.matches("</script>").count() == 1);
        ask(&p, "POST", "/copied", b"");
        assert_eq!(p.heard.recv_timeout(Duration::from_secs(5)), Ok(Heard::Copied));
        // Another address says nothing of what is here.
        let mut c = TcpStream::connect(("127.0.0.1", p.at.port())).unwrap();
        c.write_all(b"GET /1 HTTP/1.1\r\n\r\n").unwrap();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        assert!(s.starts_with("HTTP/1.1 404") && s.ends_with("\r\n\r\n"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn files_come_and_go_and_nothing_is_written_over() {
        let d = folder("b");
        let p = page(What::Choose, &d);
        let next = |p: &Page| p.heard.recv_timeout(Duration::from_secs(5)).unwrap();
        for _ in 0..2 {
            assert!(ask(&p, "POST", "/file?..%2F%EC%82%AC%EC%A7%84.txt", b"hello").0.starts_with("HTTP/1.1 200"));
        }
        assert_eq!(next(&p), Heard::File(d.join("사진.txt")));
        assert_eq!(next(&p), Heard::File(d.join("사진 (2).txt")));
        assert_eq!(std::fs::read(d.join("사진 (2).txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "no part is left");
        drop(p);
        let p = page(What::Files(vec![d.join("사진.txt")]), &d);
        let (h, b) = ask(&p, "GET", "/get/0", b"");
        assert!(h.contains("filename*=UTF-8''%EC%82%AC%EC%A7%84.txt") && b == b"hello");
        assert_eq!(next(&p), Heard::Gone);
        // Nothing may be put here through a page that only gives.
        assert!(ask(&p, "POST", "/file?x.txt", b"no").0.starts_with("HTTP/1.1 404"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_name_is_only_a_name() {
        assert_eq!(safe("..\\..\\a<b>.txt"), "a_b_.txt");
        assert_eq!(safe("con.txt"), "iPhone_con.txt");
        assert_eq!(safe("..."), "iPhone_");
    }
    #[test]
    fn only_the_phone_is_answered() {
        let d = folder("c");
        let p = Page::new(What::Take, IpAddr::V4(Ipv4Addr::new(127, 0, 0, 9)), d.clone()).unwrap();
        assert_eq!(ask(&p, "GET", "", b"").0, "");
        let _ = std::fs::remove_dir_all(d);
    }
}
