//! What lies in one folder, with sizes and dates.

use std::fs::Metadata;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// What it really takes on the disk. Files that are only in the cloud take nothing.
    pub size: u64,
    /// When it arrived or changed, whichever is later, in seconds: a download keeps the date it had on the server.
    pub last: u32,
    /// Set for a file that has several names.
    pub same: Option<u64>,
}

pub fn seconds(t: std::io::Result<SystemTime>) -> u32 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(0))
}

/// `None` when it may not be looked into.
pub fn list(path: &Path) -> Option<Vec<Entry>> {
    #[cfg(target_os = "macos")]
    if let Some(l) = bulk::list(path) {
        return l;
    }
    Some(path.read_dir().ok()?.flatten().filter_map(|e| one(&e)).collect())
}

fn one(e: &std::fs::DirEntry) -> Option<Entry> {
    let name = e.file_name().to_string_lossy().into_owned();
    if e.file_type().ok()?.is_dir() {
        return Some(Entry { name, folder: true, size: 0, last: 0, same: None });
    }
    let m = e.metadata().ok()?;
    Some(Entry { name, folder: false, size: size(&m), last: seconds(m.modified()).max(arrived(&m)), same: same(&m) })
}
#[cfg(unix)]
fn size(m: &Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(m) * 512
}
#[cfg(unix)]
fn arrived(m: &Metadata) -> u32 {
    u32::try_from(std::os::unix::fs::MetadataExt::ctime(m)).unwrap_or(0)
}
#[cfg(unix)]
fn same(m: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    (m.nlink() > 1).then(|| m.ino())
}
#[cfg(not(unix))]
fn size(m: &Metadata) -> u64 {
    m.len()
}
#[cfg(not(unix))]
fn arrived(m: &Metadata) -> u32 {
    seconds(m.created())
}
#[cfg(not(unix))]
fn same(_: &Metadata) -> Option<u64> {
    None
}

/// macOS tells about a whole folder at once, which takes a tenth of the time of asking file by file.
#[cfg(target_os = "macos")]
mod bulk {
    use super::Entry;
    use std::os::fd::AsRawFd;
    use std::path::Path;

    const RETURNED: u32 = libc::ATTR_CMN_RETURNED_ATTRS;
    const ERROR: u32 = 0x2000_0000;
    const DIRECTORY: u32 = 2;

    struct Cut<'a>(&'a [u8]);
    impl<'a> Cut<'a> {
        fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
            let (a, b) = self.0.split_at_checked(N)?;
            self.0 = b;
            a.try_into().ok()
        }
        fn u32(&mut self) -> Option<u32> {
            self.take().map(u32::from_ne_bytes)
        }
        fn u64(&mut self) -> Option<u64> {
            self.take().map(u64::from_ne_bytes)
        }
        /// Seconds of a date; the fractions are passed over.
        fn date(&mut self) -> Option<u32> {
            let s = self.u64()?;
            self.u64()?;
            Some(u32::try_from(s).unwrap_or(0))
        }
    }

    fn read(record: &[u8]) -> Option<Entry> {
        let mut c = Cut(record.get(4..)?);
        let common = c.u32()?;
        let (_, _, file, _) = (c.u32()?, c.u32()?, c.u32()?, c.u32()?);
        let has = |bit: u32| common & bit != 0;
        if has(ERROR) && c.u32()? != 0 {
            return None;
        }
        let here = record.len() - c.0.len();
        let (from, length) = (c.u32()? as i32, c.u32()? as usize);
        let from = here.checked_add_signed(from as isize)?;
        let name = record.get(from..from.checked_add(length)?)?;
        let name = String::from_utf8_lossy(name.strip_suffix(&[0]).unwrap_or(name)).into_owned();
        let folder = has(libc::ATTR_CMN_OBJTYPE) && c.u32()? == DIRECTORY;
        let changed = if has(libc::ATTR_CMN_MODTIME) { c.date()? } else { 0 };
        let arrived = if has(libc::ATTR_CMN_CHGTIME) { c.date()? } else { 0 };
        let id = if has(libc::ATTR_CMN_FILEID) { c.u64()? } else { 0 };
        let links = if file & libc::ATTR_FILE_LINKCOUNT != 0 { c.u32()? } else { 1 };
        let size = if file & libc::ATTR_FILE_ALLOCSIZE != 0 { c.u64()? } else { 0 };
        Some(Entry {
            name,
            folder,
            size: if folder { 0 } else { size },
            last: changed.max(arrived),
            same: (links > 1).then_some(id),
        })
    }

    /// The outer `None`: this disk cannot do it.
    pub fn list(path: &Path) -> Option<Option<Vec<Entry>>> {
        let Ok(dir) = std::fs::File::open(path) else { return Some(None) };
        // SAFETY: all zeros is a valid value.
        let mut want: libc::attrlist = unsafe { std::mem::zeroed() };
        want.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        want.commonattr = RETURNED
            | ERROR
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_MODTIME
            | libc::ATTR_CMN_CHGTIME
            | libc::ATTR_CMN_FILEID;
        want.fileattr = libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE;
        thread_local!(static ROOM: std::cell::RefCell<Vec<u64>> = std::cell::RefCell::new(vec![0; 16 * 1024]));
        ROOM.with_borrow_mut(|room| {
            let mut out = Vec::new();
            loop {
                let bytes = std::mem::size_of_val(room.as_slice());
                // SAFETY: the list describes what is wanted, and the room is as large as said.
                let n = unsafe {
                    libc::getattrlistbulk(dir.as_raw_fd(), (&raw mut want).cast(), room.as_mut_ptr().cast(), bytes, 0)
                };
                if n < 0 {
                    return out
                        .is_empty()
                        .then_some(None)
                        .filter(|_| std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied);
                }
                if n == 0 {
                    return Some(Some(out));
                }
                // SAFETY: the same room, now filled, read as plain bytes.
                let mut left: &[u8] = unsafe { std::slice::from_raw_parts(room.as_ptr().cast(), bytes) };
                for _ in 0..n {
                    let Some(length) = left.first_chunk().map(|c| u32::from_ne_bytes(*c) as usize) else { break };
                    let Some((record, rest)) = left.split_at_checked(length).filter(|_| length > 4) else { break };
                    out.extend(read(record));
                    left = rest;
                }
            }
        })
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    #[test]
    fn says_the_same_as_asking_one_by_one() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("폴더")).unwrap();
        for i in 0..3000 {
            std::fs::write(d.path().join(format!("파일 {i} {}", "길".repeat(i % 60))), vec![1; i * 7]).unwrap();
        }
        std::fs::hard_link(d.path().join("파일 0 "), d.path().join("또")).unwrap();
        std::os::unix::fs::symlink("폴더", d.path().join("링크")).unwrap();
        let sorted = |mut l: Vec<Entry>| {
            l.sort_by(|a, b| a.name.cmp(&b.name));
            l.into_iter()
                .map(|e| (e.name, e.folder, e.size, if e.folder { 0 } else { e.last }, e.same))
                .collect::<Vec<_>>()
        };
        let one = sorted(d.path().read_dir().unwrap().flatten().filter_map(|e| super::one(&e)).collect());
        assert_eq!(sorted(list(d.path()).unwrap().unwrap()), one);
        assert_eq!(one.len(), 3003);
        assert!(list(&d.path().join("nowhere")).unwrap().is_none());
    }
}
