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
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pick {
    frame: Rect,
    window: Option<isize>,
}

fn contains(r: Rect, p: (i32, i32)) -> bool {
    let (x, y) = (f64::from(p.0), f64::from(p.1));
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}
fn under(p: (i32, i32), screen: Rect, windows: &[(isize, Rect)]) -> Pick {
    windows
        .iter()
        .find(|(_, r)| contains(*r, p))
        .map_or(Pick { frame: screen, window: None }, |&(id, frame)| Pick { frame, window: Some(id) })
}
fn dragged(a: (i32, i32), b: (i32, i32), scale: f64) -> bool {
    f64::from(a.0.abs_diff(b.0)).hypot(f64::from(a.1.abs_diff(b.1))) > 6.0 * scale
}
fn region(a: (i32, i32), b: (i32, i32)) -> Pick {
    let frame = logic::selection(a, b).unwrap_or_else(|| {
        Rect::new(
            a.0.min(b.0).into(),
            a.1.min(b.1).into(),
            a.0.abs_diff(b.0).max(1).into(),
            a.1.abs_diff(b.1).max(1).into(),
        )
    });
    Pick { frame, window: None }
}

/// Dim only the parts outside the target, independently on each physical display.
fn shade(d: Rect, r: Rect) -> Vec<Rect> {
    let x = r.x.clamp(d.x, d.x + d.w);
    let y = r.y.clamp(d.y, d.y + d.h);
    let right = (r.x + r.w).clamp(d.x, d.x + d.w);
    let bottom = (r.y + r.h).clamp(d.y, d.y + d.h);
    [
        Rect::new(d.x, d.y, d.w, y - d.y),
        Rect::new(d.x, bottom, d.w, d.y + d.h - bottom),
        Rect::new(d.x, y, x - d.x, bottom - y),
        Rect::new(right, y, d.x + d.w - right, bottom - y),
    ]
    .into_iter()
    .filter(|r| r.is_valid())
    .collect()
}

mod feedback;
fn choose(smooth: bool, active: &impl Fn() -> bool) -> AppResult<Pick> {
    let displays = crate::displays::list()?;
    let targets = crate::selection::capture_windows();
    let mut shields = Vec::new();
    for d in &displays {
        shields.push(overlay::popup(d.frame, 4 | 0x100, 1, false, "")?);
    }
    if shields.is_empty() {
        return Err(fail());
    }
    let cursor = feedback::Pointer::new()?;

    let mut tint = None;
    let mut began = Instant::now();
    let mut announced = None;
    let mut dim = Vec::new();
    let mut caption = None;
    let start = Instant::now();
    let mut down = None;
    let mut drag = false;
    let mut last = None;
    let mut armed = !overlay::pressed();
    let mut enter_ready = false;
    while start.elapsed() < Duration::from_secs(45) && active() {
        overlay::pump();
        let mut p = POINT::default();
        // SAFETY: synchronous reads on this worker's desktop.
        let enter = unsafe {
            if GetAsyncKeyState(VK_ESCAPE.0.into()) < 0 || GetAsyncKeyState(VK_RBUTTON.0.into()) < 0 {
                break;
            }
            GetCursorPos(&mut p).map_err(|_| fail())?;
            GetAsyncKeyState(VK_RETURN.0.into()) < 0
        };
        let pos = (p.x, p.y);
        let d = displays.iter().find(|d| contains(d.frame, pos)).ok_or_else(fail)?;
        let pressed = overlay::pressed();
        if !armed {
            armed = !pressed;
            continue;
        }
        if pressed && down.is_none() {
            down = Some((pos, d.scale, under(pos, d.frame, &targets)));
        }
        let pick = if let Some((a, scale, initial)) = down {
            drag |= dragged(a, pos, scale);
            if drag {
                region(a, pos)
            } else {
                initial
            }
        } else {
            under(pos, d.frame, &targets)
        };
        enter_ready |= !enter;
        if (enter_ready && enter) || (down.is_some() && !pressed) {
            return Ok(pick);
        }

        cursor.set(drag);
        let key = (pick.window, drag, &d.id);
        if announced.as_ref() != Some(&key) {
            let title = if drag {
                "영역".to_owned()
            } else if let Some(id) = pick.window {
                let mut name = [0; 256];
                // SAFETY: read the external caption only for this local accessibility event.
                let len = unsafe { GetWindowTextW(HWND(id as _), &mut name) };
                if len > 0 {
                    String::from_utf16_lossy(&name[..len as usize])
                } else {
                    "창".to_owned()
                }
            } else {
                "전체 화면".to_owned()
            };
            feedback::announce(shields[0].0, &title);
            announced = Some(key);
        }
        if last != Some((pick.frame, key)) {
            last = Some((pick.frame, key));
            dim.clear();
            caption = None;
            tint = None;
            if drag {
                for screen in &displays {
                    for part in shade(screen.frame, pick.frame) {
                        dim.push(overlay::popup(part, 4 | 0x100, 64, true, "")?);
                    }
                }
                caption = Some(feedback::pill(pick.frame, d, pos)?);
            } else {
                began = Instant::now();
                tint = Some(feedback::highlight(pick.frame, d.scale, pick.window.is_some())?);
            }
        }
        if let Some(highlight) = &tint {
            highlight.fade(if smooth { began.elapsed().as_secs_f32() / 0.11 } else { 1. });
        }
    }
    drop(caption);
    Err(AppError::new(ErrorCode::Cancelled, "스크린샷을 취소했습니다."))
}

