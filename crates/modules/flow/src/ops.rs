use super::*;
use sha2::{Digest, Sha256};

pub(super) fn open(p: &Path) -> AppResult<(File, Stamp)> {
    let m = io(p.symlink_metadata())?;
    if link(&m) || !m.is_file() {
        return Err(err());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let f = io(options.open(p))?;
    let m = io(f.metadata())?;
    if link(&m) || !m.is_file() {
        return Err(err());
    }
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    };
    #[cfg(windows)]
    let id = {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: live file handle and writable output structure.
        unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }.map_err(|_| err())?;
        (info.dwVolumeSerialNumber.into(), (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
    };
    Ok((f, Stamp { id, size: m.len(), time: io(m.modified())? }))
}
fn exclusive(a: &Path, b: &Path) -> AppResult<()> {
    #[cfg(unix)]
    let result = {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let path = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| err());
        let (a, b) = (path(a)?, path(b)?);
        // SAFETY: both buffers live through the syscall and are NUL terminated.
        #[cfg(target_os = "macos")]
        let rc = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
        #[cfg(target_os = "linux")]
        let rc =
            unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    };
    #[cfg(windows)]
    let result = {
        use windows::{core::HSTRING, Win32::Storage::FileSystem::*};
        // SAFETY: HSTRING provides terminated UTF-16 buffers for the call.
        unsafe { MoveFileExW(&HSTRING::from(a.as_os_str()), &HSTRING::from(b.as_os_str()), MOVE_FILE_FLAGS(0)) }
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 65535))
    };
    result.map_err(|e| {
        if e.kind() == std::io::ErrorKind::CrossesDevices {
            AppError::internal("다른 드라이브로는 옮길 수 없습니다.")
        } else {
            output::io(&e)
        }
    })
}
fn verify(p: &Path, s: &Stamp) -> AppResult<File> {
    let (f, now) = open(p)?;
    if now != *s {
        return Err(AppError::internal("그사이 파일이 바뀌었습니다."));
    }
    Ok(f)
}
/// SHA-256 of a regular file; links are not followed.
pub fn digest(p: &Path) -> AppResult<String> {
    hash(open(p)?.0, &|| false)
}
fn hash(mut f: File, stop: &dyn Fn() -> bool) -> AppResult<String> {
    let mut h = Sha256::new();
    let mut buf = vec![0; 131072];
    loop {
        if stop() {
            return Err(AppError::internal("취소했습니다."));
        }
        let n = io(f.read(&mut buf))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub from: PathBuf,
    pub to: PathBuf,
    pub sha256: String,
    pub copy: bool,
    /// Made from the original, so its content is another.
    #[serde(default)]
    pub made: bool,
    source: Stamp,
    target: Stamp,
}
pub type Result = AppResult<Entry>;
fn parents(a: &Path, b: &Path) -> AppResult<()> {
    for p in [a, b] {
        folder(p.parent().ok_or_else(err)?)?;
    }
    Ok(())
}
fn archive(path: &Path, mut input: File, size: u64, out: &mut File, cancelled: &dyn Fn() -> bool) -> AppResult<()> {
    use std::io::Write;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or_else(err)?;
    if name.len() > 100 || size >= 1 << 33 || name.contains(['\\', ':']) {
        return Err(AppError::invalid("파일 이름이 너무 길거나 파일이 8GB를 넘어 TAR 파일로 만들 수 없습니다."));
    }
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..148].copy_from_slice(format!("0000600\x000000000\x000000000\0{size:011o}\x0000000000000\0").as_bytes());
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..265].copy_from_slice(b"ustar\x0000");
    let sum: u32 = header.iter().map(|x| u32::from(*x)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    io(out.write_all(&header))?;
    let mut left = size;
    while left > 0 {
        if cancelled() {
            return Err(AppError::invalid("중지했습니다."));
        }
        let n = io(std::io::copy(&mut Read::by_ref(&mut input).take(left.min(1048576)), out))?;
        if n == 0 {
            return Err(err());
        }
        left -= n;
    }
    io(out.write_all(&[0; 1536][..1024 + ((512 - size % 512) % 512) as usize]))
}
pub fn run(
    steps: &[Step],
    action: &Action,
    journal: &mut dyn FnMut(&Entry) -> AppResult<()>,
    native: &dyn NativeMedia,
    cancelled: &dyn Fn() -> bool,
) -> Vec<Result> {
    steps
        .iter()
        .take_while(|_| !cancelled())
        .map(|s| {
            let c = &s.candidate;
            if s.problem.is_some()
                || s.from != c.original
                || Some(&s.to) != s.approved.as_ref()
                || action != &c.rule.action
            {
                return Err(err());
            }
            check(&c.rule)?;
            let sha256 = hash(verify(&s.from, &c.stamp)?, cancelled)?;
            let copy = s.named_copy || matches!(action, Action::CopyTo { .. });
            let temp = if matches!(action, Action::Archive | Action::Tag { .. }) {
                use std::io::Write;
                let mut t = output::temp_in(s.to.parent().ok_or_else(err)?, "tmp")?;
                if let Action::Tag { label } = action {
                    io(t.write_all(serde_json::json!({"tag":label,"sha256":sha256}).to_string().as_bytes()))?;
                } else {
                    archive(&s.from, verify(&s.from, &c.stamp)?, c.stamp.size, t.as_file_mut(), cancelled)?;
                }
                io(t.as_file().sync_all())?;
                Some(t.into_temp_path())
            } else if let Action::ConvertTo { format } = action {
                let mut t = output::temp_in(s.to.parent().ok_or_else(err)?, "tmp")?;
                let picture = images::load(&s.from, sniff::of_file(&s.from)?.0, native)?;
                // Where and when it was taken stays with the picture; this is the user's own folder.
                let how = images::Encode { format: *format, quality: 90, keep_metadata: true };
                images::encode(&picture, how, &mut std::io::BufWriter::new(t.as_file_mut()))?;
                images::verify(t.path(), *format, (picture.image.width(), picture.image.height()))?;
                io(t.as_file().sync_all())?;
                Some(t.into_temp_path())
            } else if copy {
                let mut t = output::temp_in(s.to.parent().ok_or_else(err)?, "tmp")?;
                let mut src = verify(&s.from, &c.stamp)?;
                io(std::io::copy(&mut src, &mut t))?;
                io(t.as_file().sync_all())?;
                Some(t.into_temp_path())
            } else {
                None
            };
            let path = temp.as_ref().map_or(s.from.as_path(), |t| t.as_ref());
            let made = temp.is_some() && !copy;
            let (target, sha256) = if temp.is_some() {
                let (f, m) = open(path)?;
                let new = hash(f, cancelled)?;
                if copy && new != sha256 {
                    return Err(err());
                }
                (m, new)
            } else {
                (c.stamp.clone(), sha256)
            };
            let source = c.stamp.clone();
            let e = Entry { from: s.from.clone(), to: s.to.clone(), source, target, sha256, copy, made };
            if cancelled() {
                return Err(AppError::internal("취소했습니다."));
            }
            journal(&e)?;
            if cancelled() {
                return Err(AppError::internal("취소했습니다."));
            }
            check(&c.rule)?;
            verify(&e.from, &e.source)?;
            if copy || made {
                verify(path, &e.target)?;
            }
            exclusive(path, &e.to)?;
            // Swapped in the last moment? Then it goes back where it was, under its own name.
            if verify(&e.to, &e.target).is_err() {
                exclusive(&e.to, path)?;
                return Err(AppError::internal("그사이 파일이 바뀌었습니다."));
            }
            if let Some(t) = temp {
                let _ = t.keep();
            }
            Ok(e)
        })
        .collect()
}
#[derive(Debug)]
pub enum Undo {
    Restored(PathBuf),
    TrashCandidate(PathBuf),
}
pub type UndoResult = AppResult<Undo>;
pub fn undo(entries: &[Entry]) -> Vec<UndoResult> {
    entries
        .iter()
        .rev()
        .map(|e| {
            parents(&e.from, &e.to)?;
            if hash(verify(&e.to, &e.target)?, &|| false)? != e.sha256 {
                return Err(AppError::internal("그사이 파일 내용이 바뀌었습니다."));
            }
            if e.copy || e.made {
                // The new file may only go while the original it came from is still there, unchanged.
                let from = verify(&e.from, &e.source)?;
                if e.copy && hash(from, &|| false)? != e.sha256 {
                    return Err(err());
                }
                verify(&e.to, &e.target)?;
                Ok(Undo::TrashCandidate(e.to.clone()))
            } else {
                verify(&e.to, &e.target)?;
                exclusive(&e.to, &e.from)?;
                Ok(Undo::Restored(e.from.clone()))
            }
        })
        .collect()
}
#[derive(Debug)]
pub struct Group {
    pub size: u64,
    pub sha256: String,
    pub files: Vec<PathBuf>,
}
pub fn duplicates(folders: &[PathBuf], cancelled: &dyn Fn() -> bool) -> AppResult<Vec<Group>> {
    let mut sizes = BTreeMap::new();
    let mut seen = HashSet::new();
    for dir in folders {
        folder(dir)?;
        for item in io(fs::read_dir(dir))? {
            if cancelled() {
                return Ok(vec![]);
            }
            let p = io(item)?.path();
            if skip(&p) {
                continue;
            }
            let m = io(p.symlink_metadata())?;
            if !m.is_file() || link(&m) || hidden(&m) || m.len() == 0 {
                continue;
            }
            let (_, s) = open(&p)?;
            if seen.insert(s.id) {
                sizes.entry(s.size).or_insert_with(Vec::new).push((p, s))
            }
        }
    }
    let mut out = vec![];
    for (size, items) in sizes {
        if items.len() < 2 {
            continue;
        }
        let mut by_hash = BTreeMap::new();
        for (p, s) in items {
            let h = hash(verify(&p, &s)?, cancelled)?;
            verify(&p, &s)?;
            by_hash.entry(h).or_insert_with(Vec::new).push(p)
        }
        for (sha256, files) in by_hash {
            if files.len() > 1 {
                out.push(Group { size, sha256, files })
            }
        }
    }
    Ok(out)
}
