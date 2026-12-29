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
}

impl Software {
    pub(super) fn open() -> Option<Self> {
        let expected = option_env!("CHAK_VIDEO_SHA256")?;
        let path = std::env::current_exe().ok()?.parent()?.join("chak-video-1.dll");
        // Hold the file without write/delete sharing through LoadLibrary.
        let mut file = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).ok()?;
        if file.metadata().ok()?.len() > 64 * 1024 * 1024 {
            return None;
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
        if !expected.eq_ignore_ascii_case(&hash) {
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
            Some(Self { handle, feed, close, _dll: dll, pixels: Vec::new() })
        }
    }

    pub(super) fn frame(&mut self, data: &[u8], side: u32) -> windows::core::Result<Option<&[u8]>> {
        if !(1..=4096).contains(&side) || data.len() > 16 * 1024 * 1024 {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        self.pixels.resize((side * side * 4) as usize, 0);
        // SAFETY: the shim copies input and writes at most side² BGRA pixels.
        match unsafe {
            (self.feed)(self.handle.as_ptr(), data.as_ptr(), data.len() as i32, self.pixels.as_mut_ptr(), side as i32)
        } {
            0 => Ok(None),
            1 => Ok(Some(&self.pixels)),
            _ => Err(windows::Win32::Foundation::E_FAIL.into()),
        }
    }
}
impl Drop for Software {
    fn drop(&mut self) {
        // SAFETY: the DLL outlives this unique handle.
        unsafe { (self.close)(self.handle.as_ptr()) };
    }
}
