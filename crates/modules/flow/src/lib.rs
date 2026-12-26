//! Preview first. The caller authorizes each batch and persists journal intents.
use ol_core::media::NativeMedia;
use ol_core::{AppError, AppResult};
use ol_file::{images, output, sniff};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
mod ops;
pub use ops::*;
#[cfg(test)]
mod tests;
pub mod watch;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    pub on: bool,
    pub conditions: Vec<Condition>,
    pub action: Action,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Condition {
    Extension(Vec<String>),
    NameContains(String),
    Kind(String),
    Mime(String),
    OcrContains(String),
    LargerThan(u64),
    SmallerThan(u64),
    OlderThanDays(u32),
    WrongExtension,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Action {
    Archive,
    Tag {
        label: String,
    },
    Rename {
        template: String,
    },
    MoveTo {
        folder: PathBuf,
    },
    CopyTo {
        folder: PathBuf,
    },
    /// A picture in another format, beside the original.
    ConvertTo {
        format: images::ImageFormat,
    },
}

fn err() -> AppError {
    AppError::internal("사용할 수 없는 폴더나 규칙입니다.")
}
fn io<T>(v: std::io::Result<T>) -> AppResult<T> {
    v.map_err(|e| output::io(&e))
}
fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 1024 != 0 {
            return true;
        }
    }
    m.is_symlink()
}
fn folder(p: &Path) -> AppResult<PathBuf> {
    if !p.is_absolute() || p.parent().is_none() || p.components().any(|x| matches!(x, std::path::Component::ParentDir))
    {
        return Err(err());
    }
    for a in p.ancestors() {
        let m = io(a.symlink_metadata())?;
        if (!m.is_dir() || link(&m)) && !mac_alias(a) {
            return Err(err());
        }
    }
    let c = io(p.canonicalize())?;
    let s = c.to_string_lossy().replace('\\', "/").to_lowercase();
    let s = s.trim_start_matches("//?/");
    if c.parent().is_none()
        || matches!(s, "/users" | "/home" | "/volumes" | "/private" | "/opt")
        || SYSTEM.iter().any(|x| within(s, x))
        || s.split_once(':').is_some_and(|(_, x)| {
            x == "/users"
                || ["/windows", "/program files", "/program files (x86)", "/programdata"].iter().any(|y| within(x, y))
        })
        || std::env::home_dir().and_then(|h| h.canonicalize().ok()).is_some_and(|h| h == c)
    {
        return Err(err());
    }
    Ok(c)
}
/// Places that belong to the system, with everything below them.
const SYSTEM: &[&str] =
    &["/system", "/library", "/applications", "/etc", "/usr", "/bin", "/sbin", "/dev", "/private/etc", "/cores"];
