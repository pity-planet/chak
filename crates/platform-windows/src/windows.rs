use crate::{
    apps,
    displays::{info, rect, wide},
    logic::*,
};
use ::windows::{
    core::{Owned, BOOL, PWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Security::*,
        Storage::Packaging::Appx::GetApplicationUserModelId,
        System::Threading::*,
        UI::WindowsAndMessaging::*,
    },
};
use ol_core::{
    window::{Rect, WindowInfo},
    AppError, AppResult, ErrorCode,
};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread::sleep,
    time::Duration,
};
fn missing() -> AppError {
    AppError::new(ErrorCode::NotFound, "창을 찾지 못했습니다.")
}

fn timeout() -> AppError {
    AppError::new(ErrorCode::Timeout, "앱이 응답하지 않습니다.")
}

fn failed() -> AppError {
    AppError::internal("창을 조절하지 못했습니다.")
}

fn security(p: HANDLE) -> Option<(LUID, u32)> {
    let mut token = HANDLE::default();
    let mut stats = TOKEN_STATISTICS::default();
    let mut buf = [0u64; 64];
    let mut n = 0;
    // SAFETY: owned query token, aligned buffers; SID remains in buf.
    unsafe {
        OpenProcessToken(p, TOKEN_QUERY, &mut token).ok()?;
        let t = Owned::new(token);
        GetTokenInformation(
            *t,
            TokenStatistics,
            Some((&mut stats as *mut TOKEN_STATISTICS).cast()),
            size_of_val(&stats) as _,
            &mut n,
        )
        .ok()?;
        GetTokenInformation(*t, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as _, &mut n)
            .ok()?;
        let sid = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some((stats.AuthenticationId, *GetSidSubAuthority(sid, last.into())))
    }
}

fn identity(h: HWND) -> Option<(Key, Owned<HANDLE>)> {
    let mut pid = 0;
    let mut start = FILETIME::default();
    let mut rest = [FILETIME::default(); 3];
    // SAFETY: query-only process handle and distinct FILETIME outputs.
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let [a, b, c] = &mut rest;
        GetProcessTimes(*p, &mut start, a, b, c).ok()?;
        Some((Key(h.0 as usize, pid, (start.dwHighDateTime as u64) << 32 | start.dwLowDateTime as u64), p))
    }
}

pub(crate) fn frames(h: HWND) -> Option<(Rect, Rect)> {
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    // SAFETY: DWM writes one RECT.
    unsafe {
        GetWindowRect(h, &mut outer).ok()?;
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut visible as *mut RECT).cast(),
            size_of::<RECT>() as _,
        )
        .ok()?;
    }
    let v = rect(visible);
    v.is_valid().then_some((rect(outer), v))
}

fn package(p: HANDLE) -> Option<String> {
    let mut aid = [0; 256];
    let mut len = 256;
    // SAFETY: len is the capacity in UTF-16 units.
    let status = unsafe { GetApplicationUserModelId(p, &mut len, Some(PWSTR(aid.as_mut_ptr()))) };
    (status.is_ok() && aid[0] != 0).then(|| wide(&aid))
}

extern "system" fn child_package(h: HWND, out: LPARAM) -> BOOL {
    let Some((_, p)) = identity(h) else { return BOOL(1) };
    // SAFETY: synchronous enumeration owns the output slot.
    unsafe {
        if let (Some((user, level)), Some((other, target))) = (security(GetCurrentProcess()), security(*p)) {
            if user == other && level >= target {
                if let Some(id) = package(*p) {
                    *(out.0 as *mut Option<String>) = Some(id);
                    return BOOL(0);
                }
            }
        }
    }
    BOOL(1)
}

