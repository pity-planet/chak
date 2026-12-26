//! Text and tables of the older binary HWP 5 format, after Hancom's published description of it.
use super::*;
use flate2::read::DeflateDecoder;

struct Record<'a> {
    tag: u32,
    level: u32,
    data: &'a [u8],
}
const PARA_TEXT: u32 = 67;
const CTRL_HEADER: u32 = 71;
const LIST_HEADER: u32 = 72;
const TABLE: u32 = 77;
/// Password, distribution copy, DRM, certificate encryption, certificate DRM.
const LOCKED: u32 = 0x2 | 0x4 | 0x10 | 0x100 | 0x400;

fn word(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn long(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn records(mut b: &[u8]) -> AppResult<Vec<Record<'_>>> {
    let mut v = vec![];
    while !b.is_empty() {
        let head = long(b, 0).ok_or_else(bad)?;
        let (size, skip) = match head >> 20 {
            0xfff => (long(b, 4).ok_or_else(bad)? as usize, 8),
            n => (n as usize, 4),
        };
        let data = b.get(skip..).and_then(|b| b.get(..size)).ok_or_else(bad)?;
        v.push(Record { tag: head & 0x3ff, level: head >> 10 & 0x3ff, data });
        if v.len() > 2_000_000 {
            return Err(bad());
        }
        b = b.get(skip + size..).unwrap_or_default();
    }
    Ok(v)
}
/// Characters below 32 are controls; most of them take the place of eight characters.
fn text(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let mut out = vec![];
    let mut i = 0;
    while let Some(&c) = units.get(i) {
        let (put, step) = match c {
            10 => (Some(10), 1),
            24 => (Some(45), 1),
            30 | 31 => (Some(32), 1),
            0 | 13 | 25..=29 => (None, 1),
            9 => (Some(9), 8),
            1..=23 => (None, 8),
            _ => (Some(c), 1),
        };
        out.extend(put);
        i += step
    }
    composed(String::from_utf16_lossy(&out).trim_end())
}
struct Open {
    level: u32,
    rows: Vec<Vec<String>>,
    cell: Option<(usize, usize)>,
}
fn put(stack: &mut [Open], s: &str) -> bool {
    let Some(t) = stack.last_mut() else { return false };
    let Some(cell) = t.cell.and_then(|(r, c)| t.rows.get_mut(r)?.get_mut(c)) else { return false };
    if !cell.is_empty() {
        cell.push('\n')
    }
    cell.push_str(s);
    true
}
fn close(stack: &mut Vec<Open>, at: &Place, d: &mut Document) {
    let Some(t) = stack.pop().filter(|t| !t.rows.is_empty()) else { return };
    // A table inside a cell stays with that cell.
    let inside = t.rows.iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n");
    if !put(stack, &inside) {
        d.blocks.push(Block::Table { rows: t.rows, at: at.clone() })
    }
}
fn section(b: &[u8], at: &Place, d: &mut Document) -> AppResult<()> {
    let mut stack: Vec<Open> = vec![];
    for r in records(b)? {
        while stack.last().is_some_and(|t| r.level <= t.level) {
            close(&mut stack, at, d)
        }
        match r.tag {
            CTRL_HEADER if r.data.starts_with(b" lbt") => stack.push(Open { level: r.level, rows: vec![], cell: None }),
            TABLE | LIST_HEADER => {
                let Some(t) = stack.last_mut().filter(|t| r.level == t.level + 1) else { continue };
                if r.tag == TABLE {
                    let (rows, cols) = word(r.data, 4).zip(word(r.data, 6)).ok_or_else(bad)?;
                    if u32::from(rows) * u32::from(cols) > 200_000 {
                        return Err(bad());
                    }
                    t.rows = vec![vec![String::new(); cols.into()]; rows.into()]
                } else if !t.rows.is_empty() {
                    t.cell = word(r.data, 10).zip(word(r.data, 8)).map(|(r, c)| (r.into(), c.into()))
                }
            }
            PARA_TEXT => {
                let s = text(r.data);
                if !s.trim().is_empty() && !put(&mut stack, &s) {
                    d.blocks.push(Block::Paragraph { text: s, at: at.clone() })
                }
            }
            _ => {}
        }
    }
    while !stack.is_empty() {
        close(&mut stack, at, d)
    }
    Ok(())
}
pub(super) fn parse(b: &[u8], d: &mut Document) -> AppResult<()> {
    let mut file = check(cfb::CompoundFile::open(Cursor::new(b)))?;
    let mut stream = |name: &str| -> AppResult<Vec<u8>> {
        let mut v = vec![];
        check(check(file.open_stream(name))?.take(LIMIT + 1).read_to_end(&mut v))?;
        Ok(v)
    };
    let head = stream("/FileHeader")?;
    let flags = long(&head, 36).ok_or_else(bad)?;
    if !head.starts_with(b"HWP Document File") || head.get(35) != Some(&5) {
        return Err(AppError::invalid("한글 5.0보다 오래된 문서입니다. 한글에서 새 형식으로 저장한 뒤 추가하세요."));
    }
    if flags & LOCKED != 0 {
        return Err(AppError::invalid(capability(Protected).why.unwrap_or_default()));
    }
    let mut left = LIMIT;
    for i in 0..1000 {
        let Ok(raw) = stream(&format!("/BodyText/Section{i}")) else {
            return if i > 0 { Ok(()) } else { Err(bad()) };
        };
        let mut data = raw;
        if flags & 1 != 0 {
            let mut open = vec![];
            check(DeflateDecoder::new(data.as_slice()).take(left + 1).read_to_end(&mut open))?;
            data = open
        }
        left = left.checked_sub(data.len() as u64).ok_or_else(bad)?;
        section(&data, &Place { section: Some(format!("BodyText/Section{i}")), ..Place::default() }, d)?
    }
    Err(bad())
}
#[cfg(test)]
pub(super) fn preview(b: &[u8]) -> String {
    let mut file = cfb::CompoundFile::open(Cursor::new(b)).unwrap();
    let mut v = vec![];
    file.open_stream("/PrvText").unwrap().read_to_end(&mut v).unwrap();
    String::from_utf16_lossy(&v.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}