fn within(path: &str, top: &str) -> bool {
    path.strip_prefix(top).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
fn mac_alias(p: &Path) -> bool {
    cfg!(target_os = "macos") && matches!(p.to_str(), Some("/tmp" | "/var"))
}
fn render(t: &str, name: &str, ext: &str, date: &str, n: usize) -> Option<String> {
    let mut out = String::new();
    let mut rest = t;
    while let Some((a, b)) = rest.split_once('{') {
        if a.contains('}') {
            return None;
        }
        out.push_str(a);
        let (k, r) = b.split_once('}')?;
        match k {
            "name" => out.push_str(name),
            "ext" => out.push_str(ext),
            "date" => out.push_str(date),
            "n" => out.push_str(&n.to_string()),
            _ => return None,
        }
        rest = r;
    }
    if rest.contains('}') || t.trim().is_empty() {
        return None;
    }
    out.push_str(rest);
    Some(out)
}
pub fn check(r: &Rule) -> AppResult<()> {
    let src = folder(&r.folder)?;
    if r.conditions
        .iter()
        .any(|c| matches!(c,Condition::Mime(x) if !MIMES.iter().any(|(_,m)|m.eq_ignore_ascii_case(x))))
    {
        return Err(AppError::invalid("지원하는 MIME은 image/png, image/jpeg, image/webp, image/gif, image/bmp, image/tiff, image/heic, application/pdf, application/zip, audio/wav, audio/mpeg, audio/flac, application/ogg, audio/aiff, text/plain입니다."));
    }
    if r.conditions.is_empty()
        || r.conditions.iter().any(|c| match c {
            Condition::OcrContains(x) | Condition::NameContains(x) => x.trim().is_empty(),
            Condition::Extension(v) => v.is_empty() || v.iter().any(|x| x.trim().is_empty()),
            Condition::Kind(k) => {
                !matches!(k.to_ascii_lowercase().as_str(), "image" | "pdf" | "media" | "text" | "other")
            }
            _ => false,
        })
    {
        return Err(err());
    }
    match &r.action {
        Action::Rename { template } => {
            render(template, "a", "txt", "date", 1).ok_or_else(err)?;
        }
        Action::CopyTo { folder: p } | Action::MoveTo { folder: p } => {
            if folder(p)?
                .ancestors()
                .any(|a| a == src || a.to_string_lossy().to_lowercase() == src.to_string_lossy().to_lowercase())
            {
                return Err(err());
            }
        }
        Action::Tag { label } if label.trim().is_empty() || label.chars().count() > 80 => return Err(err()),
        Action::Tag { .. } | Action::Archive | Action::ConvertTo { .. } => {}
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    size: u64,
    time: SystemTime,
    id: (u64, u64),
}
#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    stamp: Stamp,
    rule: Rule,
    original: PathBuf,
}
fn skip(p: &Path) -> bool {
    let Some(n) = p.file_name().and_then(|x| x.to_str()) else { return true };
    let n = n.to_lowercase();
    n.starts_with('.')
        || n.starts_with("~$")
        || [".part", ".tmp", ".download", ".crdownload", ".partial"].iter().any(|x| n.ends_with(x))
}
fn hidden(_m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        _m.file_attributes() & 2 != 0
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::darwin::fs::MetadataExt;
        // Hidden, or in a cloud folder and not downloaded: reading it would fetch it.
        _m.st_flags() & (0x8000 | 0x4000_0000) != 0
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}
fn extension(p: &Path) -> &str {
    p.extension().and_then(|x| x.to_str()).unwrap_or_default()
}
const MIMES: &[(sniff::Kind, &str)] = &[
    (sniff::Kind::Png, "image/png"),
    (sniff::Kind::Jpeg, "image/jpeg"),
    (sniff::Kind::Webp, "image/webp"),
    (sniff::Kind::Gif, "image/gif"),
    (sniff::Kind::Bmp, "image/bmp"),
    (sniff::Kind::Tiff, "image/tiff"),
    (sniff::Kind::Heic, "image/heic"),
    (sniff::Kind::Pdf, "application/pdf"),
    (sniff::Kind::Zip, "application/zip"),
    (sniff::Kind::Wav, "audio/wav"),
    (sniff::Kind::Mp3, "audio/mpeg"),
    (sniff::Kind::Flac, "audio/flac"),
    (sniff::Kind::Ogg, "application/ogg"),
    (sniff::Kind::Aiff, "audio/aiff"),
    (sniff::Kind::Text, "text/plain"),
];
pub fn scan(r: &Rule) -> AppResult<Vec<Candidate>> {
    scan_with(r, |_| Err(AppError::invalid("이 환경에서는 글자를 읽을 수 없습니다.")))
}
pub fn scan_with(r: &Rule, read: impl Fn(&Path) -> AppResult<String>) -> AppResult<Vec<Candidate>> {
    check(r)?;
    let mut v = vec![];
    for item in io(fs::read_dir(&r.folder))? {
        let p = io(item)?.path();
        if skip(&p)
            || p.to_string_lossy().ends_with(".flow-tag.json")
            || (matches!(r.action, Action::Archive) && extension(&p).eq_ignore_ascii_case("tar"))
        {
            continue;
        }
        let Ok(m) = p.symlink_metadata() else { continue };
        if !m.is_file() || link(&m) || hidden(&m) {
            continue;
        }
        let Ok((f, stamp)) = open(&p) else { continue };
        let age = stamp.time.elapsed().unwrap_or_default().as_secs();
        if age < 2 {
            continue;
        }
        let ext = extension(&p).to_lowercase();
        let mut bytes = vec![];
        let turns = if let Action::ConvertTo { format } = &r.action { Some(format.kind()) } else { None };
        if turns.is_some()
            || r.conditions.iter().any(|c| {
                matches!(
                    c,
                    Condition::Mime(_) | Condition::OcrContains(_) | Condition::Kind(_) | Condition::WrongExtension
                )
            })
        {
            io(f.take(8192).read_to_end(&mut bytes))?;
        }
        let kind = sniff::of_bytes(&bytes);
        // Only pictures, and none that already are what they would become.
        if turns.is_some_and(|t| t == kind || kind.group() != sniff::Group::Image) {
            continue;
        }
        use Condition::*;
        if r.conditions.iter().all(|c| match c {
            Extension(v) => v.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(&ext)),
            NameContains(x) => p.file_name().is_some_and(|n| n.to_string_lossy().contains(x)),
            Mime(x) => MIMES.iter().any(|(k, m)| kind == *k && m.eq_ignore_ascii_case(x)),
            OcrContains(_) => kind.group() == sniff::Group::Image,
            Kind(x) => format!("{:?}", kind.group()).eq_ignore_ascii_case(x),
            LargerThan(n) => stamp.size > *n,
            SmallerThan(n) => stamp.size < *n,
            OlderThanDays(n) => age > 86400 * u64::from(*n),
            WrongExtension => wrong(kind, &ext),
        }) {
            if r.conditions.iter().any(|c| matches!(c, OcrContains(_))) {
                let text = read(&p)?;
                if r.conditions.iter().any(|c| matches!(c,OcrContains(x) if !text.contains(x))) {
                    continue;
                }
            }
            v.push(Candidate { original: p.clone(), path: p, stamp, rule: r.clone() });
            if v.len() == 5000 {
                break;
            }
        }
    }
    v.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(v)
}
fn wrong(k: sniff::Kind, e: &str) -> bool {
    use sniff::Kind::*;
    match k {
        Other => false,
        Text => matches!(e, "jpg" | "jpeg" | "png" | "pdf" | "gif" | "zip" | "mp3" | "mp4" | "webp"),
        Jpeg => !matches!(e, "jpg" | "jpeg" | "jpe"),
        Tiff => !matches!(e, "tif" | "tiff"),
        Heic => !matches!(e, "heic" | "heif" | "avif"),
        Zip => !matches!(e, "zip" | "docx" | "xlsx" | "pptx" | "epub" | "jar" | "odt" | "apk"),
        Mp4 => !matches!(e, "mp4" | "mov" | "m4a" | "m4v"),
        Matroska => !matches!(e, "mkv" | "webm" | "mka"),
        Aiff => !matches!(e, "aif" | "aiff"),
        Ogg => !matches!(e, "ogg" | "opus" | "oga" | "ogv"),
        _ => !format!("{k:?}").eq_ignore_ascii_case(e),
    }
}

