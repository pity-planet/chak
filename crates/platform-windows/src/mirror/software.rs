//! Optional, release-pinned HEVC shim. No search through PATH or user configuration.
use windows::core::{s, HSTRING};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of the module.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::os::windows::fs::OpenOptionsExt;
use std::ptr::NonNull;

type Feed = unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut u8, i32) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);
pub(super) struct Software {
    handle: NonNull<c_void>,
    feed: Feed,
    close: Close,
    _dll: Library,
    pixels: Vec<u8>,
    pending: bool,
}

const DLL: &str = "chak-video-1.dll";
const LIMIT: usize = 64 * 1024 * 1024;
const RELEASE: (Option<&str>, Option<&str>) = (option_env!("CHAK_VIDEO_URL"), option_env!("CHAK_VIDEO_SHA256"));

fn pin(value: Option<&str>) -> Option<&str> {
    value.filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn valid(bytes: &[u8], expected: &str) -> bool {
    !bytes.is_empty()
        && bytes.len() <= LIMIT
        && expected.eq_ignore_ascii_case(&Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>())
}
fn location() -> Option<std::path::PathBuf> {
    Some(
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)?
            .join("local.operatinglayer.desktop")
            .join("video")
            .join(DLL),
    )
}
fn release(url: Option<&str>, hash: Option<&str>) -> bool {
    let Some(path) = url.and_then(|s| s.strip_prefix("https://")) else { return false };
    let Some((host, _)) = path.split_once('/') else { return false };
    !host.is_empty()
        && host.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        && path.rsplit('/').next() == Some(DLL)
        && !path.contains(['?', '#', '\\'])
        && pin(hash).is_some()
}
pub fn offered() -> bool {
    release(RELEASE.0, RELEASE.1)
}
pub fn install() -> Result<(), &'static str> {
    if !offered() {
        return Err("이 릴리스에는 재생 부품 주소 또는 검증값이 없습니다.");
    }
    match super::video_status() {
        "ready" => return Ok(()),
        "missing" => {}
        _ => return Err("Windows 영상 기능을 다시 검사하세요."),
    }
    if std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(DLL))).is_some_and(|p| p.exists()) {
        return Err("설치본의 재생 부품을 검증하지 못했습니다. 앱을 다시 설치하세요.");
    }
    let path = location().ok_or("재생 부품 저장 위치를 찾을 수 없습니다.")?;
    let bytes =
        crate::net::fetch_long(RELEASE.0.unwrap_or_default(), LIMIT).map_err(|_| "재생 부품을 받지 못했습니다.")?;
    if !valid(&bytes, RELEASE.1.unwrap_or_default()) {
        return Err("재생 부품의 해시가 달라 설치를 중단했습니다.");
    }
    let dir = path.parent().ok_or("재생 부품 경로 오류")?;
    let save = || -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{}.tmp", std::process::id()));
        let mut file = std::fs::File::create_new(&tmp)?;
        let result = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| std::fs::rename(&tmp, &path));
        if result.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        result
    };
    save().map_err(|_| "재생 부품을 저장하지 못했습니다.")?;
    if super::video_status() == "ready" {
        Ok(())
    } else {
        Err("재생 부품을 열 수 없습니다.")
    }
}

#[test]
fn release_pin() {
    assert!(pin(None).is_none() && pin(Some("")).is_none() && pin(Some(&"z".repeat(64))).is_none());
    let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let url = format!("https://example.org/release/{DLL}");
    assert!(release(Some(&url), Some(expected)));
    assert!(!release(Some(&url), None));
    assert!(!release(None, Some(expected)));
    assert!(!release(Some(&url.replace("https:", "http:")), Some(expected)));
    assert!(valid(b"abc", expected));
    assert!(!valid(b"abd", expected));
}
impl Software {
    pub(super) fn open() -> Option<Self> {
        let expected = pin(RELEASE.1)?;
        let bundled = std::env::current_exe().ok()?.parent()?.join(DLL);
        let path = if bundled.try_exists().ok()? { bundled } else { location()? };
        // Hold the file without write/delete sharing through LoadLibrary.
        let mut file = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).ok()?;
        if file.metadata().ok()?.len() > LIMIT as u64 {
            return None;
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        if !valid(&bytes, expected) {
            return None;
        }
        // SAFETY: only the binary pinned at build time, with the ABI in scripts/video.c.
        unsafe {
            let dll =
                Library(LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?);
            let feed = std::mem::transmute::<unsafe extern "system" fn() -> isize, Feed>(GetProcAddress(
                dll.0,
                s!("video_feed"),
            )?);
            let close = std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(GetProcAddress(
                dll.0,
                s!("video_close"),
            )?);
            let create = std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "C" fn() -> *mut c_void,
            >(GetProcAddress(dll.0, s!("video_open"))?);
            let handle = NonNull::new(create())?;
            Some(Self { handle, feed, close, _dll: dll, pixels: Vec::new(), pending: false })
        }
    }

    pub(super) fn frame(&mut self, data: &[u8], side: u32, display: bool) -> windows::core::Result<Option<&[u8]>> {
        if !(1..=4096).contains(&side) || data.len() > 16 * 1024 * 1024 {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        self.pixels.resize((side * side * 4) as usize, 0);
        // SAFETY: the shim copies input and writes at most side² BGRA pixels.
        match unsafe {
            (self.feed)(self.handle.as_ptr(), data.as_ptr(), data.len() as i32, self.pixels.as_mut_ptr(), side as i32)
        } {
            0 => {}
            1 => self.pending = true,
            _ => return Err(windows::Win32::Foundation::E_FAIL.into()),
        }
        if display && std::mem::take(&mut self.pending) {
            Ok(Some(&self.pixels))
        } else {
            Ok(None)
        }
    }
}
impl Drop for Software {
    fn drop(&mut self) {
        // SAFETY: the DLL outlives this unique handle.
        unsafe { (self.close)(self.handle.as_ptr()) };
    }
}
