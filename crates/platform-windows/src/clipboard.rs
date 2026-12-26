//! Text on the clipboard, unless whoever put it there asked that it not be kept.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

const LONGEST: usize = 200_000;

pub fn count() -> Option<i64> {
    // SAFETY: plain call; zero means that it cannot be told.
    let n = unsafe { GetClipboardSequenceNumber() };
    (n != 0).then_some(i64::from(n))
}

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn text() -> Option<String> {
    // SAFETY: the clipboard stays open, and so its memory valid, until `_open` goes; the length comes from the system.
    unsafe {
        OpenClipboard(None).ok()?;
        let _open = Open;
        let there = |name: PCWSTR| {
            let f = RegisterClipboardFormatW(name);
            f != 0 && IsClipboardFormatAvailable(f).is_ok()
        };
        // Password managers set one of these.
        let secret = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")];
        if secret.into_iter().any(there) {
            return None;
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if history != 0 && IsClipboardFormatAvailable(history).is_ok() {
            let g = HGLOBAL(GetClipboardData(history).ok()?.0);
            let p = GlobalLock(g).cast::<u32>();
            let allowed = !p.is_null() && GlobalSize(g) >= 4 && p.read_unaligned() != 0;
            let _ = GlobalUnlock(g);
            if !allowed {
                return None;
            }
        }
        let g = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0.into()).ok()?.0);
        let p = GlobalLock(g).cast::<u16>();
        if p.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(p, (GlobalSize(g) / 2).min(LONGEST));
        let end = all.iter().position(|c| *c == 0).unwrap_or(all.len());
        let text = String::from_utf16_lossy(&all[..end]);
        let _ = GlobalUnlock(g);
        Some(text)
    }
}