/// Seconds the user's clock is ahead of UTC at a moment.
#[cfg(unix)]
fn ahead(at: i64) -> i64 {
    // SAFETY: all-zero is a valid `tm`; both pointers are valid for the call.
    unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&at, &mut t).is_null() {
            return 0;
        }
        t.tm_gmtoff
    }
}
#[cfg(windows)]
fn ahead(_: i64) -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut z = TIME_ZONE_INFORMATION::default();
    // SAFETY: a valid out-pointer.
    let now = unsafe { GetTimeZoneInformation(&mut z) };
    // 2 means that daylight time is in force; the rules for the past are left aside.
    let extra = if now == 2 { z.DaylightBias } else { z.StandardBias };
    -60 * i64::from(z.Bias + extra)
}

/// Day in the user's own time zone, as "YYYY-MM-DD".
pub fn local_day(t: SystemTime) -> String {
    let at = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let shift = ahead(at);
    let moved = if shift >= 0 {
        t.checked_add(std::time::Duration::from_secs(shift.unsigned_abs()))
    } else {
        t.checked_sub(std::time::Duration::from_secs(shift.unsigned_abs()))
    };
    date(moved.unwrap_or(t))
}

// Gregorian civil date from UTC days since Unix epoch (Howard Hinnant).
fn date(t: SystemTime) -> String {
    let z = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 / 86400)
        .unwrap_or_else(|e| -(e.duration().as_secs() as i64 / 86400) - 1)
        + 719468;
    let era = z.div_euclid(146097);
    let d = z.rem_euclid(146097);
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let day = d - (365 * y + y / 4 - y / 100);
    let m = (5 * day + 2) / 153;
    let a = day - (153 * m + 2) / 5 + 1;
    let b = if m < 10 { m + 3 } else { m - 9 };
    format!("{:04}-{b:02}-{a:02}", era * 400 + y + i64::from(b <= 2))
}
fn invalid(c: char) -> bool {
    c.is_control() || r#"<>:"/\|?*"#.contains(c)
}
fn valid(s: &str) -> bool {
    let head = s.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    !s.is_empty()
        && s.len() <= 255
        && !s.ends_with([' ', '.'])
        && !s.chars().any(invalid)
        && !matches!(head.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"]
            .iter()
            .any(|x| head.strip_prefix(x).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n)))
}
pub fn suggest_name(title: &str, date: Option<&str>, ext: &str) -> String {
    let clean = |s: &str| s.chars().filter(|c| !invalid(*c)).collect::<String>();
    let ext = clean(ext);
    let ext = ext.trim_matches([' ', '.']);
    let suffix = if ext.is_empty() { String::new() } else { format!(".{}", ext.chars().take(32).collect::<String>()) };
    let prefix = date
        .filter(|s| {
            s.len() == 10
                && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
        })
        .map(|s| format!("{s} "))
        .unwrap_or_default();
    let title = clean(title.lines().next().unwrap_or_default());
    let mut s = format!("{prefix}{}", title.trim_matches([' ', '.']));
    if s.trim() == prefix.trim() {
        s.push_str("문서")
    }
    while s.chars().count() + suffix.chars().count() > 80 || s.len() + suffix.len() > 255 {
        s.pop();
    }
    let mut s = format!("{}{suffix}", s.trim_end_matches([' ', '.']));
    if !valid(&s) {
        s.replace_range(..s.chars().next().map_or(0, char::len_utf8), "_")
    }
    s
}
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    InvalidName,
    Conflict,
    InvalidRule,
}
#[derive(Debug, Clone)]
pub struct Step {
    named_copy: bool,
    pub from: PathBuf,
    pub to: PathBuf,
    pub problem: Option<Problem>,
    pub(crate) candidate: Candidate,
    approved: Option<PathBuf>,
}
impl Step {
    pub fn keep_original(&mut self) {
        self.named_copy = true;
    }

