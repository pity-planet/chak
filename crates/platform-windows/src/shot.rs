use crate::{logic, overlay};
use ol_core::{window::Rect, AppError, AppResult, ErrorCode};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*, Imaging::*},
    System::Com::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::SHCreateMemStream, WindowsAndMessaging::*},
};

static CAPTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn busy() -> bool {
    CAPTURE.try_lock().is_err()
}

fn fail() -> AppError {
    AppError::internal("화면을 찍지 못했습니다. 다시 시도하세요.")
}
fn choose(active: &impl Fn() -> bool) -> AppResult<Rect> {
    let mut shields = Vec::new();
    for d in crate::displays::list()? {
        shields.push(overlay::popup(d.frame, 4 | 0x100, 90, false, "")?);
    }
    if shields.is_empty() {
        return Err(fail());
    }
    let preview = crate::preview::Preview::default();
    let start = Instant::now();
    let mut anchor = None;
    let mut last = None;
    let mut armed = !overlay::pressed();
    while start.elapsed() < Duration::from_secs(45) && active() {
        overlay::pump();
        let mut p = POINT::default();
        // SAFETY: current key state and a writable cursor point on this desktop.
        unsafe {
            if GetAsyncKeyState(VK_ESCAPE.0.into()) < 0 || GetAsyncKeyState(VK_RBUTTON.0.into()) < 0 {
                break;
            }
            GetCursorPos(&mut p).map_err(|_| fail())?;
        }
        let pos = (p.x, p.y);
        if overlay::pressed() {
            if !armed {
                continue;
            }
            let a = *anchor.get_or_insert(pos);
            if last != Some(pos) {
                preview.show(logic::selection(a, pos))?;
                last = Some(pos);
            }
        } else if let Some(a) = anchor {
            preview.show(None)?;
            return logic::selection(a, pos).ok_or_else(|| AppError::invalid("찍을 영역을 드래그하세요."));
        } else {
            armed = true;
        }
    }
    Err(AppError::new(ErrorCode::Cancelled, "스크린샷을 취소했습니다."))
}

/// Run on a dedicated worker so physical cursor, monitor and GDI coordinates agree.
pub fn capture(whole: bool, active: impl Fn() -> bool) -> AppResult<(Vec<u8>, f64)> {
    let _guard =
        CAPTURE.try_lock().map_err(|_| AppError::new(ErrorCode::Conflict, "이미 스크린샷을 찍고 있습니다."))?;
    // SAFETY: the caller dedicates this thread to capture.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.0.is_null() {
        return Err(fail());
    }
    let r = if whole { overlay::display()?.frame } else { choose(&active)? };
    let scale = crate::displays::list()?
        .into_iter()
        .max_by(|a, b| a.frame.overlap(&r).total_cmp(&b.frame.overlap(&r)))
        .ok_or_else(fail)?
        .scale;
    let [x, y, width, height] = logic::adjust(r, r, r).ok_or_else(fail)?;
    if i64::from(width) * i64::from(height) > 64_000_000 || !active() {
        return Err(fail());
    }
    crate::apps::shell(move |_| {
        // SAFETY: fresh STA, handles are local and cleaned up even on failure.
        unsafe {
            if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).0.is_null() {
                return Err(fail());
            }
            DwmFlush().map_err(|_| fail())?;
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|_| fail())?;
            let dc = GetDC(None);
            if dc.is_invalid() {
                return Err(fail());
            }
            let mem = CreateCompatibleDC(Some(dc));
            let bitmap = CreateCompatibleBitmap(dc, width, height);
            let source = (|| {
                if mem.is_invalid() || bitmap.is_invalid() {
                    return Err(fail());
                }
                let old = SelectObject(mem, bitmap.into());
                if old.is_invalid() {
                    return Err(fail());
                }
                let copied = BitBlt(mem, 0, 0, width, height, Some(dc), x, y, SRCCOPY | CAPTUREBLT);
                if SelectObject(mem, old).is_invalid() {
                    return Err(fail());
                }
                copied.map_err(|_| fail())?;
                factory.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha).map_err(|_| fail())
            })();
            let released = mem.is_invalid() || DeleteDC(mem).as_bool();
            let deleted = bitmap.is_invalid() || DeleteObject(bitmap.into()).as_bool();
            if ReleaseDC(None, dc) == 0 || !released || !deleted {
                return Err(fail());
            }
            encode(&factory, &source?, width as _, height as _).map_err(|_| fail())
        }
    })
    .map(|png| (png, scale))
}
fn encode(
    factory: &IWICImagingFactory,
    source: &IWICBitmap,
    width: u32,
    height: u32,
) -> windows::core::Result<Vec<u8>> {
    // SAFETY: WIC and stream handles stay on their STA, reads bounded by the supplied slice.
    unsafe {
        let stream = SHCreateMemStream(None).ok_or(E_FAIL)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let converted = WICConvertBitmapSource(&GUID_WICPixelFormat24bppBGR, source)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat24bppBGR {
            return Err(E_FAIL.into());
        }
        frame.WriteSource(&converted, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut data = Vec::new();
        loop {
            let mut buf = [0u8; 8192];
            let mut n = 0;
            stream.Read(buf.as_mut_ptr().cast(), buf.len() as _, Some(&mut n)).ok()?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n as usize])
        }
        Ok(data)
    }
}

/// Transfer a top-down 32-bit DIB to the system clipboard.
pub fn copy(width: u32, height: u32, mut rgba: Vec<u8>) -> AppResult<()> {
    use windows::Win32::System::{DataExchange::*, Memory::*, Ole::CF_DIB};
    let bad = || AppError::internal("스크린샷을 클립보드에 복사하지 못했습니다.");
    let pixels = u64::from(width) * u64::from(height);
    if !(1..=64_000_000).contains(&pixels) || rgba.len() != pixels as usize * 4 {
        return Err(bad());
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let header = [40i32, width as i32, -(height as i32), 1 | (32 << 16), 0, 0, 0, 0, 0, 0];
    // SAFETY: a hidden static window owns the clipboard. Transfer the movable block only on success.
    unsafe {
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            windows::core::w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .map_err(|_| bad())?;
        let _owner = overlay::Popup(owner);
        let mem = GlobalAlloc(GMEM_MOVEABLE, 40 + rgba.len()).map_err(|_| bad())?;
        let result = (|| {
            let p = GlobalLock(mem).cast::<u8>();
            if p.is_null() {
                return Err(bad());
            }
            std::ptr::copy_nonoverlapping(header.as_ptr().cast::<u8>(), p, 40);
            std::ptr::copy_nonoverlapping(rgba.as_ptr(), p.add(40), rgba.len());
            // The final unlock returns zero with ERROR_SUCCESS.
            SetLastError(ERROR_SUCCESS);
            if GlobalUnlock(mem).is_err() && GetLastError() != ERROR_SUCCESS {
                return Err(bad());
            }
            OpenClipboard(Some(owner)).map_err(|_| bad())?;
            let sent = EmptyClipboard().and_then(|()| SetClipboardData(CF_DIB.0.into(), Some(HANDLE(mem.0))));
            if CloseClipboard().is_err() {
                eprintln!("클립보드 닫기 실패");
            }
            sent.map(drop).map_err(|_| bad())
        })();
        if result.is_err() && GlobalFree(Some(mem)).is_err() {
            eprintln!("캡처 메모리 해제 실패");
        }
        result
    }
}
