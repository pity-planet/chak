//! Results are written next to their final place, checked, and only then given their name. Nothing is overwritten.

use ol_core::{AppError, AppResult, ErrorCode};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tempfile::{Builder, NamedTempFile};

pub fn io(e: &std::io::Error) -> AppError {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::StorageFull | K::QuotaExceeded => {
            AppError::internal("저장 공간이 부족합니다. 공간을 비운 뒤 다시 시도하세요.")
        }
        K::PermissionDenied | K::ReadOnlyFilesystem => {
            AppError::new(ErrorCode::PermissionDenied, "이 폴더에 저장할 권한이 없습니다.")
        }
        K::NotFound => AppError::new(ErrorCode::NotFound, "파일이나 폴더를 찾을 수 없습니다."),
        other => AppError::internal(format!("파일을 처리하지 못했습니다 ({other:?}).")),
    }
}

pub fn fingerprint(path: &Path) -> AppResult<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| io(&e))?;
    let meta = f.metadata().map_err(|e| io(&e))?;
    if meta.len() <= 64 << 20 {
        return sha256(path);
    }
    let mut h = Sha256::new();
    h.update(meta.len().to_le_bytes());
    h.update(format!("{:?}", meta.modified().map_err(|e| io(&e))?));
    let mut buf = vec![0; 1024 * 1024];
    for pos in [SeekFrom::Start(0), SeekFrom::End(-(buf.len() as i64))] {
        f.seek(pos).and_then(|_| f.read_exact(&mut buf)).map_err(|e| io(&e))?;
        h.update(&buf);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub fn sha256(path: &Path) -> AppResult<String> {
    let mut f = std::fs::File::open(path).map_err(|e| io(&e))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| io(&e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A name every supported system accepts.
pub fn safe_stem(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim_start_matches('.');
    // Windows keeps these names for devices, with any extension behind them.
    let upper = cleaned.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit());
    let base = if cleaned.is_empty() { "result" } else { cleaned };
    // Leave room for a suffix, a counter and the extension within 255 bytes.
    let mut short = String::new();
    for c in base.chars() {
        if short.len() + c.len_utf8() > 180 {
            break;
        }
        short.push(c);
    }
    match short.split_once('.') {
        Some((head, tail)) if reserved => format!("{head}_.{tail}"),
        None if reserved => format!("{short}_"),
        _ => short,
    }
}

pub fn temp_in(dir: &Path, ext: &str) -> AppResult<NamedTempFile> {
    Builder::new().prefix(".operating-layer-").suffix(&format!(".{ext}")).tempfile_in(dir).map_err(|e| io(&e))
}

/// Where the user wants a file, as chosen in a save dialog. The dialog has asked about the file that was there, and only
/// that very one may be replaced.
pub struct Place {
    path: PathBuf,
    asked: Option<Mark>,
}

/// Tells a file from another that has taken its name, and from itself before it was changed.
type Mark = (u64, u64, u64, Option<std::time::SystemTime>);

fn mark(path: &Path) -> Option<Mark> {
    let m = std::fs::symlink_metadata(path).ok()?;
    #[cfg(unix)]
    let (a, b) = (std::os::unix::fs::MetadataExt::dev(&m), std::os::unix::fs::MetadataExt::ino(&m));
    #[cfg(windows)]
    let (a, b) = (std::os::windows::fs::MetadataExt::creation_time(&m), 0);
    Some((a, b, m.len(), m.modified().ok()))
}

impl Place {
    /// To be called as soon as the dialog has closed, before any work.
    pub fn chosen(path: &Path) -> Self {
        Self { path: path.to_owned(), asked: mark(path) }
    }

    /// A file beside it, for what is not finished yet.
    pub fn temp(&self) -> AppResult<NamedTempFile> {
        temp_in(self.path.parent().ok_or_else(|| AppError::invalid("저장할 위치가 올바르지 않습니다."))?, "tmp")
    }

    pub fn write(&self, bytes: &[u8]) -> AppResult<()> {
        let mut t = self.temp()?;
        t.write_all(bytes).map_err(|e| io(&e))?;
        self.take(t)
    }

    /// The finished file takes the place.
    pub fn take(&self, finished: NamedTempFile) -> AppResult<()> {
        let taken =
            || AppError::new(ErrorCode::Conflict, "그사이 같은 이름의 파일이 생기거나 바뀌었습니다. 다시 저장하세요.");
        finished.as_file().sync_all().map_err(|e| io(&e))?;
        let now = mark(&self.path);
        if now.is_none() {
            // Takes the name first. This fails when somebody was faster, on every kind of disk.
            std::fs::File::create_new(&self.path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    taken()
                } else {
                    io(&e)
                }
            })?;
        } else if now != self.asked {
            return Err(taken());
        }
        finished.persist(&self.path).map(drop).map_err(|e| {
            if now.is_none() {
                let _ = std::fs::remove_file(&self.path);
            }
            io(&e.error)
        })
    }
}

