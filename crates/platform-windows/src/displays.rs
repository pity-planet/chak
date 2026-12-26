use ::windows::{
    core::{BOOL, PCWSTR},
    Win32::{Foundation::*, Graphics::Gdi::*, UI::HiDpi::*},
};
use ol_core::{
    window::{Display, Rect},
    AppError, AppResult,
};
pub fn rect(r: RECT) -> Rect {
    Rect::new(r.left.into(), r.top.into(), r.right as f64 - r.left as f64, r.bottom as f64 - r.top as f64)
}

pub fn wide(w: &[u16]) -> String {
    String::from_utf16_lossy(w.split(|c| *c == 0).next().unwrap_or_default())
}

pub fn info(m: HMONITOR) -> Option<Display> {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of_val(&mi) as _;
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as _, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    // SAFETY: sized output records and terminated GDI device name.
    unsafe {
        if !GetMonitorInfoW(m, &mut mi.monitorInfo).as_bool() {
            return None;
        }
        let _ = EnumDisplayDevicesW(PCWSTR(mi.szDevice.as_ptr()), 0, &mut d, 1);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    let device = wide(&mi.szDevice);
    let path = wide(&d.DeviceID);
    let name = wide(&d.DeviceString);
    let i = mi.monitorInfo;
    Some(Display {
        id: format!("M-{:016x}", crate::logic::hash(if path.is_empty() { &device } else { &path })),
        name: if name.is_empty() { device } else { name },
        frame: rect(i.rcMonitor),
        work_area: rect(i.rcWork),
        scale: x as f64 / 96.,
        primary: i.dwFlags & 1 != 0,
    })
}

pub fn list() -> AppResult<Vec<Display>> {
    extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> BOOL {
        if let Some(d) = info(m) {
            // SAFETY: synchronous callback borrows the caller's vector.
            unsafe { (&mut *(p.0 as *mut Vec<Display>)).push(d) }
        }
        BOOL(1)
    }
    let mut v = Vec::new();
    // SAFETY: vector lives through enumeration.
    unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut v as *mut _ as _)) }
        .ok()
        .map_err(|_| AppError::internal("화면 목록을 읽지 못했습니다."))?;
    Ok(v)
}
