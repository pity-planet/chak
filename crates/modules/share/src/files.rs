//! Files and folders on their way from one computer to the other. What arrives is first put together out of sight, and
//! only takes its place when all of it is there. Nothing is ever replaced, and no name can lead out of the folder.

use crate::random;
use ol_core::{AppError, AppResult, ErrorCode};
use ol_remote::wire::{self, Receiver, Sender, RAW};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

const MOST: usize = 200_000;
/// Beginning of the folder in which files are put together.
pub const UNFINISHED: &str = ".chak-받는 중-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Out,
    In,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: u64,
    pub way: Way,
    /// The other computer.
    pub peer: String,
    pub peer_name: String,
    /// The first name; `count` tells how many files there are.
    pub name: String,
    pub count: usize,
    pub bytes: u64,
    pub done: u64,
    /// waiting, moving, done, failed, stopped
    pub state: &'static str,
    pub message: Option<String>,
    /// They were copied, not sent.
    pub clip: bool,
    #[serde(skip)]
    pub made: Vec<PathBuf>,
}

/// What is about to come. Said first, so that the other side can say no.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    /// The first few things as they were chosen.
    pub names: Vec<String>,
    /// How many things were chosen, and how many files that makes.
    pub things: usize,
    pub files: usize,
    pub bytes: u64,
    /// For the clipboard over there instead of its folder. Left out when it is not so: versions from before do not know it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clip: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Next {
    /// Parts of the way below the inbox. Empty: that was all.
    path: Vec<String>,
    folder: bool,
    size: u64,
    changed: u64,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Default)]
pub struct Moving {
    pub done: AtomicU64,
    pub stop: AtomicBool,
}
impl Moving {
    fn go_on(&self) -> AppResult<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::Cancelled, "그만두었습니다."));
        }
        Ok(())
    }
}

pub struct Item {
    path: Vec<String>,
    from: PathBuf,
    folder: bool,
    size: u64,
    changed: u64,
}

fn io(e: &std::io::Error) -> AppError {
    match e.kind() {
        std::io::ErrorKind::NotFound => AppError::new(ErrorCode::NotFound, "파일이 없어졌습니다."),
        std::io::ErrorKind::PermissionDenied => {
            AppError::new(ErrorCode::PermissionDenied, "파일에 접근할 수 없습니다.")
        }
        std::io::ErrorKind::StorageFull => AppError::new(ErrorCode::Conflict, "저장 공간이 부족합니다."),
        _ => AppError::internal("파일을 읽거나 쓰지 못했습니다."),
    }
}

/// Everything that belongs to the chosen things. Links are left out: they lead somewhere else over there.
pub fn collect(paths: &[PathBuf]) -> AppResult<(Offer, Vec<Item>)> {
    collect_within(paths, MOST, u64::MAX)
}
/// Stops as soon as it is more than that.
pub fn collect_within(paths: &[PathBuf], most: usize, largest: u64) -> AppResult<(Offer, Vec<Item>)> {
    let mut bytes = 0_u64;
    let mut items: Vec<Item> = Vec::new();
    let mut todo: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let named = |p: &Path| p.file_name().map(|n| n.to_string_lossy().nfc().collect::<String>());
    for p in paths.iter().rev() {
        todo.push((p.clone(), vec![named(p).ok_or_else(|| AppError::invalid("보낼 수 없는 항목입니다."))?]));
    }
    while let Some((from, path)) = todo.pop() {
        let m = from.symlink_metadata().map_err(|e| io(&e))?;
        let changed = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        if m.is_dir() {
            for e in from.read_dir().map_err(|e| io(&e))? {
                let e = e.map_err(|e| io(&e))?;
                let name = e.file_name().to_string_lossy().nfc().collect::<String>();
                if name != ".DS_Store" {
                    todo.push((e.path(), [path.clone(), vec![name]].concat()));
                }
            }
            items.push(Item { path, from, folder: true, size: 0, changed });
        } else if m.is_file() {
            bytes = bytes.saturating_add(m.len());
            items.push(Item { path, from, folder: false, size: m.len(), changed });
        }
        if items.len() > most || bytes > largest {
            return Err(AppError::invalid("파일이 너무 많습니다. 압축해서 보내세요."));
        }
    }
    let files = items.iter().filter(|i| !i.folder).count();
    if items.is_empty() {
        return Err(AppError::invalid("보낼 파일이 없습니다."));
    }
    let names = paths.iter().filter_map(|p| named(p)).take(5).collect();
    let offer = Offer { names, things: paths.len(), files, bytes, clip: false };
    Ok((offer, items))
}

