//! As much of HTTP as AirDrop uses.
use std::io::{BufRead, Read, Result, Write};

#[derive(Debug, Default)]
pub struct Head {
    pub how: String,
    pub path: String,
    pub long: u64,
    pub chunked: bool,
    /// The other side waits for a word before it sends the body.
    pub waits: bool,
    pub close: bool,
}
pub fn read_head(r: &mut impl BufRead) -> Option<Head> {
    let mut first = String::new();
    r.take(4096).read_line(&mut first).ok().filter(|n| *n > 0)?;
    let mut w = first.split_whitespace();
    let (how, path) = (w.next()?.to_owned(), w.next()?.to_owned());
    Some(Head { how, path, ..fields(r)? })
}
pub fn fields(r: &mut impl BufRead) -> Option<Head> {
    let mut h = Head::default();
    for _ in 0..100 {
        let mut l = String::new();
        r.take(8192).read_line(&mut l).ok().filter(|n| *n > 0)?;
        let Some((k, v)) = l.trim_end().split_once(':') else { return Some(h) };
        match (k.to_ascii_lowercase().as_str(), v.trim()) {
            ("content-length", n) => h.long = n.parse().ok()?,
            ("transfer-encoding", v) => h.chunked = v.eq_ignore_ascii_case("chunked"),
            ("connection", v) => h.close |= v.split(',').any(|s| s.trim().eq_ignore_ascii_case("close")),
            ("expect", v) => h.waits = v.to_ascii_lowercase().starts_with("100"),
            _ => {}
        }
    }
    None
}
/// The body of one message and nothing of the next.
pub struct Body<'a, R: BufRead> {
    from: &'a mut R,
    left: u64,
    chunked: bool,
    over: bool,
    first: bool,
}
impl<'a, R: BufRead> Body<'a, R> {
    pub fn inner(&mut self) -> &mut R {
        self.from
    }
    pub fn new(from: &'a mut R, h: &Head) -> Self {
        let left = if h.chunked { 0 } else { h.long };
        Self { from, left, chunked: h.chunked, over: false, first: true }
    }
}
impl<R: BufRead> Read for Body<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        if self.left == 0 && self.chunked && !self.over {
            let mut l = String::new();
            if !std::mem::take(&mut self.first) {
                self.from.by_ref().take(8).read_line(&mut l)?;
                l.clear();
            }
            self.from.by_ref().take(64).read_line(&mut l)?;
            let n = l.trim().split(';').next().unwrap_or_default();
            self.left = u64::from_str_radix(n, 16).map_err(|_| std::io::ErrorKind::InvalidData)?;
            if self.left == 0 {
                self.over = true;
                self.from.by_ref().take(8).read_line(&mut String::new())?;
            }
        }
        if self.left == 0 {
            return Ok(0);
        }
        let most = b.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.from.read(&mut b[..most])?;
        if n == 0 && most > 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}
/// Each piece with its length before it.
pub struct Chunks<W: Write>(pub W);
impl<W: Write> Write for Chunks<W> {
    fn write(&mut self, b: &[u8]) -> Result<usize> {
        if !b.is_empty() {
            write!(self.0, "{:x}\r\n", b.len())?;
            self.0.write_all(b)?;
            self.0.write_all(b"\r\n")?;
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> Result<()> {
        self.0.flush()
    }
}
impl<W: Write> Chunks<W> {
    pub fn end(mut self) -> Result<()> {
        self.0.write_all(b"0\r\n\r\n")?;
        self.0.flush()
    }
}
