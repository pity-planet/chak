use crate::{apps, displays, windows as win};
use ol_core::window::*;
use ol_core::{AppError, AppResult, CapabilityInfo, CapabilityState, PlatformAdapter};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use ol_core::platform::*;
#[derive(Default)]
pub struct WinAdapter {
    preview: crate::preview::Preview,
    backspace: crate::backspace::Backspace,
}

fn offset(at: i64) -> Option<i32> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::*;
    let ticks = crate::logic::file_ticks(at)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut wall = FILETIME::default();
    // SAFETY: buffers are valid and None selects the system time zone.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).ok()?;
        // Read the wall clock as UTC to keep repeated hours distinct.
        SystemTimeToFileTime(&local, &mut wall).ok()?;
    }
    crate::logic::offset_minutes(ticks, (i64::from(wall.dwHighDateTime) << 32) | i64::from(wall.dwLowDateTime))
}

impl PlatformAdapter for WinAdapter {
    fn chime(&self) -> AppResult<()> {
        use windows::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
        // SAFETY: predefined system sound.
        unsafe { MessageBeep(MB_ICONINFORMATION) }.map_err(|_| AppError::internal("알림음을 재생하지 못했습니다."))
    }

    fn local_offset(&self, at: i64) -> i32 {
        offset(at).unwrap_or_default()
    }

