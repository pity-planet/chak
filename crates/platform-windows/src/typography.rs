use std::sync::OnceLock;
use windows::{
    core::{w, PCWSTR},
    Win32::Graphics::{DirectWrite::*, Gdi::*},
};
// ADR-041: the JSON number is also a Rust integer expression.
pub const CORNER: i32 = include!("../../../apps/desktop-ui/src/look/corner.json");

/// DirectWrite unpacks the same licensed asset as WebView. GDI copies the bytes;
/// this private registration lasts only until the process exits.
fn load() -> Option<()> {
    static DATA: &[u8] = include_bytes!("../../../apps/desktop-ui/src/fonts/PretendardVariable.woff2");
    // SAFETY: static input, the borrowed fragment is released before dropping its stream.
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let stream =
            factory.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, DATA.as_ptr().cast(), DATA.len() as u32).ok()?;
        let size = u32::try_from(stream.GetFileSize().ok()?).ok()?;
        let (mut ptr, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut ptr, 0, size.into(), &mut context).ok()?;
        let mut count = 0;
        let handle = AddFontMemResourceEx(ptr, size, None, &raw mut count);
        stream.ReleaseFileFragment(context);
        (!handle.is_invalid() && count > 0).then_some(())
    }
}
pub fn face() -> PCWSTR {
    static READY: OnceLock<bool> = OnceLock::new();
    if *READY.get_or_init(|| load().is_some()) {
        w!("Pretendard Variable")
    } else {
        w!("Segoe UI")
    }
}

pub fn round(h: windows::Win32::Foundation::HWND, w: i32, height: i32, k: f64) {
    let diameter = ((2 * CORNER) as f64 * k).round() as i32;
    // SAFETY: on success the window owns the region.
    unsafe {
        let region = CreateRoundRectRgn(0, 0, w + 1, height + 1, diameter, diameter);
        if !region.is_invalid() && SetWindowRgn(h, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

pub fn outline(hwnd: windows::Win32::Foundation::HWND, w: i32, h: i32, k: f64, inset: i32) {
    let diameter = ((2 * CORNER) as f64 * k).round() as i32;
    // SAFETY: transfer the ring to the window on success, delete temporary regions locally.
    unsafe {
        let ring = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
        if w > 2 * inset && h > 2 * inset {
            let inner = CreateRoundRectRgn(
                inset,
                inset,
                w + 1 - inset,
                h + 1 - inset,
                diameter - 2 * inset,
                diameter - 2 * inset,
            );
            CombineRgn(Some(ring), Some(ring), Some(inner), RGN_DIFF);
            let _ = DeleteObject(inner.into());
        }
        if SetWindowRgn(hwnd, Some(ring), true) == 0 {
            let _ = DeleteObject(ring.into());
        }
    }
}

#[cfg(test)]
#[test]
fn web_font_loads_privately() {
    assert!(load().is_some());
}