pub fn send(tx: &Sender<impl Write>, rx: &mut Receiver<impl Read>, items: &[Item], m: &Moving) -> AppResult<()> {
    let mut room = vec![0; RAW];
    for i in items {
        m.go_on()?;
        // Opened before it is announced, so a file that has gone does not end up half there.
        let file = if i.folder { None } else { Some(File::open(&i.from).map_err(|e| io(&e))?) };
        tx.send(&Next { path: i.path.clone(), folder: i.folder, size: i.size, changed: i.changed })?;
        let Some(mut file) = file else { continue };
        let mut left = i.size;
        while left > 0 {
            m.go_on()?;
            let most = left.min(RAW as u64) as usize;
            let n = file.read(&mut room[..most]).map_err(|e| io(&e))?;
            if n == 0 {
                return Err(AppError::new(ErrorCode::Conflict, "보내는 동안 파일이 바뀌었습니다."));
            }
            tx.send_bytes(&room[..n])?;
            left -= n as u64;
            m.done.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    tx.send(&Next { path: Vec::new(), folder: false, size: 0, changed: 0 })?;
    let a: Answer = rx.read()?;
    if a.ok {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::Conflict,
            a.message.unwrap_or_else(|| "상대 기기에서 저장하지 못했습니다.".into()),
        ))
    }
}

/// A name every system accepts, and that is only a name.
pub fn safe_name(name: &str) -> String {
    let clean: String =
        name.nfc().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).take(200).collect();
    let clean = clean.trim().trim_end_matches('.').trim_end();
    if clean.is_empty() {
        return "이름 없음".into();
    }
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    let mut out = if device { format!("_{clean}") } else { clean.to_owned() };
    // Names are counted in bytes on some disks.
    while out.len() > 240 {
        let (stem, ext) =
            out.rsplit_once('.').filter(|(_, e)| e.len() < 20).map_or((out.as_str(), None), |(s, e)| (s, Some(e)));
        let mut s = stem.to_owned();
        s.pop();
        out = ext.map_or(s.clone(), |e| format!("{s}.{e}"));
    }
    out
}
fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.').filter(|(s, _)| !s.is_empty()) {
        _ if n < 2 => name.to_owned(),
        Some((stem, ext)) => format!("{stem} {n}.{ext}"),
        None => format!("{name} {n}"),
    }
}

