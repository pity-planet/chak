//! Files that are the same, byte for byte. Only those of one length are opened at all, then their ends are compared, and
//! only what still looks the same is read whole.

use crate::space::{may_move, Kind, Map, Progress};
use ol_core::{AppError, AppResult, ErrorCode};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// A file by its number in the map.
pub type Numbered = (u32, PathBuf);
/// The length of the files and the files themselves.
pub type Group = (u64, Vec<Numbered>);
type Sum = [u8; 32];
type Sorted = BTreeMap<(u64, Sum), Vec<Numbered>>;

const END: u64 = 64 * 1024;

/// Large files of the user that could have a twin.
pub fn candidates(map: &Map, home: &Path) -> Vec<Numbered> {
    let own = |p: &Path| {
        let Ok(rest) = p.strip_prefix(home) else { return false };
        // Copies among what tools make or keep are none of the user's business.
        !rest.components().any(|c| {
            let c = c.as_os_str().to_string_lossy();
            c.starts_with('.') || crate::rules::remade(&c)
        }) && !rest.starts_with("Library")
            && !rest.starts_with("AppData")
            && !p
                .ancestors()
                .take_while(|a| *a != home)
                .any(|a| a.file_name().is_some_and(|n| n == "target") && a.with_file_name("Cargo.toml").is_file())
    };
    map.of(Kind::File)
        .filter_map(|id| Some((id, map.path(id).ok()?)))
        .filter(|(_, p)| own(p) && may_move(p, home))
        .collect()
}

/// Groups of the same content, the one most worth keeping first in each.
pub fn find(files: Vec<Numbered>, progress: &Progress) -> AppResult<Vec<Group>> {
    crate::leave_the_cloud_alone();
    let mut by_length: BTreeMap<u64, Vec<Numbered>> = BTreeMap::new();
    for f in files {
        if let Some(m) = f.1.symlink_metadata().ok().filter(std::fs::Metadata::is_file) {
            by_length.entry(m.len()).or_default().push(f);
        }
    }
    let ends: Vec<_> = by_length
        .into_iter()
        .filter(|(_, l)| l.len() > 1)
        .flat_map(|(n, l)| l.into_iter().map(move |f| (n, f)))
        .collect();
    let stopped = || progress.stop.load(Ordering::Relaxed);
    let sums =
        crate::each(ends.len(), |i| if stopped() { None } else { digest(&ends[i].1 .1, Some(ends[i].0), progress) });
    let again = grouped(ends, sums);
    let sums = crate::each(again.len(), |i| if stopped() { None } else { digest(&again[i].1 .1, None, progress) });
    if stopped() {
        return Err(AppError::new(ErrorCode::Cancelled, "멈췄습니다."));
    }
    let mut out: Sorted = Sorted::new();
    for ((n, f), sum) in again.into_iter().zip(sums) {
        if let Some(s) = sum {
            out.entry((n, s)).or_default().push(f);
        }
    }
    let mut groups: Vec<_> = out
        .into_iter()
        .map(|((n, _), mut l)| {
            l.sort_by_cached_key(|(_, p)| worth(p));
            // Copies made by the Finder share their place on the disk; without them nothing would be won.
            let mut shared = Vec::new();
            l.retain(|(_, p)| match clone_of(p) {
                Some(c) if shared.contains(&c) => false,
                Some(c) => {
                    shared.push(c);
                    true
                }
                None => true,
            });
            (n, l)
        })
        .filter(|(_, l)| l.len() > 1)
        .collect();
    groups.sort_by_key(|(n, l)| std::cmp::Reverse(n * (l.len() as u64 - 1)));
    Ok(groups)
}
fn grouped(files: Vec<(u64, Numbered)>, sums: Vec<Option<Sum>>) -> Vec<(u64, Numbered)> {
    let mut by: Sorted = Sorted::new();
    for ((n, f), s) in files.into_iter().zip(sums) {
        if let Some(s) = s {
            by.entry((n, s)).or_default().push(f);
        }
    }
    by.into_iter().filter(|(_, l)| l.len() > 1).flat_map(|((n, _), l)| l.into_iter().map(move |f| (n, f))).collect()
}