fn inspect(h: HWND) -> Option<WindowInfo> {
    let (key, p) = identity(h)?;
    let mut title = [0; 2048];
    let mut class = [0; 256];
    let mut cloak = 0u32;
    let mut path = vec![0; 32768];
    let mut n = path.len() as u32;

    // SAFETY: foreign HWND only; caption uses the OS cache, all outputs are sized.
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetAncestor(h, GA_ROOT) != h {
            return None;
        }
        let (user, level) = security(GetCurrentProcess())?;
        let (other, target) = security(*p)?;
        if user != other || level < target {
            return None;
        }
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloak as *mut u32).cast(), 4).ok()?;
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let filter = Filter {
            cloaked: cloak != 0,
            owned: GetWindow(h, GW_OWNER).is_ok(),
            tool: ex & WS_EX_TOOLWINDOW.0 != 0,
            app: ex & WS_EX_APPWINDOW.0 != 0,
            ..Default::default()
        };
        if GetClassNameW(h, &mut class) == 0 || GetWindowTextW(h, &mut title) == 0 {
            return None;
        }
        let title = wide(&title);
        if !filter.accepts(&wide(&class), &title) {
            return None;
        }
        QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?;
        let path = wide(&path[..n as usize]);
        // The windows of store apps belong to one program of the system, whose name says nothing.
        let app_name = if wide(&class) == "ApplicationFrameWindow" { title.clone() } else { crate::names::of(&path) };
        let app_id = package(*p)
            .or_else(|| {
                if wide(&class) != "ApplicationFrameWindow" {
                    return None;
                }
                let mut result: Option<String> = None;
                let _ = EnumChildWindows(Some(h), Some(child_package), LPARAM(&mut result as *mut _ as _));
                result
            })
            .unwrap_or_else(|| apps::desktop_id(&path));
        let display = info(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST))?;
        let minimized = IsIconic(h).as_bool();
        // A minimized window reports a parked position near -32000, so ask for its normal place instead.
        let bounds = match frames(h) {
            Some((_, visible)) if !minimized => visible,
            _ if minimized => {
                let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as _, ..Default::default() };
                GetWindowPlacement(h, &mut placement).ok()?;
                let mut r = rect(placement.rcNormalPosition);
                if !filter.tool {
                    r.x += display.work_area.x - display.frame.x;
                    r.y += display.work_area.y - display.frame.y;
                }

                r
            }

            _ => return None,
        };
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let fullscreen = !minimized
            && !IsZoomed(h).as_bool()
            && bounds.distance(&display.frame) <= 1.
            && crate::logic::without_frame(
                style & WS_CAPTION.0 == WS_CAPTION.0,
                wide(&class) == "ApplicationFrameWindow",
                display.work_area == display.frame,
            );
        if identity(h)?.0 != key {
            return None;
        }
        Some(WindowInfo {
            id: key.encode(),
            app_id,
            app_name,
            title: Some(title),
            bounds,
            display_id: Some(display.id),
            minimized,
            focused: GetForegroundWindow() == h,
            movable: !fullscreen,
            resizable: !fullscreen && style & WS_THICKFRAME.0 != 0,
            fullscreen,
        })
    }
}

/// How the other parts know this window, if it is one that can be used.
pub(crate) fn id_of(h: HWND) -> Option<String> {
    identity(h).map(|(k, _)| k.encode())
}

pub fn list() -> AppResult<Vec<WindowInfo>> {
    extern "system" fn collect(h: HWND, p: LPARAM) -> BOOL {
        // SAFETY: callback is synchronous and the vector is exclusively borrowed.
        unsafe { (&mut *(p.0 as *mut Vec<HWND>)).push(h) }
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: handles remains live during enumeration.
    unsafe { EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as _)) }
        .map_err(|_| AppError::internal("창 목록을 읽지 못했습니다."))?;
    Ok(handles.into_iter().filter_map(inspect).collect())
}

/// The app of the first of these processes that has an ordinary window.
pub fn app_of(pids: &[i32]) -> Option<String> {
    let all = list().ok()?;
    let owner = |w: &WindowInfo| Key::parse(&w.id).and_then(|k| i32::try_from(k.1).ok());
    pids.iter().find_map(|p| all.iter().find(|w| owner(w) == Some(*p)).map(|w| w.app_id.clone()))
}

/// The window of another app that was last in front.
static LAST: AtomicUsize = AtomicUsize::new(0);
pub fn came(h: HWND) {
    if inspect(h).is_some() {
        LAST.store(h.0 as usize, Ordering::Relaxed);
    }
}

/// Only who is in front may hand that on, so this has to come before a window of ours is hidden.
pub fn give_back() {
    // SAFETY: handles are only compared and looked up by the system.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        let last = HWND(LAST.load(Ordering::Relaxed) as _);
        if pid == std::process::id() && IsWindowVisible(last).as_bool() && !IsIconic(last).as_bool() {
            let _ = SetForegroundWindow(last);
        }
    }
}

/// The same when a panel goes. If the settings were opened out of it they are in front by now, and stay there.
pub fn give_back_from_panel() {
    // SAFETY: a handle that is only asked about.
    let panel = unsafe { GetWindowLongW(GetForegroundWindow(), GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    if panel {
        give_back();
    }
}

/// The window the person works in. A panel of ours has to take the keyboard here, but it is not what "the current window"
/// means to who opened it.
pub fn foreground() -> AppResult<Option<WindowInfo>> {
    // SAFETY: no pointers.
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
            return Ok(inspect(HWND(LAST.load(Ordering::Relaxed) as _)).filter(|w| !w.minimized));
        }
        Ok(inspect(h).filter(|w| w.focused))
    }
}

