//! Several files as one stream: the old form of `cpio`, pressed with gzip.
use crate::{at, Fault};
use flate2::{read::GzDecoder, read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const END: &str = "TRAILER!!!";
/// Only the last part of a name, and nothing Windows would read as something else.
pub fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or_default();
    let fine = |c: char| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c };
    let s: String = last.chars().map(fine).take(180).collect();
    let s = s.trim_end_matches(['.', ' ']).to_owned();
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
    if s.is_empty() || device {
        format!("_{s}")
    } else {
        s
    }
}
fn free(into: &Path, name: &str) -> PathBuf {
    let (stem, end) = name.rsplit_once('.').filter(|s| !s.0.is_empty()).map_or((name, None), |(a, b)| (a, Some(b)));
    (1..)
        .map(|n| match (n, end) {
            (1, _) => into.join(name),
            (n, Some(e)) => into.join(format!("{stem} {n}.{e}")),
            (n, None) => into.join(format!("{stem} {n}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| into.join(name))
}
fn number(b: &[u8], base: u32) -> Result<u64, Fault> {
    let s = std::str::from_utf8(b).map_err(at("packed"))?;
    u64::from_str_radix(s.trim(), base).map_err(at("packed"))
}
/// The stream as Apple's devices of today press it: blocks, each with its length before it. The highest bit of that says
/// that the block is as it was, otherwise it is pressed by itself.
struct Blocks<R: BufRead> {
    from: R,
    now: Vec<u8>,
    at: usize,
}
/// Larger than any block that was ever seen.
const BLOCK: usize = 64 << 20;
impl<R: BufRead> Read for Blocks<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.now.len() {
            if self.from.fill_buf()?.is_empty() {
                return Ok(0);
            }
            let mut long = [0u8; 4];
            self.from.read_exact(&mut long)?;
            let (plain, long) = (long[0] & 0x80 != 0, (u32::from_be_bytes(long) & 0x7fff_ffff) as usize);
            if long > BLOCK {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            (self.now, self.at) = (Vec::new(), 0);
            let mut part = (&mut self.from).take(long as u64);
            if plain {
                part.read_to_end(&mut self.now)?;
            } else {
                ZlibDecoder::new(&mut part).take(BLOCK as u64 + 1).read_to_end(&mut self.now)?;
                std::io::copy(&mut part, &mut std::io::sink())?;
            }
            if part.limit() > 0 || self.now.len() > BLOCK {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        let n = b.len().min(self.now.len() - self.at);
        b[..n].copy_from_slice(&self.now[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
/// The same the other way.
struct Press<W: Write> {
    to: W,
    held: Vec<u8>,
}
impl<W: Write> Press<W> {
    fn out(&mut self) -> std::io::Result<()> {
        if self.held.is_empty() {
            return Ok(());
        }
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        z.write_all(&self.held)?;
        let small = z.finish()?;
        let (mark, block) = if small.len() < self.held.len() { (0, &small) } else { (0x8000_0000, &self.held) };
        self.to.write_all(&(u32::try_from(block.len()).unwrap_or(0) | mark).to_be_bytes())?;
        self.to.write_all(block)?;
        self.held.clear();
        Ok(())
    }
}
impl<W: Write> Write for Press<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let n = b.len().min((16 << 10) - self.held.len());
        self.held.extend_from_slice(&b[..n]);
        if self.held.len() == 16 << 10 {
            self.out()?;
        }
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}
/// Takes the files out. Half a file is none: each gets its name only once it is whole.
pub fn unpack(packed: impl Read, into: &Path) -> Result<Vec<PathBuf>, Fault> {
    std::fs::create_dir_all(into).map_err(at("folder"))?;
    let mut packed = BufReader::with_capacity(1 << 16, packed);
    let begin = packed.fill_buf().map_err(at("packed"))?;
    let (pressed, bare) = (begin.starts_with(&[0x1f, 0x8b]), begin.starts_with(b"0707"));
    let mut r: Box<dyn Read> = if pressed {
        Box::new(GzDecoder::new(packed))
    } else if bare {
        Box::new(packed)
    } else {
        Box::new(Blocks { from: packed, now: Vec::new(), at: 0 })
    };
    let mut all = Vec::new();
    loop {
        let mut kind = [0u8; 6];
        r.read_exact(&mut kind).map_err(at("packed"))?;
        // Two forms: the old one in octal, and the newer one in hexadecimal with gaps to a multiple of four.
        let (mode, name_long, long, gaps, head) = match &kind {
            b"070707" => {
                let mut h = [0u8; 70];
                r.read_exact(&mut h).map_err(at("packed"))?;
                (number(&h[12..18], 8)?, number(&h[53..59], 8)?, number(&h[59..70], 8)?, false, 76)
            }
            b"070701" | b"070702" => {
                let mut h = [0u8; 104];
                r.read_exact(&mut h).map_err(at("packed"))?;
                (number(&h[8..16], 16)?, number(&h[88..96], 16)?, number(&h[48..56], 16)?, true, 110)
            }
            _ => return Err("packed in a way that is not known".into()),
        };
        if name_long > 4096 {
            return Err("a name that is too long".into());
        }
        let gap = |n: u64| if gaps { (4 - n % 4) % 4 } else { 0 };
        let skip =
            |r: &mut Box<dyn Read>, n: u64| std::io::copy(&mut r.take(n), &mut std::io::sink()).map_err(at("packed"));
        let mut name = vec![0u8; name_long as usize];
        r.read_exact(&mut name).map_err(at("packed"))?;
        skip(&mut r, gap(head + name_long))?;
        let name = String::from_utf8_lossy(&name).trim_end_matches('\0').to_owned();
        if name == END {
            // The rest belongs to it: the line is used again afterwards.
            // An iPhone does not always say that it is over, so a line that falls silent now is no fault.
            let _ = std::io::copy(&mut r, &mut std::io::sink());
            return Ok(all);
        }
        // What Apple's devices note beside a file for each other is no file of the person.
        let last = name.rsplit('/').next().unwrap_or_default();
        if mode & 0o170_000 != 0o100_000 || last.starts_with("._") || last == ".DS_Store" {
            skip(&mut r, long + gap(long))?;
            continue;
        }
        let half = into.join(format!(".chak-{}-{}.part", std::process::id(), all.len()));
        let copy = std::fs::File::create(&half).and_then(|f| {
            let mut f = BufWriter::new(f);
            let n = std::io::copy(&mut (&mut r).take(long), &mut f)?;
            f.flush()?;
            if n == long {
                Ok(())
            } else {
                Err(std::io::ErrorKind::UnexpectedEof.into())
            }
        });
        let to = free(into, &plain(&name));
        if let Err(e) = copy.and_then(|()| std::fs::rename(&half, &to)) {
            let _ = std::fs::remove_file(&half);
            return Err(format!("file: {:?}", e.kind()));
        }
        all.push(to);
        skip(&mut r, gap(long))?;
    }
}
fn head(out: &mut impl Write, name: &str, n: usize, mode: u32, long: u64) -> std::io::Result<()> {
    if long > 0o77_777_777_777 {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    let ino = (n + 1) & 0o777_777;
    write!(out, "070707{:06o}{ino:06o}{mode:06o}{:06o}{:06o}{:06o}{:06o}", 0, 0, 0, 1, 0)?;
    write!(out, "{:011o}{:06o}{long:011o}{name}\0", 0, name.len() + 1)
}
pub fn pack<W: Write>(out: W, files: &[PathBuf]) -> Result<W, Fault> {
    let mut out = Press { to: BufWriter::with_capacity(1 << 16, out), held: Vec::with_capacity(16 << 10) };
    // First the folder they lie in, as an iPhone does it.
    head(&mut out, ".", files.len() + 1, 0o040_755, 0).map_err(at("send"))?;
    for (n, p) in files.iter().enumerate() {
        let mut f = std::fs::File::open(p).map_err(at("file"))?;
        let long = f.metadata().map_err(at("file"))?.len();
        let name = format!("./{}", p.file_name().unwrap_or_default().to_string_lossy());
        head(&mut out, &name, n, 0o100_644, long).map_err(at("send"))?;
        let went = std::io::copy(&mut (&mut f).take(long), &mut out).map_err(at("send"))?;
        if went != long {
            return Err("a file became shorter meanwhile".into());
        }
    }
    head(&mut out, END, files.len(), 0, 0).map_err(at("send"))?;
    out.out().map_err(at("send"))?;
    out.to.into_inner().map_err(|e| format!("send: {:?}", e.error().kind()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_cannot_lead_anywhere() {
        assert_eq!(plain("../../Windows/evil.exe"), "evil.exe");
        assert_eq!(plain(r"C:\a\b?.txt"), "b_.txt");
        assert_eq!((plain(".."), plain("nul.txt"), plain("a. ")), ("_".into(), "_nul.txt".into(), "a".into()));
    }
}
