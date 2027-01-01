//! Text on the clipboard, unless whoever put it there asked that it not be kept.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};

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

/// Whether whoever put it there asked that it not be kept.
///
/// # Safety
/// The clipboard has to be open.
unsafe fn private() -> bool {
    // SAFETY: as promised above; the memory belongs to the clipboard and is only read.
    unsafe {
        let there = |name: PCWSTR| {
            let f = RegisterClipboardFormatW(name);
            f != 0 && IsClipboardFormatAvailable(f).is_ok()
        };
        // Password managers set one of these.
        let secret = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")];
        if secret.into_iter().any(there) {
            return true;
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if history == 0 || IsClipboardFormatAvailable(history).is_err() {
            return false;
        }
        let Ok(h) = GetClipboardData(history) else { return true };
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g).cast::<u32>();
        let allowed = !p.is_null() && GlobalSize(g) >= 4 && p.read_unaligned() != 0;
        let _ = GlobalUnlock(g);
        !allowed
    }
}

pub fn text() -> Option<String> {
    // SAFETY: the clipboard stays open, and so its memory valid, until `_open` goes; the length comes from the system.
    unsafe {
        OpenClipboard(None).ok()?;
        let _open = Open;
        if private() {
            return None;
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

/// Where the files on it lie, under the same conditions as text.
pub fn files() -> Vec<std::path::PathBuf> {
    files_up_to(200, true)
}
/// `cut` takes the first ones of more than that; otherwise it is all of them or none.
pub fn files_up_to(most: u32, cut: bool) -> Vec<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    // SAFETY: the clipboard stays open until `_open` goes; every name is asked for with the room it needs.
    unsafe {
        if OpenClipboard(None).is_err() {
            return Vec::new();
        }
        let _open = Open;
        if private() {
            return Vec::new();
        }
        let Ok(h) = GetClipboardData(CF_HDROP.0.into()) else { return Vec::new() };
        let drop = HDROP(h.0);
        let all = DragQueryFileW(drop, u32::MAX, None);
        if all > most && !cut {
            return Vec::new();
        }
        (0..all.min(most))
            .map(|i| {
                let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                std::path::PathBuf::from(String::from_utf16_lossy(&name[..n]))
            })
            .collect()
    }
}

/// # Safety
/// The clipboard has to be open.
unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
    // SAFETY: as promised above; the length comes from the system.
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        let g = HGLOBAL(GetClipboardData(format).ok()?.0);
        let p = GlobalLock(g).cast::<u8>();
        if p.is_null() {
            return None;
        }
        let b = std::slice::from_raw_parts(p, GlobalSize(g)).to_vec();
        let _ = GlobalUnlock(g);
        Some(b)
    }
}
/// Gives the clipboard a copy, which then belongs to it.
///
/// # Safety
/// The clipboard has to be open, and emptied by this thread.
unsafe fn put(format: u32, b: &[u8]) -> Option<()> {
    // SAFETY: as promised above; the room is as large as what is written into it.
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, b.len()).ok()?;
        let p = GlobalLock(g).cast::<u8>();
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            let _ = GlobalUnlock(g);
            if SetClipboardData(format, Some(HANDLE(g.0))).is_ok() {
                return Some(());
            }
        }
        let _ = GlobalFree(Some(g));
        None
    }
}

/// What a bitmap file has in front of what the clipboard has.
fn whole_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
    let (header, bits, method, used) = (u32_at(0)?, *dib.get(14)?, u32_at(16)?, u32_at(32)?);
    let masks = if header == 40 && method == 3 { 12 } else { 0 };
    let colours = if used == 0 && bits <= 8 { 1 << bits } else { used };
    let start = 14_u32.checked_add(header)?.checked_add(masks)?.checked_add(colours.checked_mul(4)?)?;
    let mut b = b"BM".to_vec();
    b.extend_from_slice(&u32::try_from(dib.len() + 14).ok()?.to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&start.to_le_bytes());
    b.extend_from_slice(dib);
    Some(b)
}

pub fn picture() -> Option<Vec<u8>> {
    let dib = {
        // SAFETY: the clipboard stays open until `_open` goes.
        unsafe {
            OpenClipboard(None).ok()?;
            let _open = Open;
            if private() || IsClipboardFormatAvailable(CF_HDROP.0.into()).is_ok() {
                return None;
            }
            if let Some(png) = bytes(RegisterClipboardFormatW(w!("PNG"))).filter(|b| b.starts_with(b"\x89PNG")) {
                return Some(png);
            }
            bytes(CF_DIB.0.into())?
        }
    };
    let image = image::load_from_memory_with_format(&whole_bmp(&dib)?, image::ImageFormat::Bmp).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}
pub fn set_text(text: &str) -> Option<()> {
    let b: Vec<u8> =
        text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    // SAFETY: opened and emptied here, and closed when `_open` goes.
    unsafe {
        OpenClipboard(None).ok()?;
        let _open = Open;
        EmptyClipboard().ok()?;
        put(CF_UNICODETEXT.0.into(), &b)
    }
}
/// Files, as a file manager copies them.
pub fn set_files(paths: &[std::path::PathBuf]) -> Option<()> {
    use std::os::windows::ffi::OsStrExt;
    // Where the names begin, a point and a flag that are not used, and that the names are wide.
    let mut b: Vec<u8> = [20_u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    for p in paths {
        let p = std::path::absolute(p).ok()?;
        b.extend(p.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    b.extend([0, 0]);
    // SAFETY: opened and emptied here, and closed when `_open` goes.
    unsafe {
        OpenClipboard(None).ok()?;
        let _open = Open;
        EmptyClipboard().ok()?;
        put(CF_HDROP.0.into(), &b)
    }
}
pub fn set_picture(png: &[u8]) -> Option<()> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::DynamicImage::from(image.to_rgb8()).write_to(&mut bmp, image::ImageFormat::Bmp).ok()?;
    let bmp = bmp.into_inner();
    // SAFETY: opened and emptied here, and closed when `_open` goes.
    unsafe {
        OpenClipboard(None).ok()?;
        let _open = Open;
        EmptyClipboard().ok()?;
        // Most programs only know the older one. It has no transparency, the other one does.
        put(CF_DIB.0.into(), bmp.get(14..)?)?;
        let _ = put(RegisterClipboardFormatW(w!("PNG")), png);
    }
    Some(())
}
