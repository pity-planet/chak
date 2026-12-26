//! Office documents: reading them, comparing, masking personal data, putting tables together. Originals are only read.
use ol_core::media::{NativeMedia, Progress};
use ol_core::{AppError, AppResult};
use ol_file::{output, pdf, sniff};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
mod analysis;
mod export;
mod hwp;
mod office;
pub mod pii;
pub use analysis::*;
pub use export::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Txt,
    Csv,
    Docx,
    Xlsx,
    Hwpx,
    Hwp,
    Pdf,
    Image,
    Protected,
    Unknown,
}
use Format::*;
/// What can be done with a format, and why something cannot.
#[derive(Debug, serde::Serialize)]
pub struct Capability {
    pub extract: bool,
    pub tables: bool,
    /// The masked copy keeps the format; otherwise only its text can be written out, masked.
    pub redact: bool,
    pub why: Option<&'static str>,
}
pub fn capability(f: Format) -> Capability {
    let why = match f {
        Hwp => Some("내용이 잘못 보이면 한글에서 HWPX 형식으로 저장한 뒤 그 파일을 추가하세요."),
        Pdf => Some("PDF는 직접 지정한 영역만 가립니다."),
        Image => Some("‘이미지 속 글자 인식’을 켜야 읽을 수 있습니다. 가린 사본은 Word 파일로 만듭니다."),
        Protected => Some("암호나 DRM으로 보호된 문서는 열 수 없습니다."),
        Unknown => Some("지원하지 않는 형식입니다."),
        _ => None,
    };
    let extract = !matches!(f, Protected | Unknown);
    Capability { extract, tables: extract && !matches!(f, Txt | Pdf | Image), redact: why.is_none(), why }
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Place {
    pub page: Option<usize>,
    pub section: Option<String>,
    /// Which table of the section, from 1.
    pub table: Option<usize>,
    pub sheet: Option<String>,
    pub row: Option<usize>,
    pub cell: Option<String>,
    pub hidden: bool,
    pub merges: Vec<String>,
    pub hidden_columns: Vec<(usize, usize)>,
}
impl Place {
    /// Where to look in the original, in words.
    pub fn label(&self) -> String {
        let mut v = vec![];
        if let Some(p) = self.page {
            v.push(format!("{p}쪽"))
        }
        if let Some(s) = &self.sheet {
            v.push(format!("시트 “{s}”"))
        } else if let Some(s) = &self.section {
            let end: String = s.chars().filter(char::is_ascii_digit).collect();
            v.push(match s.as_str() {
                s if s.contains("header") => "머리말".into(),
                s if s.contains("footer") => "꼬리말".into(),
                s if s.contains("omment") => "메모".into(),
                s if s.contains("notes") => "각주".into(),
                "word/document.xml" => "본문".into(),
                _ => format!("{}구역", end.parse::<usize>().unwrap_or(0) + 1),
            })
        }
        if let Some(t) = self.table {
            v.push(format!("표 {t}"))
        }
        match (&self.cell, self.row) {
            (Some(c), _) if !c.is_empty() => v.push(c.clone()),
            (_, Some(r)) if self.sheet.is_some() || self.table.is_some() => v.push(format!("{r}행")),
            (_, Some(r)) => v.push(format!("{r}번째 줄")),
            _ => {}
        }
        if self.hidden {
            v.push("(숨김)".into())
        }
        v.join(" ")
    }
}
#[derive(Debug, Clone)]
pub enum Block {
    Paragraph { text: String, at: Place },
    Table { rows: Vec<Vec<String>>, at: Place },
}
#[derive(Debug, Clone)]
pub struct Document {
    pub format: Format,
    pub blocks: Vec<Block>,
    pub warnings: Vec<String>,
}
/// macOS often spells Hangul in separate letters, above all in file names. Everything is compared, and written, composed.
pub fn composed(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect()
}
fn bad() -> AppError {
    AppError::invalid("문서가 손상되었거나 너무 커서 열 수 없습니다.")
}
fn check<T, E>(r: Result<T, E>) -> AppResult<T> {
    r.map_err(|_| bad())
}
const LIMIT: u64 = 300_000_000;
fn validate_path(p: &Path) -> AppResult<()> {
    for a in p.ancestors().filter(|a| !a.as_os_str().is_empty()) {
        // macOS exposes the system temporary directory through these aliases.
        #[cfg(target_os = "macos")]
        if a == Path::new("/var") || a == Path::new("/tmp") {
            continue;
        }
        if a.symlink_metadata().map_err(|e| output::io(&e))?.is_symlink() {
            return Err(bad());
        }
    }
    Ok(())
}
fn read(p: &Path) -> AppResult<Vec<u8>> {
    validate_path(p)?;
    let m = p.symlink_metadata().map_err(|e| output::io(&e))?;
    if !m.is_file() || m.len() > LIMIT {
        return Err(bad());
    }
    let mut b = vec![];
    check(fs::File::open(p).map_err(|e| output::io(&e))?.take(LIMIT + 1).read_to_end(&mut b))?;
    if b.len() as u64 != m.len() {
        return Err(bad());
    }
    Ok(b)
}
type Parts = Map<String, Vec<u8>>;
fn unpack(b: &[u8]) -> AppResult<Option<Parts>> {
    let mut z = check(ZipArchive::new(Cursor::new(b)))?;
    if z.len() > 10000 {
        return Err(bad());
    }
    let mut parts = Map::new();
    let mut remaining = LIMIT;
    for i in 0..z.len() {
        let f = check(z.by_index_raw(i))?;
        if f.encrypted() {
            return Ok(None);
        }
        let n = check(f.name())?.into_owned();
        if n.starts_with(['/', '\\'])
            || n.contains([':', '\0'])
            || n.split(['/', '\\']).any(|s| s == "..")
            || f.is_symlink()
            || f.size() > remaining
            || f.size() > f.compressed_size().saturating_mul(200)
        {
            return Err(bad());
        }
        let size = f.size();
        drop(f);
        let mut data = vec![];
        check(check(z.by_index(i))?.take(size + 1).read_to_end(&mut data))?;
        if data.len() as u64 != size || parts.insert(n, data).is_some() {
            return Err(bad());
        }
        remaining -= size;
    }
    Ok(Some(parts))
}
fn decode(b: &[u8]) -> Option<String> {
    use encoding_rs::*;
    let (enc, skip) = Encoding::for_bom(b).unwrap_or_else(|| {
        let pair = b.as_chunks::<2>().0.iter().take(128);
        let zeros = |i| pair.clone().filter(|v| v.get(i) == Some(&0)).count();
        (
            if zeros(1) > zeros(0) {
                UTF_16LE
            } else if zeros(0) > zeros(1) {
                UTF_16BE
            } else if std::str::from_utf8(b).is_ok() {
                UTF_8
            } else {
                EUC_KR
            },
            0,
        )
    });
    let s = enc.decode_without_bom_handling_and_without_replacement(b.get(skip..)?)?;
    (!s.chars().any(|c| c.is_control() && !c.is_whitespace())).then(|| s.into_owned())
}
fn contains(b: &[u8], needle: &[u8]) -> bool {
    b.windows(needle.len()).any(|w| w == needle)
}
fn load(p: &Path) -> AppResult<(Format, String, Parts)> {
    load_as(p, Encoding::Auto)
}
#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Auto,
    Utf8,
    Korean,
}
fn load_as(p: &Path, encoding: Encoding) -> AppResult<(Format, String, Parts)> {
    let b = read(p)?;
    let mut parts = Map::new();
    let mut s = String::new();
    let f = if b.starts_with(b"PK\x03\x04") {
        if let Some(a) = unpack(&b)? {
            parts = a;
            if parts.keys().any(|k| k.to_ascii_lowercase().ends_with("vbaproject.bin")) {
                return Err(AppError::invalid("매크로가 포함된 문서는 지원하지 않습니다."));
            }
            if parts.iter().any(|(k, v)| {
                k.ends_with("manifest.xml") && contains(v, b"encryption-data")
                    || k.ends_with("EncryptedPackage")
                    || k.contains("DRMInfo")
            }) {
                Protected
            } else if parts.contains_key("word/document.xml") {
                Docx
            } else if parts.contains_key("xl/workbook.xml") {
                Xlsx
            } else if parts.keys().any(|k| k.starts_with("Contents/section") && k.ends_with(".xml"))
                || parts.get("mimetype").is_some_and(|v| v == b"application/hwp+zip")
            {
                Hwpx
            } else {
                Unknown
            }
        } else {
            Protected
        }
    } else if b.starts_with(b"\xd0\xcf\x11\xe0") || b.starts_with(b"HWP Document File") {
        let wide = |t: &str| contains(&b, &t.bytes().flat_map(|c| [c, 0]).collect::<Vec<_>>());
        if wide("EncryptedPackage") || wide("EncryptionInfo") || wide("DRMContent") {
            Protected
        } else if let Some(i) = b.windows(17).position(|w| w == b"HWP Document File") {
            if b.get(i + 36).is_some_and(|v| v & 0x16 != 0) || b.get(i + 37).is_some_and(|v| v & 5 != 0) {
                Protected
            } else {
                Hwp
            }
        } else if wide("FileHeader") {
            Hwp
        } else {
            Unknown
        }
    } else if matches!(sniff::of_bytes(&b), sniff::Kind::Pdf) {
        if contains(&b, b"/Encrypt") || pdf::open(p).is_err_and(|e| e.code == ol_core::ErrorCode::SecurityDenied) {
            Protected
        } else {
            Pdf
        }
    } else if sniff::of_bytes(&b).group() == sniff::Group::Image {
        Image
    } else if b.len() > 32_000_000 {
        return Err(bad());
    } else if let Some(t) = match encoding {
        Encoding::Auto => decode(&b),
        other => {
            let codec = if matches!(other, Encoding::Utf8) { encoding_rs::UTF_8 } else { encoding_rs::EUC_KR };
            Some(
                codec
                    .decode_without_bom_handling_and_without_replacement(&b)
                    .ok_or_else(|| AppError::invalid("글자를 읽을 수 없습니다. ‘글자 인코딩’을 바꿔 보세요."))?
                    .trim_start_matches('\u{feff}')
                    .to_owned(),
            )
        }
    } {
        s = composed(&t);
        if s.lines().next().is_some_and(|l| l.contains(',')) { Csv } else { Txt }
    } else {
        Unknown
    };
    Ok((f, s, parts))
}
pub fn detect(path: &Path) -> AppResult<Format> {
    Ok(load(path)?.0)
}
fn csv(s: &str) -> AppResult<Vec<Vec<String>>> {
    let mut rows = vec![];
    let mut row = vec![];
    let mut field = String::new();
    let mut q = false;
    let mut it = s.chars().peekable();
    let mut cells = 0;
    while let Some(c) = it.next() {
        match c {
            '"' if q && it.peek() == Some(&'"') => {
                it.next();
                field.push(c)
            }
            '"' if q || field.is_empty() => q = !q,
            ',' | '\r' | '\n' if !q => {
                cells += 1;
                if cells > 2_000_000 {
                    return Err(bad());
                }
                row.push(std::mem::take(&mut field));
                if c != ',' {
                    if c == '\r' && it.peek() == Some(&'\n') {
                        it.next();
                    }
                    rows.push(std::mem::take(&mut row))
                }
            }
            _ => field.push(c),
        }
    }
    if q {
        return Err(bad());
    }
    if !row.is_empty() || !field.is_empty() || s.ends_with("\"\"") {
        row.push(field);
        rows.push(row)
    }
    Ok(rows)
}
pub fn extract(p: &Path) -> AppResult<Document> {
    extract_as(p, Encoding::Auto)
}
fn extract_as(p: &Path, encoding: Encoding) -> AppResult<Document> {
    let (format, s, parts) = load_as(p, encoding)?;
    let mut d = Document { format, blocks: vec![], warnings: vec![] };
    if !capability(format).extract {
        return Err(AppError::invalid(capability(format).why.unwrap_or_default()));
    }
    match format {
        Txt => {
            if s.lines().count() > 500000 {
                return Err(bad());
            }
            for (i, t) in s.lines().enumerate() {
                d.blocks.push(Block::Paragraph { text: t.into(), at: Place { row: Some(i + 1), ..Place::default() } })
            }
        }
        Csv => d.blocks.push(Block::Table { rows: csv(&s)?, at: Place { row: Some(1), ..Place::default() } }),
        Hwp => hwp::parse(&read(p)?, &mut d)?,
        Pdf | Image => return Err(AppError::invalid("이 운영체제에서는 읽을 수 없는 형식입니다.")),
        _ => office::parse(&parts, &mut d)?,
    }
    number(&mut d);
    Ok(d)
}
/// Counts paragraphs and tables within each part, so that a place can be found again.
fn number(d: &mut Document) {
    let mut seen: Map<(Option<String>, bool), usize> = Map::new();
    for b in &mut d.blocks {
        let table = matches!(b, Block::Table { .. });
        let (Block::Paragraph { at, .. } | Block::Table { at, .. }) = b;
        if at.section.is_none() || at.cell.is_some() {
            continue;
        }
        let n = seen.entry((at.section.clone(), table)).or_default();
        *n += 1;
        if table { at.table = Some(*n) } else { at.row = Some(*n) }
    }
}
/// Like `extract`, and also PDFs and pictures through the operating system. Reading letters from a picture has to be
/// asked for, and happens on this computer.
pub fn extract_with(p: &Path, native: &dyn NativeMedia, letters: bool, progress: &dyn Progress) -> AppResult<Document> {
    extract_batch(p, native, letters, progress, Encoding::Auto)
}
pub fn extract_batch(
    p: &Path,
    native: &dyn NativeMedia,
    letters: bool,
    progress: &dyn Progress,
    encoding: Encoding,
) -> AppResult<Document> {
    let format = detect(p)?;
    if !matches!(format, Pdf | Image) {
        return extract_as(p, encoding);
    }
    let mut d = Document { format, blocks: vec![], warnings: vec![] };
    let pages = if format == Pdf { native.pdf_pages(p)?.min(2000) } else { 1 };
    let mut blank = vec![];
    for n in 0..pages {
        progress.check()?;
        progress.report(f64::from(n) / f64::from(pages));
        let mut text = if format == Pdf { native.pdf_text(p, n)? } else { String::new() };
        if text.trim().is_empty() {
            if letters {
                let picture =
                    if format == Pdf { native.render_pdf_page(p, n, 2600)? } else { native.decode_image(p)? };
                text = native.letters(&picture)?;
                d.warnings.push(format!("{}쪽은 이미지에서 글자를 인식했으므로 틀릴 수 있습니다.", n + 1))
            } else {
                blank.push((n + 1).to_string())
            }
        }
        for (i, line) in composed(&text).lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            let at = Place { page: Some(n as usize + 1), row: Some(i + 1), ..Place::default() };
            d.blocks.push(Block::Paragraph { text: line.trim_end().into(), at })
        }
    }
    if !blank.is_empty() {
        d.warnings.push(format!("글자가 없는 쪽: {}. ‘이미지 속 글자 인식’을 켜면 읽을 수 있습니다.", blank.join(", ")))
    }
    Ok(d)
}
pub use office::{Redacted, redact, redact_as_text, redact_encoded, selective};
mod raster;
#[cfg(test)]
mod tests;

pub use raster::raster;

#[derive(Default)]
pub struct ReadBatch {
    pub docs: Map<u64, Document>,
    pub errors: Map<u64, String>,
}
impl ReadBatch {
    pub fn read(&mut self, id: u64, retry: Option<u64>, load: impl FnOnce() -> AppResult<Document>) {
        if self.docs.contains_key(&id) || retry.is_some_and(|n| n != id) {
            return;
        }
        match load() {
            Ok(d) => {
                self.errors.remove(&id);
                self.docs.insert(id, d);
            }
            Err(e) => {
                self.errors.insert(id, e.message);
            }
        }
    }
}
