//! Read-only local references and derived previews.
use ol_core::{media::NativeMedia, AppError, AppResult, ErrorCode};
use ol_file::sniff::{self, Group};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
mod cache;
mod preview;
mod wave;
pub use cache::Cache;
pub use preview::{contact_sheet, thumbnail};
pub use wave::waveform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    Image,
    Video,
    Audio,
    Pdf,
    Text,
    Link,
    Other,
    Folder,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    File(PathBuf),
    Link(String),
}
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Facts {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pages: Option<u32>,
    pub seconds: Option<f64>,
    pub codec: Option<String>,
    pub characters: Option<u64>,
    pub bytes: u64,
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Seen {
    pub size: u64,
    pub modified_unix: u64,
    pub sha256_head: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Asset {
    #[serde(default)]
    pub original: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub target: Target,
    pub kind: Kind,
    pub tags: BTreeSet<String>,
    pub collections: BTreeSet<String>,
    pub rating: u8,
    pub note: String,
    pub project_ids: BTreeSet<String>,
    pub added_at: String,
    pub facts: Facts,
    pub seen: Seen,
}
pub fn check(a: &Asset) -> AppResult<()> {
    let valid = match &a.target {
        Target::File(p) if a.kind == Kind::Folder => p.is_absolute(),
        Target::File(p) => {
            a.kind != Kind::Link
                && !p.as_os_str().is_empty()
                && a.seen.sha256_head.len() == 64
                && a.seen.sha256_head.bytes().all(|b| b.is_ascii_hexdigit())
        }
        Target::Link(s) => {
            a.kind == Kind::Link
                && !s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\')
                && s.split_once("://").is_some_and(|(scheme, rest)| {
                    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
                        && rest
                            .split(['/', '?', '#'])
                            .next()
                            .is_some_and(|host| !host.is_empty() && !host.starts_with(':') && !host.contains('@'))
                })
        }
    };
    if !valid
        || a.rating > 5
        || a.title.trim().is_empty()
        || a.id.trim().is_empty()
        || a.facts.seconds.is_some_and(|s| !s.is_finite() || s < 0.)
    {
        return Err(AppError::invalid("자료 정보가 올바르지 않습니다."));
    }
    Ok(())
}
fn io(e: std::io::Error) -> AppError {
    ol_file::output::io(&e)
}
fn seen(p: &Path) -> AppResult<Seen> {
    let m = p.symlink_metadata().map_err(io)?;
    if !m.is_file() {
        return Err(AppError::invalid("파일만 추가할 수 있습니다."));
    }
    let mut h = Sha256::new();
    std::io::copy(&mut File::open(p).map_err(io)?.take(1 << 20), &mut HashWriter(&mut h)).map_err(io)?;
    h.update(m.len().to_le_bytes());
    Ok(Seen {
        size: m.len(),
        modified_unix: m.modified().map_err(io)?.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
        sha256_head: hex(&h.finalize()),
    })
}
struct HashWriter<'a>(&'a mut Sha256);
impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn dimensions(p: &Path) -> AppResult<(u32, u32)> {
    image::ImageReader::open(p)
        .map_err(io)?
        .with_guessed_format()
        .map_err(io)?
        .into_dimensions()
        .map_err(|_| AppError::invalid("이미지를 읽을 수 없습니다."))
}
// Preserve incomplete UTF-8 sequences across reads without retaining whole lines.
fn characters(p: &Path) -> AppResult<Option<u64>> {
    let mut file = File::open(p).map_err(io)?;
    let mut buf = [0; 16384];
    let mut carry = 0;
    let mut count = 0;
    loop {
        let n = file.read(&mut buf[carry..]).map_err(io)?;
        if n == 0 {
            return Ok((carry == 0).then_some(count));
        }
        let end = carry + n;
        let valid = match std::str::from_utf8(&buf[..end]) {
            Ok(_) => end,
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => return Ok(None),
        };
        count += buf[..valid].iter().filter(|&&byte| byte & 0xc0 != 0x80).count() as u64;
        buf.copy_within(valid..end, 0);
        carry = end - valid;
    }
}

fn audio_brand(p: &Path) -> bool {
    let mut b = [0; 12];
    File::open(p).and_then(|mut file| file.read_exact(&mut b)).is_ok() && matches!(&b[8..], b"M4A " | b"M4B " | b"M4P ")
}

pub fn inspect(p: &Path, n: &dyn NativeMedia) -> AppResult<(Kind, Facts, Seen)> {
    let s = seen(p)?;
    let (k, bytes) = sniff::of_file(p)?;
    let mut f = Facts { bytes, ..Default::default() };
    use sniff::Kind as K;
    let kind = match k.group() {
        Group::Image => {
            if k != K::Heic {
                let (w, h) = dimensions(p)?;
                f.width = Some(w);
                f.height = Some(h);
            }
            Kind::Image
        }
        Group::Pdf => {
            f.pages = n.pdf_pages(p).ok().or_else(|| ol_file::pdf::open(p).ok().map(|d| d.get_pages().len() as u32));
            Kind::Pdf
        }
        Group::Text => {
            f.characters = characters(p)?;
            Kind::Text
        }
        Group::Media => {
            let info = n.av_info(p).ok();
            f.seconds = info.as_ref().map(|v| v.seconds).filter(|v| v.is_finite() && *v >= 0.);
            f.codec = match k {
                K::Mp3 => Some("MP3".into()),
                K::Flac => Some("FLAC".into()),
                _ => None,
            };
            if let Some((w, h)) = info.as_ref().and_then(|v| v.video) {
                f.width = Some(w);
                f.height = Some(h);
                Kind::Video
            } else if info.is_none() && (k == K::Matroska || (k == K::Mp4 && !audio_brand(p))) {
                Kind::Video
            } else {
                Kind::Audio
            }
        }
        Group::Other => Kind::Other,
    };
    Ok((kind, f, s))
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum State {
    Unchanged,
    Changed,
    Missing,
}
pub fn state(a: &Asset) -> State {
    match &a.target {
        Target::Link(_) => State::Unchanged,
        Target::File(p) if a.kind == Kind::Folder => {
            if p.is_dir() {
                State::Unchanged
            } else {
                State::Missing
            }
        }
        Target::File(p) => match seen(p) {
            Ok(s) if s == a.seen => State::Unchanged,
            Err(e) if e.code == ErrorCode::NotFound => State::Missing,
            _ => State::Changed,
        },
    }
}
pub fn remap(a: &Asset, old: &Path, new: &Path) -> AppResult<Option<Asset>> {
    let Target::File(path) = &a.target else { return Ok(None) };
    let Ok(tail) = path.strip_prefix(old) else { return Ok(None) };
    if !old.is_absolute()
        || !new.is_absolute()
        || tail.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(AppError::invalid("폴더 경로를 확인하세요."));
    }
    let next = new.join(tail);
    if !next.exists() {
        return Ok(None);
    }
    let root = new.canonicalize().map_err(io)?;
    let next = next.canonicalize().map_err(io)?;
    if !next.starts_with(root) {
        return Err(AppError::invalid("선택한 폴더 밖에 있는 파일입니다."));
    }
    if a.kind == Kind::Folder && next.is_dir() {
        return Ok(Some(Asset { target: Target::File(next), ..a.clone() }));
    }
    relink(a, &next).map(Some)
}
pub fn relink(a: &Asset, p: &Path) -> AppResult<Asset> {
    let s = seen(p)?;
    if !matches!(a.target, Target::File(_)) || s.size != a.seen.size || s.sha256_head != a.seen.sha256_head {
        return Err(AppError::new(ErrorCode::Conflict, "원래 파일과 내용이 다릅니다."));
    }
    Ok(Asset { target: Target::File(p.into()), seen: s, ..a.clone() })
}
pub fn find_moved(assets: &[Asset], folder: &Path) -> Vec<(String, PathBuf)> {
    let mut wanted = BTreeMap::new();
    for a in assets.iter().filter(|a|matches!(&a.target,Target::File(p) if p.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound))){
wanted.entry(a.seen.size).or_insert_with(Vec::new).push(a);}
    let mut out = vec![];
    if wanted.is_empty() {
        return out;
    }
    let mut stack = vec![(folder.to_owned(), 0)];
    let mut left = 20000;
    while let Some((dir, depth)) = stack.pop() {
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = dir.read_dir() else { continue };
        for entry in entries.take(left) {
            left -= 1;
            let Ok(e) = entry else { continue };
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && depth < 3 {
                stack.push((e.path(), depth + 1))
            }
            if !t.is_file() {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if let Some(group) = wanted.get(&m.len()) {
                if let Ok(s) = seen(&e.path()) {
                    for a in group {
                        if s.sha256_head == a.seen.sha256_head {
                            out.push((a.id.clone(), e.path()))
                        }
                    }
                }
            }
        }
        if left == 0 {
            break;
        }
    }
    out.sort();
    out
}
pub fn same_target(assets: &[Asset], target: &Target) -> Option<usize> {
    assets.iter().position(|a| &a.target == target)
}
mod catalog;
pub use catalog::*;
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests;