pub fn lookup(id: &str) -> AppResult<(HWND, WindowInfo)> {
    let k = Key::parse(id).ok_or_else(|| AppError::invalid("창을 찾지 못했습니다."))?;
    let h = HWND(k.0 as _);
    inspect(h).filter(|w| w.id == id).map(|w| (h, w)).ok_or_else(missing)
}

pub(crate) fn check(h: HWND, id: &str) -> AppResult<()> {
    identity(h).filter(|(k, _)| k.encode() == id).map(|_| ()).ok_or_else(missing)
}

pub(crate) fn ready(h: HWND, id: &str) -> AppResult<()> {
    // SAFETY: WM_NULL carries no pointers.
    let response = unsafe {
        SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 150, None)
    };
    check(h, id)?;
    if response.0 == 0 {
        return Err(timeout());
    }
    Ok(())
}

fn show(h: HWND, id: &str, m: bool, normal: bool) -> AppResult<()> {
    ready(h, id)?;
    // SAFETY: validated window, asynchronous requests only.
    unsafe {
        for i in 0..30 {
            check(h, id)?;
            let iconic = IsIconic(h).as_bool();
            if iconic == m && (!normal || !IsZoomed(h).as_bool()) {
                return Ok(());
            }
            if (i == 0 || normal && i == 12)
                && !ShowWindowAsync(h, if m { SW_SHOWMINNOACTIVE } else { SW_RESTORE }).as_bool()
            {
                return Err(failed());
            }
            sleep(Duration::from_millis(12))
        }
    }
    Err(timeout())
}

pub fn minimize(id: &str, m: bool) -> AppResult<()> {
    show(lookup(id)?.0, id, m, false)
}

/// Out of the taskbar again, without the keyboard.
pub fn unfold(id: &str) -> AppResult<()> {
    let h = lookup(id)?.0;
    ready(h, id)?;
    // SAFETY: validated window, an asynchronous request only.
    if unsafe { ShowWindowAsync(h, SW_SHOWNOACTIVATE) }.as_bool() {
        Ok(())
    } else {
        Err(failed())
    }
}
/// Whether two processes run the same file, which has to be known for both.
pub fn same_program(a: u32, b: u32) -> bool {
    let file = |pid: u32| {
        let mut path = vec![0; 32768];
        let mut n = path.len() as u32;
        // SAFETY: a handle that may only ask, and a buffer of the size given.
        unsafe {
            let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
            QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?;
        }
        Some(wide(&path[..n as usize]).to_lowercase())
    };
    a != 0 && b != 0 && file(a).is_some_and(|f| file(b) == Some(f))
}
/// The app in front, also when it has no window that could be moved.
pub fn front_app() -> Option<String> {
    // SAFETY: a handle that is only asked about, and a buffer of the size given.
    unsafe {
        let h = GetForegroundWindow();
        if let Some(w) = inspect(h) {
            return Some(w.app_id);
        }
        let (_, p) = identity(h)?;
        let mut path = vec![0; 32768];
        let mut n = path.len() as u32;
        QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?;
        Some(package(*p).unwrap_or_else(|| apps::desktop_id(&wide(&path[..n as usize]))))
    }
}

/// Gives a window the keyboard.
pub fn to_front(h: HWND) -> bool {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    // SAFETY: the system checks the window. An input without any content.
    unsafe {
        // Only who had the last input may do so. An empty one of ours, which nobody receives, counts as that.
        let done = SetForegroundWindow(h).as_bool();
        if done && GetForegroundWindow() == h {
            return true;
        }
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        SetForegroundWindow(h).as_bool()
    }
}

/// Puts a window of ours above all others and gives it the keyboard. Windows refuses the second to an app that was not
/// used just now, and the window would stay behind; going above for a moment it refuses to no one.
pub fn raise(h: isize) {
    use ::windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };
    let h = HWND(h as *mut _);
    for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
        // SAFETY: the system checks the window; neither its place on the screen nor its size changes.
        let _ = unsafe { SetWindowPos(h, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW) };
    }
    to_front(h);
}

