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

/// Physical active area reported by the monitor, in tenths of mm.
pub fn millimetres(frame: Rect) -> Option<(i32, i32)> {
    use windows::core::PCWSTR;
    let center = POINT { x: (frame.x + frame.w / 2.) as i32, y: (frame.y + frame.h / 2.) as i32 };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of_val(&info) as _;
    // SAFETY: copied device name is NUL-terminated, and the DC is local.
    let (w, h) = unsafe {
        let m = MonitorFromPoint(center, MONITOR_DEFAULTTONULL);
        if !GetMonitorInfoW(m, (&raw mut info).cast()).as_bool() {
            return None;
        }
        let dc = CreateDCW(None, PCWSTR(info.szDevice.as_ptr()), None, None);
        if dc.is_invalid() {
            return None;
        }
        let dims = (GetDeviceCaps(Some(dc), HORZSIZE), GetDeviceCaps(Some(dc), VERTSIZE));
        let _ = DeleteDC(dc);
        dims
    };
    let ratio = (f64::from(w) / f64::from(h)) / (frame.w / frame.h);
    ((50..=4000).contains(&w) && (50..=4000).contains(&h) && (0.9..=1.1).contains(&ratio)).then_some((10 * w, 10 * h))
}
/// Short-lived, non-activating labels. All windows belong to this thread.
pub fn identify() {
    use windows::{
        core::{w, PCWSTR},
        Win32::UI::WindowsAndMessaging::*,
    };
    std::thread::spawn(|| {
        let mut labels = Vec::new();
        for (i, d) in list().unwrap_or_default().into_iter().take(32).enumerate() {
            let name: Vec<u16> = format!("{}   {}", d.name, i + 1).encode_utf16().chain([0]).collect();
            let r = d.frame;
            let width = (300. * d.scale).round() as i32;
            let height = (54. * d.scale).round() as i32;
            // SAFETY: STATIC copies the title. Handles are used only on this thread.
            unsafe {
                if let Ok(h) = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                    w!("STATIC"),
                    PCWSTR(name.as_ptr()),
                    WS_POPUP | WS_VISIBLE | WINDOW_STYLE(0x201),
                    (r.x + r.w / 2.) as i32 - width / 2,
                    (r.y + r.h / 2.) as i32 - height / 2,
                    width,
                    height,
                    None,
                    None,
                    None,
                    None,
                ) {
                    labels.push(h);
                }
            }
        }
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(2) {
            let mut msg = MSG::default();
            // SAFETY: only messages of our own labels are dispatched.
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        for h in labels {
            // SAFETY: created above by this thread.
            let _ = unsafe { DestroyWindow(h) };
        }
    });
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
