use super::*;
use std::io::{Seek, SeekFrom};
fn unsupported() -> AppError {
    AppError::unsupported("미리보기를 지원하지 않는 WAV 형식입니다.")
}
fn broken() -> AppError {
    AppError::invalid("WAV 파일을 읽지 못했습니다.")
}
pub fn waveform(p: &Path, buckets: usize) -> AppResult<Vec<f32>> {
    if buckets == 0 || buckets > 1_000_000 {
        return Err(AppError::invalid("미리보기를 만들지 못했습니다."));
    }
    if sniff::of_file(p)?.0 != sniff::Kind::Wav {
        return Err(unsupported());
    }
    let mut r = BufReader::new(File::open(p).map_err(io)?);
    let mut head = [0; 12];
    r.read_exact(&mut head).map_err(io)?;
    let end = 8 + u32::from_le_bytes(head[4..8].try_into().map_err(|_| broken())?) as u64;
    if end > r.get_ref().metadata().map_err(io)?.len() {
        return Err(broken());
    }
    let mut fmt = None;
    while r.stream_position().map_err(io)? + 8 <= end {
        let mut id = [0; 4];
        let mut len = [0; 4];
        r.read_exact(&mut id).map_err(io)?;
        r.read_exact(&mut len).map_err(io)?;
        let len = u32::from_le_bytes(len) as u64;
        let next = r.stream_position().map_err(io)? + len;
        if next > end {
            return Err(broken());
        }
        if &id == b"fmt " && len >= 16 {
            let mut b = [0; 16];
            r.read_exact(&mut b).map_err(io)?;
            let word = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
            let (code, ch, bits) = (word(0), word(2), word(14));
            if !matches!((code, bits), (1, 8 | 16 | 24 | 32) | (3, 32)) {
                return Err(unsupported());
            }
            if ch == 0 || word(12) != ch * (bits / 8) {
                return Err(broken());
            }
            fmt = Some((code, ch, bits / 8));
        }
        if &id == b"data" {
            let (code, ch, width) = fmt.ok_or_else(broken)?;
            let stride = (ch * width) as u64;
            if !len.is_multiple_of(stride) {
                return Err(broken());
            }
            let frames = len / stride;
            let mut peaks = vec![0f32; buckets];
            for frame in 0..frames {
                let index = (frame * buckets as u64 / frames) as usize;
                for _ in 0..ch {
                    let mut b = [0; 4];
                    r.read_exact(&mut b[4 - width..]).map_err(io)?;
                    let sample = if code == 3 {
                        f32::from_le_bytes(b)
                    } else if width == 1 {
                        (b[3] as f32 - 128.) / 128.
                    } else {
                        i32::from_le_bytes(b) as f32 / 2147483648.
                    };
                    if sample.is_finite() {
                        peaks[index] = peaks[index].max(sample.abs().min(1.))
                    }
                }
            }
            return Ok(peaks);
        }
        r.seek(SeekFrom::Start(next + len % 2)).map_err(io)?;
    }
    Err(broken())
}