/// Run on a dedicated worker so physical cursor, monitor and GDI coordinates agree.
pub fn capture(whole: bool, active: impl Fn() -> bool) -> AppResult<(Vec<u8>, f64)> {
    capture_on_display(whole, active).map(|(png, scale, _)| (png, scale))
}

pub fn capture_on_display(whole: bool, active: impl Fn() -> bool) -> AppResult<(Vec<u8>, f64, Rect)> {
    capture_with_motion(whole, false, active)
}
pub fn capture_with_motion(whole: bool, reduce: bool, active: impl Fn() -> bool) -> AppResult<(Vec<u8>, f64, Rect)> {
    let _guard =
        CAPTURE.try_lock().map_err(|_| AppError::new(ErrorCode::Conflict, "이미 스크린샷을 찍고 있습니다."))?;
    // SAFETY: the caller dedicates this thread to capture.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.0.is_null() {
        return Err(fail());
    }
    let smooth = !reduce && feedback::animations();
    let target = if whole { Pick { frame: overlay::display()?.frame, window: None } } else { choose(smooth, &active)? };
    let r = target.frame;
    let display = crate::displays::list()?
        .into_iter()
        .max_by(|a, b| a.frame.overlap(&r).total_cmp(&b.frame.overlap(&r)))
        .ok_or_else(fail)?;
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
                // The full window includes invisible resize borders. Move the origin so only the DWM frame fits.
                let printed = target.window.is_some_and(|id| {
                    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
                    let h = HWND(id as _);
                    let Some((outer, visible)) = crate::windows::frames(h) else { return false };
                    if visible != r || IsIconic(h).as_bool() {
                        return false;
                    }
                    let mut origin = POINT::default();
                    if !SetViewportOrgEx(mem, outer.x as i32 - x, outer.y as i32 - y, Some(&mut origin)).as_bool() {
                        return false;
                    }
                    let ok = PrintWindow(h, mem, PRINT_WINDOW_FLAGS(2)).as_bool();
                    let _ = SetViewportOrgEx(mem, origin.x, origin.y, None);
                    ok
                });
                let copied = if printed {
                    Ok(())
                } else {
                    BitBlt(mem, 0, 0, width, height, Some(dc), x, y, SRCCOPY | CAPTUREBLT)
                };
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
    .map(|png| {
        if smooth {
            feedback::flash(r);
        }
        (png, display.scale, display.frame)
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_visible_hit_and_background() {
        let screen = Rect::new(-1920., 0., 1920., 1080.);
        let windows = [(1, Rect::new(-80., 5., 100., 70.)), (2, Rect::new(-200., 0., 210., 120.))];
        assert_eq!(under((-70, 20), screen, &windows).window, Some(1));
        assert_eq!(under((-90, 20), screen, &windows).window, Some(2));
        assert_eq!(under((-300, 20), screen, &windows), Pick { frame: screen, window: None });
        assert_eq!(shade(screen, windows[0].1).iter().map(|r| r.w * r.h).sum::<f64>(), 1920. * 1080. - 80. * 70.);
    }
    #[test]
    fn threshold_uses_starting_scale() {
        assert!(!dragged((-100, 30), (-88, 30), 2.0));
        assert!(dragged((-100, 30), (-87, 30), 2.0));
        assert!(dragged((0, 0), (5, 5), 1.0));
        assert_eq!(region((10, 20), (-10, -10)).frame, Rect::new(-10., -10., 20., 30.));
    }
}