    pub fn state(&self) -> impl Serialize + '_ {
        (&self.candidate.stamp, &self.candidate.rule, &self.to)
    }
}
pub fn plan(r: &Rule, items: &[Candidate]) -> Vec<Step> {
    let mut used = HashSet::new();
    let ok = check(r).is_ok();
    items
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = &c.path;
            let (dir, name) = match &r.action {
                Action::Rename { template } => (
                    &r.folder,
                    render(
                        template,
                        p.file_stem().and_then(|x| x.to_str()).unwrap_or_default(),
                        extension(p),
                        &local_day(c.stamp.time),
                        i + 1,
                    )
                    .unwrap_or_default(),
                ),
                Action::MoveTo { folder } | Action::CopyTo { folder } => {
                    (folder, p.file_name().unwrap_or_default().to_string_lossy().into_owned())
                }
                Action::Archive => (&r.folder, format!("{}.tar", p.file_name().unwrap_or_default().to_string_lossy())),
                Action::Tag { .. } => {
                    (&r.folder, format!("{}.flow-tag.json", p.file_name().unwrap_or_default().to_string_lossy()))
                }
                Action::ConvertTo { format } => {
                    (&r.folder, format!("{}.{}", p.file_stem().unwrap_or_default().to_string_lossy(), format.ext()))
                }
            };
            let mut problem = Some(Problem::Conflict);
            let mut to = dir.clone();
            if !ok || c.rule != *r || c.original != *p {
                problem = Some(Problem::InvalidRule)
            } else if !valid(&name) {
                problem = Some(Problem::InvalidName)
            } else {
                let base = Path::new(&name);
                let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
                for n in 1..=10000 {
                    let s = if n == 1 { name.clone() } else { format!("{stem} ({n}){}", &name[stem.len()..]) };
                    if !valid(&s) {
                        problem = Some(Problem::InvalidName);
                        break;
                    }
                    to = dir.join(&s);
                    if !used.contains(&s.to_lowercase())
                        && to.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                    {
                        used.insert(s.to_lowercase());
                        problem = None;
                        break;
                    }
                }
            }
            Step {
                named_copy: false,
                from: p.clone(),
                approved: problem.is_none().then(|| to.clone()),
                to,
                problem,
                candidate: c.clone(),
            }
        })
        .collect()
}