    fn os_name(&self) -> &'static str {
        "Windows"
    }

    fn capabilities(&self) -> Vec<CapabilityInfo> {
        let mut caps = vec![
            CapabilityInfo::available("startup_apps", "시작 앱 설정").with_settings(),
            CapabilityInfo::available("spaces_switch", "가상 데스크톱 전환"),
            CapabilityInfo::unavailable(
                "elevated_windows",
                "관리자 권한으로 실행한 앱",
                CapabilityState::Unsupported,
                "보안을 위해 관리자 권한으로 실행한 앱의 창은 옮기지 않습니다.",
            ),
        ];
        for &(id, label, reason, _) in crate::UNAVAILABLE {
            caps.push(CapabilityInfo::unavailable(id, label, CapabilityState::Unsupported, reason));
        }
        caps
    }

    fn open_settings(&self, capability_id: &str) -> AppResult<()> {
        let uri: PCWSTR = match capability_id {
            "accessibility" => return Err(AppError::unsupported("Windows에서는 필요하지 않은 권한입니다.")),
            "displays" => w!("ms-settings:display"),
            "bluetooth" => w!("ms-settings:bluetooth"),
            "touchpad" => w!("ms-settings:devices-touchpad"),
            "startup_apps" => w!("ms-settings:startupapps"),
            _ => return Err(AppError::unsupported("시스템 설정에서 열 수 없는 항목입니다.")),
        };
        // SAFETY: every pointer is a static, NUL-terminated wide string or null.
        let r = unsafe { ShellExecuteW(None, w!("open"), uri, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // ShellExecuteW reports success with a value above 32.
        if r.0 as isize > 32 {
            Ok(())
        } else {
            Err(AppError::internal("시스템 설정을 열지 못했습니다."))
        }
    }

    /// A window that is hidden would be lost if this app ended before showing it again. In the taskbar it is as well out of
    /// the way, and the person can always reach it.
    fn hide_app(&self, id: &str, hidden: bool) -> AppResult<()> {
        let app = win::lookup(id)?.1.app_id;
        for w in win::list()?.into_iter().filter(|w| w.app_id == app && w.minimized != hidden) {
            if hidden {
                win::minimize(&w.id, true)?;
            } else {
                win::unfold(&w.id)?;
            }
        }
        Ok(())
    }
    fn is_away(&self, id: &str) -> bool {
        win::lookup(id).is_ok_and(|(_, w)| w.minimized)
    }
    fn open_behind(&self, id: &str) -> AppResult<()> {
        apps::launch(id, true)
    }
    fn front_app(&self) -> Option<String> {
        win::front_app()
    }
    fn load(&self) -> Option<Load> {
        crate::load::load()
    }
    fn press_at(&self, _id: &str, _x: f64, _y: f64) -> AppResult<()> {
        Err(AppError::unsupported(crate::BACKGROUND))
    }
    fn watch_presence(&self, listener: std::sync::Arc<dyn Fn(Presence) + Send + Sync>) -> AppResult<()> {
        crate::events::presence(listener)
    }
    fn watch_displays(&self, listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        crate::events::displays(listener)
    }
    fn watch_audio(&self, listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        crate::events::audio(listener)
    }
    fn fetch(&self, url: &str) -> AppResult<Vec<u8>> {
        crate::net::fetch(url)
    }
    fn fetch_long(&self, url: &str, largest: usize) -> AppResult<Vec<u8>> {
        crate::net::fetch_long(url, largest)
    }
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        wait: std::time::Duration,
    ) -> AppResult<(u16, Vec<u8>)> {
        crate::net::post(url, headers, body, wait)
    }
    fn snapshot_support(&self) -> AppResult<()> {
        Ok(())
    }
    fn document_url(&self, id: &str) -> AppResult<Option<String>> {
        let (_, w) = win::lookup(id)?;
        let file = w.title.as_deref().and_then(crate::papers::shown);
        Ok(file.and_then(|f| crate::papers::address(&f)))
    }
    fn open_document(&self, _app: &str, path: &str) -> AppResult<()> {
        self.open_path(std::path::Path::new(path))
    }
    fn open_path(&self, path: &std::path::Path) -> AppResult<()> {
        // What would run instead of being shown is left to the Explorer, which asks first.
        if crate::logic::runs(path) {
            return Err(AppError::unsupported(crate::PATH));
        }
        self.open_url(&path.to_string_lossy())
    }
    fn host_name(&self) -> String {
        use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: name capacity is in UTF-16 units.
        if unsafe {
            GetComputerNameExW(ComputerNameDnsHostname, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len)
        }
        .is_ok()
        {
            return displays::wide(&name);
        }
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
    fn idle_seconds(&self) -> Option<f64> {
        use windows::Win32::{
            System::SystemInformation::GetTickCount,
            UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        };
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
        // SAFETY: sized output record. Both counters wrap at 32 bits.
        unsafe {
            GetLastInputInfo(&mut last).as_bool().then(|| f64::from(GetTickCount().wrapping_sub(last.dwTime)) / 1000.)
        }
    }
    fn battery(&self) -> Option<Battery> {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s = SYSTEM_POWER_STATUS::default();
        // SAFETY: caller owns the output structure.
        unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
        if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 || s.ACLineStatus > 1 {
            return None;
        }
        Some(Battery {
            percent: s.BatteryLifePercent,
            charging: s.BatteryFlag & 8 != 0,
            plugged: s.ACLineStatus == 1,
            minutes_left: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60),
        })
    }
    fn shift_window(&self, id: &str, x: f64, y: f64) -> AppResult<()> {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let (h, w) = win::lookup(id)?;
        if !w.movable || w.minimized {
            return Err(AppError::unsupported("최소화 또는 전체 화면 상태에서는 창을 움직일 수 없습니다."));
        }
        let (outer, visible) = win::frames(h).ok_or_else(|| AppError::internal("창 위치를 읽지 못했습니다."))?;
        let [x, y, _, _] = crate::logic::adjust(Rect { x, y, ..visible }, outer, visible)
            .ok_or_else(|| AppError::invalid("잘못된 창 위치입니다."))?;
        win::check(h, id)?;
        // SAFETY: validated HWND, no focus, size or Z-order changes.
        unsafe { SetWindowPos(h, None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS) }
            .map_err(|_| AppError::unsupported("이 앱은 창의 위치를 바꿀 수 없습니다."))
    }
    fn is_locked(&self) -> bool {
        locked()
    }
    fn disk(&self, path: &std::path::Path) -> AppResult<(u64, u64)> {
        let (mut free, mut total) = (0, 0);
        // SAFETY: both numbers outlive the call.
        unsafe {
            windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                &windows::core::HSTRING::from(path),
                Some(&mut free),
                Some(&mut total),
                None,
            )
        }
        .map_err(|_| AppError::internal("디스크 크기를 읽지 못했습니다."))?;
        Ok((total, free))
    }
    fn offer_in_menu(&self, places: &[(String, String)]) -> AppResult<()> {
        crate::sendto::set(places)
    }
    fn open_trash(&self) -> AppResult<()> {
        // The Explorer knows it by this name; it is no folder on the disk.
        std::process::Command::new("explorer.exe")
            .arg("shell:RecycleBinFolder")
            .spawn()
            .map(|_| ())
            .map_err(|_| AppError::internal("휴지통을 열지 못했습니다."))
    }
    fn trash(&self, path: &std::path::Path) -> AppResult<()> {
        let path = path.to_owned();
        // The shell wants a single-threaded apartment of its own.
        let done = std::thread::spawn(move || {
            use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
            // SAFETY: paired with the call below on this very thread.
            if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                return false;
            }
            let ok = crate::recycle::Target::prepare(&path).is_some_and(crate::recycle::Target::recycle);
            // SAFETY: the shell objects are gone.
            unsafe { CoUninitialize() };
            ok
        });
        if done.join().unwrap_or(false) {
            Ok(())
        } else {
            Err(AppError::unsupported("이 위치의 파일은 휴지통으로 옮길 수 없습니다."))
        }
    }
    fn clipboard_count(&self) -> Option<i64> {
        crate::clipboard::count()
    }
    fn clipboard_picture(&self) -> Option<Vec<u8>> {
        crate::clipboard::picture()
    }
    fn clipboard_files(&self) -> Vec<std::path::PathBuf> {
        crate::clipboard::files_up_to(5_000, false)
    }
    fn set_clipboard_files(&self, paths: &[std::path::PathBuf]) -> AppResult<()> {
        crate::clipboard::set_files(paths).ok_or_else(|| AppError::internal("파일을 클립보드에 넣지 못했습니다."))
    }
    fn copies_files(&self) -> bool {
        true
    }
    fn set_clipboard_picture(&self, png: &[u8]) -> AppResult<()> {
        crate::clipboard::set_picture(png).ok_or_else(|| AppError::internal("받은 그림을 클립보드에 넣지 못했습니다."))
    }
    fn clipboard_text(&self) -> Option<String> {
        crate::clipboard::text()
    }
    fn list_displays(&self) -> AppResult<Vec<Display>> {
        displays::list()
    }
    fn list_windows(&self) -> AppResult<Vec<WindowInfo>> {
        win::list()
    }
    fn app_of(&self, pids: &[i32]) -> Option<String> {
        crate::windows::app_of(pids)
    }
    fn watch_front(&self, listener: crate::front::Listener) -> AppResult<()> {
        crate::front::watch(listener)
    }
    fn foreground_window(&self) -> AppResult<Option<WindowInfo>> {
        win::foreground()
    }
    fn window(&self, id: &str) -> AppResult<WindowInfo> {
        win::lookup(id).map(|(_, w)| w)
    }
    fn restore_topmost(&self, id: &str, on: bool) -> AppResult<()> {
        crate::over::set_topmost(id, on)
    }
    fn place_window(&self, id: &str, r: Rect) -> AppResult<Rect> {
        win::place(id, r)
    }
    fn set_minimized(&self, id: &str, m: bool) -> AppResult<()> {
        win::minimize(id, m)
    }
    fn set_full_screen(&self, id: &str, on: bool) -> AppResult<()> {
        win::fullscreen(id, on)
    }
    fn windows_of(&self, id: &str) -> AppResult<Vec<WindowInfo>> {
        Ok(win::list()?.into_iter().filter(|w| w.app_id == id).collect())
    }
    fn owner(&self, id: &str) -> AppResult<i32> {
        win::lookup(id)?;
        crate::logic::Key::parse(id)
            .and_then(|k| i32::try_from(k.1).ok())
            .ok_or_else(|| AppError::invalid("이 창의 앱을 확인하지 못했습니다."))
    }
    fn yield_front(&self, _pid: i32) -> AppResult<()> {
        Err(AppError::unsupported("Windows에서는 다른 앱으로 입력을 넘길 수 없습니다."))
    }
    fn wait_for_focus(&self, id: &str, within_ms: u64) -> bool {
        let start = std::time::Instant::now();
        loop {
            match win::lookup(id) {
                Ok((_, w)) if w.focused => return true,
                Err(_) => return false,
                _ if start.elapsed().as_millis() >= within_ms.into() => return false,
                _ => std::thread::sleep(std::time::Duration::from_millis(12)),
            }
        }
    }
    fn activate_window(&self, id: &str) -> AppResult<()> {
        win::activate(id)
    }
    fn close_window(&self, id: &str) -> AppResult<()> {
        win::close(id)
    }
    fn list_apps(&self) -> AppResult<Vec<AppInfo>> {
        apps::list()
    }
    fn launch_app(&self, id: &str) -> AppResult<()> {
        apps::launch(id, false)
    }
    fn reveal(&self, path: &std::path::Path) -> AppResult<()> {
        apps::reveal(path)
    }
    fn open_url(&self, url: &str) -> AppResult<()> {
        let target = HSTRING::from(url);
        // SAFETY: every pointer is a live, NUL-terminated wide string or null. The caller allows only http(s).
        let r = unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        if r.0 as isize > 32 {
            Ok(())
        } else {
            Err(AppError::internal("열지 못했습니다. 여는 앱이 정해져 있는지 확인하세요."))
        }
    }
    fn app_icon(&self, id: &str, size: u32) -> AppResult<Vec<u8>> {
        apps::icon(id, size)
    }
    fn audio(&self) -> AppResult<Audio> {
        crate::sound::access(None, None)
    }
    fn set_volume(&self, v: f64) -> AppResult<Audio> {
        let audio = crate::sound::access(Some(v), None)?;
        // The panel shows it already.
        Ok(audio)
    }
    fn set_muted(&self, m: bool) -> AppResult<Audio> {
        let audio = crate::sound::access(None, Some(m))?;
        Ok(audio)
    }
    fn brightness(&self) -> AppResult<Vec<Brightness>> {
        crate::brightness::read(None)
    }
    fn set_brightness(&self, id: &str, v: f64) -> AppResult<f64> {
        let actual = crate::brightness::read(Some((id.to_owned(), v)))?
            .into_iter()
            .find(|d| d.display_id == id)
            .and_then(|d| d.level)
            .ok_or_else(|| AppError::unsupported("화면 밝기를 조절하지 못했습니다."))?;
        Ok(actual)
    }
    fn selection(&self) -> AppResult<Selected> {
        crate::selection::read()
    }
    fn step_desktop(&self, forward: bool) -> AppResult<()> {
        crate::desktop::step(forward)
    }
    fn preview(&self, r: Option<Rect>) -> AppResult<()> {
        self.preview.show(r)
    }
    fn start_backspace(&self, l: TrashListener) -> AppResult<()> {
        self.backspace.start(l)
    }
    fn stop_backspace(&self) {
        self.backspace.stop()
    }
    fn backspace_on(&self) -> bool {
        self.backspace.on()
    }
}

pub(crate) fn locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::*;
    // SAFETY: opens and closes a handle. While locked, or while Windows asks for an administrator, the desktop that
    // takes input belongs to the system and cannot be opened from here.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(d) => {
                let _ = CloseDesktop(d);
                false
            }
            Err(_) => true,
        }
    }
}
