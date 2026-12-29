//! Several files as one stream: the old form of `cpio`, pressed with gzip.
use crate::{at, Fault};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use std::io::{BufReader, BufWriter, Read, Write};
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
/// Takes the files out. Half a file is none: each gets its name only once it is whole.
pub fn unpack(packed: impl Read, into: &Path) -> Result<Vec<PathBuf>, Fault> {
    std::fs::create_dir_all(into).map_err(at("folder"))?;
    let mut packed = BufReader::with_capacity(1 << 16, packed);
    let pressed = std::io::BufRead::fill_buf(&mut packed).map_err(at("packed"))?.starts_with(&[0x1f, 0x8b]);
    let mut r: Box<dyn Read> = if pressed { Box::new(GzDecoder::new(packed)) } else { Box::new(packed) };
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
            std::io::copy(&mut r, &mut std::io::sink()).map_err(at("packed"))?;
            return Ok(all);
        }
        if mode & 0o170_000 != 0o100_000 {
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
    let mut out = GzEncoder::new(BufWriter::with_capacity(1 << 16, out), Compression::fast());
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
    out.finish().map_err(at("send"))?.into_inner().map_err(|e| format!("send: {:?}", e.error().kind()))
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