/// Gives a finished temporary file its name, counting up when the name is taken.
pub fn keep(mut temp: NamedTempFile, dir: &Path, stem: &str, ext: &str) -> AppResult<PathBuf> {
    temp.flush().and_then(|()| temp.as_file().sync_all()).map_err(|e| io(&e))?;
    let stem = safe_stem(stem);
    for n in 1..=999 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") };
        let target = dir.join(name);
        // Fails instead of replacing, even if the file appears at this very moment.
        match temp.persist_noclobber(&target) {
            Ok(_) => return Ok(target),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(io(&e.error)),
        }
    }
    Err(AppError::new(ErrorCode::Conflict, "같은 이름의 파일이 너무 많습니다."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_everywhere() {
        assert_eq!(safe_stem("보고서: 1/2?"), "보고서_ 1_2_");
        assert_eq!(safe_stem("con"), "con_");
        assert_eq!(safe_stem("COM1"), "COM1_");
        assert_eq!(safe_stem("..."), "result");
        assert_eq!(safe_stem(".hidden"), "hidden");
        assert!(safe_stem(&"가".repeat(300)).len() <= 180);
    }

    #[test]
    fn existing_files_are_never_replaced() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.txt"), "mine").unwrap();
        let mut t = temp_in(d.path(), "txt").unwrap();
        t.write_all(b"new").unwrap();
        let p = keep(t, d.path(), "a", "txt").unwrap();
        assert_eq!(p.file_name().unwrap(), "a 2.txt");
        assert_eq!(std::fs::read(d.path().join("a.txt")).unwrap(), b"mine");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }

    #[test]
    fn an_abandoned_result_leaves_nothing_behind() {
        let d = tempfile::tempdir().unwrap();
        drop(temp_in(d.path(), "png").unwrap());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn replacement_leaves_other_links_to_the_old_contents_intact() {
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("draft");
        let link = d.path().join("snapshot");
        std::fs::write(&dest, b"old contents").unwrap();
        std::fs::hard_link(&dest, &link).unwrap();
        Place::chosen(&dest).write(b"new").unwrap();
        assert_eq!(std::fs::read(dest).unwrap(), b"new");
        assert_eq!(std::fs::read(link).unwrap(), b"old contents");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }

    #[test]
    fn only_the_file_the_dialog_has_asked_about_is_replaced() {
        let d = tempfile::tempdir().unwrap();
        let (path, other) = (d.path().join("export"), d.path().join("other"));
        let refused = |p: &Place| {
            let e = p.write(b"new").unwrap_err();
            assert_eq!(e.code, ErrorCode::Conflict, "{e}");
            std::fs::read(&path).unwrap()
        };
        // Nothing was there.
        let empty = Place::chosen(&path);
        empty.write(b"first").unwrap();
        // The same place once more, where there is a file now nobody was asked about.
        assert_eq!(refused(&empty), b"first");
        // This time the dialog has asked.
        Place::chosen(&path).write(b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        // Another file has taken the name since, or somebody went on writing.
        let asked = Place::chosen(&path);
        std::fs::write(&other, b"theirs").unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_eq!(refused(&asked), b"theirs");
        let asked = Place::chosen(&path);
        std::fs::write(&path, b"theirs, longer").unwrap();
        assert_eq!(refused(&asked), b"theirs, longer");
        // Gone in the meantime: there is nothing to lose.
        let asked = Place::chosen(&path);
        std::fs::remove_file(&path).unwrap();
        asked.write(b"third").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"third");
        #[cfg(unix)]
        {
            std::fs::remove_file(&path).unwrap();
            let empty = Place::chosen(&path);
            std::fs::write(&other, b"behind a link").unwrap();
            std::os::unix::fs::symlink(&other, &path).unwrap();
            assert_eq!(refused(&empty), b"behind a link");
            std::fs::remove_file(&other).unwrap();
        }
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_replacement_leaves_no_partial_file() {
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("folder");
        std::fs::create_dir(&dest).unwrap();
        std::fs::write(dest.join("child"), b"mine").unwrap();
        assert!(Place::chosen(&dest).write(b"new").is_err());
        assert_eq!(std::fs::read(dest.join("child")).unwrap(), b"mine");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn simultaneous_results_with_the_same_cleaned_name_both_survive() {
        let d = tempfile::tempdir().unwrap();
        let ready = std::sync::Barrier::new(2);
        let save = |name: &str| {
            let mut t = temp_in(d.path(), "txt").unwrap();
            t.write_all(name.as_bytes()).unwrap();
            ready.wait();
            keep(t, d.path(), name, "txt").unwrap()
        };
        std::thread::scope(|scope| {
            let first = scope.spawn(|| save("a:b"));
            let second = save("a?b");
            let first = first.join().unwrap();
            assert_ne!(first, second);
            assert_eq!(std::fs::read(first).unwrap(), b"a:b");
            assert_eq!(std::fs::read(second).unwrap(), b"a?b");
        });
        assert!(d.path().join("a_b.txt").is_file());
        assert!(d.path().join("a_b 2.txt").is_file());
    }

    #[test]
    fn device_names_with_extensions_are_escaped() {
        let stem = safe_stem("NuL.report");
        assert!(!stem.split('.').next().unwrap().eq_ignore_ascii_case("nul"));
    }
}