pub fn activate(id: &str) -> AppResult<()> {
    let h = lookup(id)?.0;
    show(h, id, false, false)?;
    // SAFETY: validated foreign window; OS controls focus policy.
    unsafe {
        let done = to_front(h);
        if !done {
            return Err(AppError::new(ErrorCode::PermissionDenied, "창을 앞으로 가져오지 못했습니다."));
        }
        for _ in 0..20 {
            check(h, id)?;
            if GetForegroundWindow() == h {
                return Ok(());
            }
            sleep(Duration::from_millis(10))
        }
    }
    Err(timeout())
}

pub fn close(id: &str) -> AppResult<()> {
    let h = lookup(id)?.0;
    // SAFETY: WM_CLOSE has no pointer payload.
    unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|_| failed())
}

fn stable(h: HWND, id: &str, old: Option<Rect>) -> AppResult<(Rect, Rect)> {
    let mut prev = None;
    let mut repeats = 0;
    for i in 0..22 {
        sleep(Duration::from_millis(14));
        check(h, id)?;
        let pair = frames(h).ok_or_else(failed)?;
        if prev == Some(pair) {
            repeats += 1
        } else {
            repeats = 0
        }
        if repeats >= 2 && (old != Some(pair.1) || i >= 14) {
            return Ok(pair);
        }
        prev = Some(pair)
    }
    Err(timeout())
}

pub fn place(id: &str, r: Rect) -> AppResult<Rect> {
    let invalid = || AppError::invalid("창 위치 값이 올바르지 않습니다.");
    adjust(r, r, r).ok_or_else(invalid)?;
    let (h, w) = lookup(id)?;
    if w.fullscreen {
        return Err(AppError::unsupported("전체 화면에서는 창을 옮길 수 없습니다. 전체 화면을 먼저 해제하세요."));
    }
    show(h, id, false, true)?;
    let mut pair = stable(h, id, None)?;
    for _ in 0..2 {
        if lookup(id)?.1.fullscreen {
            return Err(AppError::unsupported("전체 화면에서는 창을 옮길 수 없습니다. 전체 화면을 먼저 해제하세요."));
        }
        let [x, y, width, height] = adjust(r, pair.0, pair.1).ok_or_else(invalid)?;
        // SAFETY: checked coordinates and window; no z-order or focus change.
        unsafe {
            SetWindowPos(
                h,
                None,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            )
        }
        .map_err(|_| failed())?;
        pair = stable(h, id, Some(pair.1))?;
        if adjust(r, pair.0, pair.1) == Some([x, y, width, height]) {
            break;
        }
    }
    Ok(pair.1)
}

/// The name of the file a window belongs to, without its ending.
pub(crate) fn program(h: HWND) -> Option<String> {
    let (_, p) = identity(h)?;
    let mut path = vec![0; 32768];
    let mut n = path.len() as u32;
    // SAFETY: a sized buffer and its length.
    unsafe { QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n) }.ok()?;
    let path = wide(&path[..n as usize]);
    Some(std::path::Path::new(&path).file_stem()?.to_string_lossy().into_owned())
}

pub fn fullscreen(id: &str, on: bool) -> AppResult<()> {
    let (h, w) = lookup(id)?;
    if w.fullscreen == on {
        return Ok(());
    }
    if on {
        return Err(AppError::unsupported("Windows에서는 다른 앱을 전체 화면으로 바꿀 수 없습니다."));
    }
    ready(h, id)?;
    let program = program(h).unwrap_or_default().to_ascii_lowercase();
    // Only address the validated HWND. Never inject input into the foreground queue.
    // SAFETY: these messages contain no pointers.
    unsafe {
        if matches!(program.as_str(), "chrome" | "msedge" | "firefox" | "brave" | "vivaldi") {
            use ::windows::Win32::UI::Input::KeyboardAndMouse::VK_F11;
            let key = WPARAM(VK_F11.0 as usize);
            PostMessageW(Some(h), WM_KEYDOWN, key, LPARAM(0x570001)).map_err(|_| failed())?;
            PostMessageW(Some(h), WM_KEYUP, key, LPARAM(0xc0570001u32 as i32 as isize)).map_err(|_| failed())?;
        } else {
            PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0)).map_err(|_| failed())?;
        }
    }
    for _ in 0..40 {
        sleep(Duration::from_millis(30));
        check(h, id)?;
        if !lookup(id)?.1.fullscreen {
            stable(h, id, None)?;
            if !lookup(id)?.1.fullscreen {
                return Ok(());
            }
        }
    }
    Err(AppError::unsupported("전체 화면을 해제하지 못했습니다. 직접 해제한 뒤 다시 시도하세요."))
}