/// Of the whole file, or only of its two ends when its length is given.
fn digest(path: &Path, ends: Option<u64>, progress: &Progress) -> Option<Sum> {
    let mut f = File::open(path).ok()?;
    let mut h = Sha256::new();
    if let Some(length) = ends {
        let mut b = Vec::new();
        f.by_ref().take(END).read_to_end(&mut b).ok()?;
        f.seek(SeekFrom::Start(length.saturating_sub(END))).ok()?;
        f.take(END).read_to_end(&mut b).ok()?;
        h.update(&b);
        return Some(h.finalize().into());
    }
    let mut b = vec![0; 1024 * 1024];
    loop {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = f.read(&mut b).ok()?;
        if n == 0 {
            progress.files.fetch_add(1, Ordering::Relaxed);
            return Some(h.finalize().into());
        }
        h.update(&b[..n]);
        progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
}

/// Lower is more worth keeping: in a place somebody chose, under its own name, for longer.
fn worth(p: &Path) -> (bool, bool, std::time::SystemTime, usize) {
    let passing = p.components().any(|c| c.as_os_str() == "Downloads" || c.as_os_str() == "Desktop");
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = crate::hangul::whole(&stem);
    let numbered = stem.rsplit_once([' ', '(', '_']).is_some_and(|(_, n)| {
        let n = n.trim_end_matches(')');
        !n.is_empty() && n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit())
    });
    let copied = numbered || ["복사본", "사본", "copy"].iter().any(|w| stem.contains(w));
    let since = p.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
    (passing, copied, since, p.as_os_str().len())
}

/// Read once more right before one of them goes.
pub fn same(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (a.symlink_metadata(), b.symlink_metadata()) else { return false };
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() || a == b {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Two names of one file are not two files.
        if (ma.dev(), ma.ino()) == (mb.dev(), mb.ino()) {
            return false;
        }
    }
    let (Ok(mut a), Ok(mut b)) = (File::open(a), File::open(b)) else { return false };
    let (mut x, mut y) = (vec![0; 1024 * 1024], vec![0; 1024 * 1024]);
    let mut left = ma.len();
    while left > 0 {
        let n = left.min(x.len() as u64) as usize;
        if a.read_exact(&mut x[..n]).is_err() || b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
        left -= n as u64;
    }
    true
}

#[cfg(target_os = "macos")]
fn clone_of(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    // <sys/attr.h>
    const CLONE_ID: u32 = 0x100;
    const EXTENDED: libc::c_ulong = 0x20;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: all zeros is a valid value.
    let mut want: libc::attrlist = unsafe { std::mem::zeroed() };
    want.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    want.forkattr = CLONE_ID;
    let mut room = [0u8; 12];
    let options = (EXTENDED | libc::c_ulong::from(libc::FSOPT_NOFOLLOW)) as _;
    // SAFETY: the path ends in zero, and the room is as large as said: a length and one number.
    let r = unsafe {
        libc::getattrlist(path.as_ptr(), (&raw mut want).cast(), room.as_mut_ptr().cast(), room.len(), options)
    };
    let id = u64::from_ne_bytes(room[4..].try_into().ok()?);
    (r == 0 && room[0] == 12 && id != 0).then_some(id)
}
#[cfg(not(target_os = "macos"))]
fn clone_of(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::space::Area;
    use std::fs;

    #[test]
    fn finds_only_what_is_really_the_same() {
        let d = tempfile::tempdir().unwrap();
        let h = d.path();
        let write = |p: &str, middle: u8| {
            let mut b = vec![5u8; 1_300_000];
            b[600_000] = middle;
            fs::create_dir_all(h.join(p).parent().unwrap()).unwrap();
            fs::write(h.join(p), b).unwrap();
        };
        write("Documents/영상.mov", 1);
        write("Downloads/영상 (1).mov", 1);
        write("작업/영상.mov", 1);
        // Same length, same ends.
        write("작업/다른 영상.mov", 2);
        write("일/node_modules/영상.mov", 1);
        write("Library/영상.mov", 1);
        // Shares its place on the disk where that is possible.
        #[cfg(target_os = "macos")]
        assert!(std::process::Command::new("/bin/cp")
            .arg("-c")
            .arg(h.join("Documents/영상.mov"))
            .arg(h.join("Documents/영상 복사본.mov"))
            .status()
            .unwrap()
            .success());
        #[cfg(unix)]
        fs::hard_link(h.join("작업/영상.mov"), h.join("작업/또.mov")).unwrap();
        let p = Progress::default();
        let map = Map::read(&Area::new(h, h, false), &p).unwrap();
        let groups = find(candidates(&map, h), &p).unwrap();
        assert_eq!(groups.len(), 1);
        let (size, files) = &groups[0];
        assert_eq!((*size, files.len()), (1_300_000, 3));
        assert_eq!(files[2].1, h.join("Downloads/영상 (1).mov"));
        assert!(same(&files[0].1, &files[1].1));
        assert!(!same(&files[0].1, &h.join("작업/다른 영상.mov")) && !same(&files[0].1, &files[0].1));
        #[cfg(unix)]
        assert!(!same(&h.join("작업/영상.mov"), &h.join("작업/또.mov")));
    }
}