/// The folder things are put together in; it goes away again whatever happens.
struct Unfinished(PathBuf);
impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// What an interrupted run has left. Only ours, and only when nobody can be writing to it any more.
pub fn sweep(inbox: &Path) {
    let old = |e: &fs::DirEntry| {
        let still = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        still.is_some_and(|d| d > Duration::from_secs(86_400))
    };
    for e in inbox.read_dir().into_iter().flatten().flatten() {
        let ours = e.file_name().to_string_lossy().starts_with(UNFINISHED);
        if ours && e.file_type().is_ok_and(|t| t.is_dir()) && old(&e) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

pub fn receive(rx: &mut Receiver<impl Read>, offer: &Offer, inbox: &Path, m: &Moving) -> AppResult<Vec<PathBuf>> {
    let id: [u8; 6] = random()?;
    let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
    fs::create_dir_all(inbox).map_err(|e| io(&e))?;
    let room = Unfinished(inbox.join(format!("{UNFINISHED}{id}")));
    fs::create_dir(&room.0).map_err(|e| io(&e))?;
    let (mut roots, mut count, mut left) = (Vec::<(String, String)>::new(), 0, offer.bytes);
    loop {
        m.go_on()?;
        let next: Next = rx.read()?;
        let Some((first, below)) = next.path.split_first() else { break };
        count += 1;
        if count > MOST || next.path.len() > 64 || next.size > left {
            return Err(wire::refused(()));
        }
        // Two different names may become the same one here; then the second gets a number.
        let root = match roots.iter().find(|(n, _)| n == first) {
            Some((_, r)) if !below.is_empty() => r.clone(),
            _ => {
                let safe = safe_name(first);
                let r = free(&room.0, &safe);
                roots.push((first.clone(), r.clone()));
                r
            }
        };
        let mut to = room.0.join(root);
        below.iter().for_each(|p| to.push(safe_name(p)));
        if next.folder {
            fs::create_dir_all(&to).map_err(|e| io(&e))?;
            continue;
        }
        if let Some(up) = to.parent() {
            fs::create_dir_all(up).map_err(|e| io(&e))?;
        }
        if to.exists() {
            let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let up = to.parent().unwrap_or(&room.0).to_owned();
            to = up.join(free(&up, &name));
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&to).map_err(|e| io(&e))?;
        let mut rest = next.size;
        while rest > 0 {
            m.go_on()?;
            let b = rx.read_bytes()?;
            rest = rest.checked_sub(b.len() as u64).ok_or_else(|| wire::refused(()))?;
            file.write_all(&b).map_err(|e| io(&e))?;
            m.done.fetch_add(b.len() as u64, Ordering::Relaxed);
        }
        left -= next.size;
        if next.changed > 0 {
            let _ = file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(next.changed.min(1 << 34)));
        }
        from_outside(&to);
    }
    roots.iter().map(|(_, r)| settle(&room.0.join(r), inbox, r)).collect()
}
fn free(dir: &Path, name: &str) -> String {
    (1..).map(|n| numbered(name, n)).find(|n| dir.join(n).symlink_metadata().is_err()).unwrap_or_default()
}
/// To its place under the first free name.
fn settle(from: &Path, inbox: &Path, name: &str) -> AppResult<PathBuf> {
    for _ in 0..20 {
        let to = inbox.join(free(inbox, name));
        let folder = from.is_dir();
        // A second name can only be given where none is, so nothing that appears just now is replaced.
        let done = if folder { fs::rename(from, &to) } else { fs::hard_link(from, &to) };
        match done {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            // Disks without second names, such as memory cards.
            Err(_) if !folder && to.symlink_metadata().is_err() => {
                return fs::rename(from, &to).map(|()| to).map_err(|e| io(&e));
            }
            Err(e) => return Err(io(&e)),
        }
    }
    Err(AppError::new(ErrorCode::Conflict, "같은 이름의 파일이 계속 생겨 저장하지 못했습니다."))
}

/// macOS checks programs that came from elsewhere before it lets them run. It has to be told that these did.
fn from_outside(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let value = format!("0081;{now:08x};Chak;");
        // SAFETY: both texts end in zero or carry their length, and live through the call.
        unsafe {
            libc::setxattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, 0);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_names() {
        for (bad, good) in [
            ("../../etc/passwd", ".._.._etc_passwd"),
            ("..", "이름 없음"),
            ("", "이름 없음"),
            ("a/b", "a_b"),
            ("CON.txt", "_CON.txt"),
            ("com1", "_com1"),
            ("끝에 점.", "끝에 점"),
            ("C:\\x", "C__x"),
            (".숨김", ".숨김"),
            ("\u{1100}\u{1161}.txt", "가.txt"),
        ] {
            assert_eq!(safe_name(bad), good, "{bad}");
        }
        let long = safe_name(&format!("{}.pdf", "가".repeat(180)));
        assert!(long.len() <= 240 && long.ends_with(".pdf"));
        assert_eq!(
            (numbered("a.tar", 2), numbered("a", 3), numbered(".a", 2)),
            ("a 2.tar".into(), "a 3".into(), ".a 2".into())
        );
    }

    #[test]
    fn nothing_there_is_replaced() {
        let d = tempfile::tempdir().unwrap();
        let (room, inbox) = (d.path().join("room"), d.path().join("inbox"));
        fs::create_dir_all(room.join("폴더")).unwrap();
        fs::create_dir_all(inbox.join("폴더")).unwrap();
        fs::write(room.join("a.txt"), "new").unwrap();
        fs::write(inbox.join("a.txt"), "old").unwrap();
        assert_eq!(settle(&room.join("a.txt"), &inbox, "a.txt").unwrap(), inbox.join("a 2.txt"));
        assert_eq!(settle(&room.join("폴더"), &inbox, "폴더").unwrap(), inbox.join("폴더 2"));
        assert_eq!(fs::read_to_string(inbox.join("a.txt")).unwrap(), "old");
    }

    #[test]
    fn links_are_left_out() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("일")).unwrap();
        fs::write(d.path().join("일/a.txt"), "abc").unwrap();
        fs::write(d.path().join("일/.DS_Store"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc", d.path().join("일/밖")).unwrap();
        let (offer, items) = collect(&[d.path().join("일")]).unwrap();
        assert_eq!((offer.things, offer.files, offer.bytes), (1, 1, 3));
        assert_eq!(items.len(), 2);
        assert!(collect(&[d.path().join("없음")]).is_err());
    }
}
