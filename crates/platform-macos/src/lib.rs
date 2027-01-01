//! macOS adapter. Public frameworks only; empty on other systems.
#![cfg(target_os = "macos")]

pub mod actions;
mod agenda;
mod apps;
mod audio;
mod ax;
pub mod backdrop;
mod backspace;
mod blob;
pub mod brightness;
pub mod card;
mod clipboard;
pub mod control;
mod displays;
mod net;
mod presence;
pub mod stack;
pub use apps::parents;
pub use presence::{pressed_within, watch_access, watch_accessibility};
pub mod dock;
pub mod dock_system;
pub mod drag;
pub mod drip;
mod finder;
pub mod flow;
pub mod hold;
pub mod hud;
pub mod island;
pub mod keys_media;
pub mod light;
mod media;
pub mod menubar;
pub mod meter;
pub mod notices;
pub mod panel;
mod pix;
mod player;
#[cfg(feature = "probe")]
pub mod probe;
pub mod push;
pub mod shelf;
pub mod shot;
pub mod spaces;
mod stats;
pub mod swipe;
pub mod tab;
mod tap;
pub mod tint;
mod vault;
mod windows;

pub use displays::on_main;
pub use media::MacMedia;
pub use player::MacPlayers;
pub use vault::KeychainVault;

use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_foundation::{NSArray, NSString, NSURL};
use ol_core::platform::{Audio, Brightness, Selected};
use ol_core::window::{AppInfo, Display, Rect, WindowInfo};
use ol_core::{AppError, AppResult, CapabilityInfo, CapabilityState, PlatformAdapter};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const CFDictionary) -> u8;
    static kAXTrustedCheckOptionPrompt: &'static CFString;
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Capability ID, label, why it is needed, and the System Settings privacy page.
const PERMISSIONS: &[(&str, &str, &str, &str)] = &[
    (
        "accessibility",
        "손쉬운 사용",
        "다른 앱의 창을 옮기고 Finder에서 선택한 파일을 확인할 때 필요합니다.",
        "Privacy_Accessibility",
    ),
    ("input_monitoring", "입력 모니터링", "‘Backspace로 삭제’를 사용할 때 필요합니다.", "Privacy_ListenEvent"),
    (
        "screen_recording",
        "화면 기록",
        "스크린샷을 찍고 다른 앱의 창 제목을 표시할 때 필요합니다.",
        "Privacy_ScreenCapture",
    ),
];

fn ax_trusted() -> bool {
    // SAFETY: argument-free status query without a prompt.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Puts this app on the settings page's list, so the user only has to flip a switch. macOS may add its own dialog.
fn request(capability_id: &str) {
    // SAFETY: documented request calls; the dictionary lives for the call and holds the documented key and type.
    unsafe {
        match capability_id {
            "accessibility" => {
                let options = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
                AXIsProcessTrustedWithOptions(options.as_opaque());
            }
            "input_monitoring" => {
                CGRequestListenEventAccess();
            }
            "screen_recording" => {
                CGRequestScreenCaptureAccess();
            }
            _ => {}
        }
    }
}

/// Tells something before the app can show anything of its own. Waits until it has been read.
/// Whether this is the thread everything on the screen waits for.
pub fn is_main() -> bool {
    objc2::MainThreadMarker::new().is_some()
}
/// Whether an app has more windows than the one in question, on any desktop. Not knowing counts as yes.
pub fn has_several(app_id: &str, listed: usize) -> bool {
    listed > 1 || windows::named(app_id) > 1
}
pub fn alert(title: &str, text: &str) {
    use objc2_core_foundation::CFString;
    type Text = *const CFString;
    unsafe extern "C" {
        fn CFUserNotificationDisplayAlert(
            timeout: f64,
            flags: usize,
            icon: *const std::ffi::c_void,
            sound: *const std::ffi::c_void,
            localization: *const std::ffi::c_void,
            header: Text,
            message: Text,
            default: Text,
            alternate: Text,
            other: Text,
            answer: *mut usize,
        ) -> i32;
    }
    let (title, text, ok) = (CFString::from_str(title), CFString::from_str(text), CFString::from_str("확인"));
    let (none, mut answer) = (std::ptr::null(), 0);
    // SAFETY: live strings for the duration of the call, nothing where nothing is meant, and a valid out-pointer.
    unsafe {
        CFUserNotificationDisplayAlert(
            0.0,
            1,
            none,
            none,
            none,
            &raw const *title,
            &raw const *text,
            &raw const *ok,
            std::ptr::null(),
            std::ptr::null(),
            &mut answer,
        );
    }
}

#[derive(Default)]
pub struct MacAdapter {
    windows: windows::Windows,
    backspace: backspace::Backspace,
    agenda: std::sync::Arc<agenda::MacAgenda>,
}

impl PlatformAdapter for MacAdapter {
    fn agenda(&self) -> Option<std::sync::Arc<dyn ol_core::agenda::Agenda>> {
        Some(self.agenda.clone())
    }
    fn os_name(&self) -> &'static str {
        "macOS"
    }
    fn is_away(&self, id: &str) -> bool {
        self.windows.is_away(id)
    }
    fn is_here(&self, id: &str) -> bool {
        self.windows.is_here(id)
    }
    fn make_main(&self, id: &str) -> AppResult<()> {
        self.windows.make_main(id)
    }
    fn lift(&self, id: &str) -> bool {
        let (Ok(w), Ok(pid)) = (self.windows.get(id), self.windows.owner(id)) else { return false };
        match stack::keeper() {
            Some(keeper) if keeper != pid => stack::lift(pid, &w.bounds, keeper, || {
                let _ = self.windows.raise(id);
            }),
            // Asking is not enough: only what is really on top counts.
            _ => self.windows.raise(id).is_ok() && stack::on_top(pid, &w.bounds),
        }
    }
    fn everywhere(&self, pid: i32, on: bool) -> bool {
        if on {
            return stack::join(pid);
        }
        stack::leave(pid);
        true
    }
    fn unhide(&self, app_id: &str) -> bool {
        windows::unhide(app_id)
    }

    fn set_full_screen(&self, id: &str, on: bool) -> AppResult<()> {
        self.windows.set_full_screen(id, on)
    }

    fn capabilities(&self) -> Vec<CapabilityInfo> {
        // SAFETY: argument-free status queries; none of them shows a prompt.
        let granted = unsafe { [ax_trusted(), CGPreflightListenEventAccess(), CGPreflightScreenCaptureAccess()] };
        let mut list: Vec<_> = PERMISSIONS
            .iter()
            .zip(granted)
            .map(|(&(id, label, why, _), ok)| {
                if ok {
                    CapabilityInfo::available(id, label).with_settings()
                } else {
                    CapabilityInfo::unavailable(id, label, CapabilityState::NeedsPermission, why).with_settings()
                }
            })
            .collect();
        list.push(CapabilityInfo::unavailable(
            "spaces_switch",
            "데스크톱 바로 전환",
            CapabilityState::Unsupported,
            "macOS에서 지원하지 않습니다.",
        ));
        list
    }

    fn open_settings(&self, capability_id: &str) -> AppResult<()> {
        // Pages of the system that belong to something else than the list of permissions.
        let page = match capability_id {
            "displays" => Some("com.apple.Displays-Settings.extension"),
            "battery" => Some("com.apple.Battery-Settings.extension"),
            "calendar" => Some("com.apple.preference.security?Privacy_Calendars"),
            "reminders" => Some("com.apple.preference.security?Privacy_Reminders"),
            "full_disk" => Some("com.apple.preference.security?Privacy_AllFiles"),
            _ => None,
        };
        if let Some(page) = page {
            let url = &format!("x-apple.systempreferences:{page}");
            let opened = NSURL::URLWithString(&NSString::from_str(url))
                .is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u));
            return if opened {
                Ok(())
            } else {
                Err(AppError::internal("시스템 설정을 열지 못했습니다."))
            };
        }
        let page = PERMISSIONS
            .iter()
            .find(|p| p.0 == capability_id)
            .map(|p| p.3)
            .ok_or_else(|| AppError::unsupported("시스템 설정에서 열 수 없는 항목입니다."))?;
        let text = NSString::from_str(&format!("x-apple.systempreferences:com.apple.preference.security?{page}"));
        let url = NSURL::URLWithString(&text).ok_or_else(|| AppError::internal("시스템 설정을 열지 못했습니다."))?;
        request(capability_id);
        if NSWorkspace::sharedWorkspace().openURL(&url) {
            Ok(())
        } else {
            Err(AppError::internal("시스템 설정을 열지 못했습니다."))
        }
    }

    fn list_displays(&self) -> AppResult<Vec<Display>> {
        displays::list()
    }
    fn snapshot_support(&self) -> AppResult<()> {
        Ok(())
    }
    fn document_url(&self, id: &str) -> AppResult<Option<String>> {
        let (_, w) = self.windows.find(id)?;
        Ok(w.string("AXDocument").or_else(|| w.url("AXDocument")))
    }
    fn open_document(&self, app: &str, path: &str) -> AppResult<()> {
        apps::open(app, false, Some(path))
    }
    fn browser_tabs(&self, app: &str, open: &[String]) -> AppResult<String> {
        apps::tabs(app, open)
    }
    fn list_windows(&self) -> AppResult<Vec<WindowInfo>> {
        self.windows.list()
    }
    fn foreground_window(&self) -> AppResult<Option<WindowInfo>> {
        self.windows.foreground()
    }
    fn window(&self, id: &str) -> AppResult<WindowInfo> {
        self.windows.get(id)
    }
    fn place_window(&self, id: &str, rect: Rect) -> AppResult<Rect> {
        self.windows.place(id, rect)
    }
    fn set_minimized(&self, id: &str, minimized: bool) -> AppResult<()> {
        self.windows.set_minimized(id, minimized)
    }
    fn activate_window(&self, id: &str) -> AppResult<()> {
        self.windows.activate(id)
    }
    fn hide_app(&self, id: &str, hidden: bool) -> AppResult<()> {
        self.windows.hide_app(id, hidden)
    }
    fn windows_of(&self, app_id: &str) -> AppResult<Vec<WindowInfo>> {
        self.windows.of_app(app_id)
    }
    fn open_behind(&self, app_id: &str) -> AppResult<()> {
        apps::launch(app_id, false)
    }
    fn shift_window(&self, id: &str, x: f64, y: f64) -> AppResult<()> {
        self.windows.shift(id, x, y)
    }
    fn make_way(&self, pid: i32) {
        stack::make_way(pid);
    }
    fn yield_front(&self, pid: i32) -> AppResult<()> {
        windows::yield_front(pid)
    }
    fn chime(&self) -> AppResult<()> {
        let sound = objc2_app_kit::NSSound::soundNamed(&objc2_foundation::NSString::from_str("Glass"));
        sound.map(|s| s.play()).map(drop).ok_or_else(|| ol_core::AppError::internal("소리를 재생하지 못했습니다."))
    }
    fn app_of(&self, pids: &[i32]) -> Option<String> {
        apps::first_app(pids)
    }
    fn front_app(&self) -> Option<String> {
        let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?;
        front.bundleIdentifier().map(|b| b.to_string())
    }
    fn host_name(&self) -> String {
        let mut buffer = [0u8; 256];
        // SAFETY: the buffer is valid for the length given; the result is ended by a zero byte or cut.
        let ok = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) } == 0;
        let end = buffer.iter().position(|b| *b == 0).unwrap_or(0);
        let name = String::from_utf8_lossy(&buffer[..end]).into_owned();
        // The name on the local network, whatever a VPN or provider calls this Mac.
        let short = name.split('.').next().unwrap_or_default();
        if ok && !short.is_empty() {
            format!("{short}.local")
        } else {
            String::new()
        }
    }
    fn is_locked(&self) -> bool {
        apps::is_locked()
    }
    fn idle_seconds(&self) -> Option<f64> {
        Some(presence::idle_seconds())
    }
    fn watch_presence(
        &self,
        listener: std::sync::Arc<dyn Fn(ol_core::platform::Presence) + Send + Sync>,
    ) -> AppResult<()> {
        presence::watch(listener)
    }
    fn watch_displays(&self, listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        presence::watch_displays(listener)
    }
    fn watch_audio(&self, listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        audio::watch(listener)
    }
    fn battery(&self) -> Option<ol_core::platform::Battery> {
        presence::battery()
    }
    fn load(&self) -> Option<ol_core::platform::Load> {
        stats::load()
    }
    fn local_offset(&self, at: i64) -> i32 {
        presence::local_offset(at)
    }
    fn fetch_long(&self, url: &str, largest: usize) -> AppResult<Vec<u8>> {
        net::fetch_long(url, largest)
    }
    fn fetch(&self, url: &str) -> AppResult<Vec<u8>> {
        net::fetch(url)
    }
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        wait: std::time::Duration,
    ) -> AppResult<(u16, Vec<u8>)> {
        net::post(url, headers, body, wait)
    }
    fn open_path(&self, path: &std::path::Path) -> AppResult<()> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        if NSWorkspace::sharedWorkspace().openURL(&url) {
            Ok(())
        } else {
            Err(AppError::internal("파일을 열지 못했습니다."))
        }
    }
    fn clipboard_files(&self) -> Vec<std::path::PathBuf> {
        clipboard::files(&clipboard::board())
    }
    fn set_clipboard_files(&self, paths: &[std::path::PathBuf]) -> AppResult<()> {
        if clipboard::set_files(&clipboard::board(), paths) {
            Ok(())
        } else {
            Err(AppError::internal("받은 파일을 클립보드에 넣지 못했습니다."))
        }
    }
    fn copies_files(&self) -> bool {
        true
    }
    fn clipboard_count(&self) -> Option<i64> {
        Some(clipboard::count())
    }
    fn clipboard_picture(&self) -> Option<Vec<u8>> {
        clipboard::picture()
    }
    fn set_clipboard_picture(&self, png: &[u8]) -> AppResult<()> {
        if clipboard::set_picture(png) {
            Ok(())
        } else {
            Err(AppError::internal("받은 그림을 클립보드에 넣지 못했습니다."))
        }
    }
    fn clipboard_text(&self) -> Option<String> {
        clipboard::text()
    }
    fn disk(&self, path: &std::path::Path) -> AppResult<(u64, u64)> {
        use std::os::unix::ffi::OsStrExt;
        let fail = || AppError::internal("디스크 크기를 읽지 못했습니다.");
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| fail())?;
        // SAFETY: all zeros is a valid value, and the call fills it for a path that ends in zero.
        let mut s: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(path.as_ptr(), &mut s) } != 0 {
            return Err(fail());
        }
        let block = u64::from(s.f_bsize);
        Ok((s.f_blocks * block, s.f_bavail * block))
    }
    fn sees_whole_disk(&self) -> bool {
        // The trash may only be listed by apps with access to the whole disk; others are refused without a question.
        std::env::var_os("HOME").is_some_and(|h| std::fs::read_dir(std::path::Path::new(&h).join(".Trash")).is_ok())
    }
    fn open_trash(&self) -> AppResult<()> {
        let home = std::env::var_os("HOME").ok_or_else(|| AppError::internal("휴지통을 열지 못했습니다."))?;
        self.open_path(&std::path::Path::new(&home).join(".Trash"))
    }
    fn trash(&self, path: &std::path::Path) -> AppResult<()> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        objc2_foundation::NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|_| AppError::internal("휴지통으로 옮기지 못했습니다."))
    }
    fn press_at(&self, id: &str, x: f64, y: f64) -> AppResult<()> {
        self.windows.press_at(id, x, y)
    }
    fn wait_for_focus(&self, id: &str, within_ms: u64) -> bool {
        self.windows.wait_for_focus(id, std::time::Duration::from_millis(within_ms))
    }
    fn owner(&self, id: &str) -> AppResult<i32> {
        self.windows.owner(id)
    }
    fn watch_front(&self, listener: std::sync::Arc<dyn Fn(i32) + Send + Sync>) -> AppResult<()> {
        windows::watch_front(listener)
    }
    fn close_window(&self, id: &str) -> AppResult<()> {
        self.windows.close(id)
    }
    fn preview(&self, rect: Option<Rect>) -> AppResult<()> {
        on_main(move |m| panel::set_preview(m, rect))
    }
    fn step_desktop(&self, forward: bool) -> AppResult<()> {
        windows::require_access()?;
        spaces::step(forward)
    }
    fn audio(&self) -> AppResult<Audio> {
        audio::read()
    }
    fn set_volume(&self, level: f64) -> AppResult<Audio> {
        audio::set_level(level)
    }
    fn set_muted(&self, muted: bool) -> AppResult<Audio> {
        audio::set_muted(muted)
    }
    fn brightness(&self) -> AppResult<Vec<Brightness>> {
        brightness::list()
    }
    fn set_brightness(&self, display_id: &str, level: f64) -> AppResult<f64> {
        brightness::set(display_id, level)
    }
    fn selection(&self) -> AppResult<Selected> {
        finder::selection()
    }
    fn start_backspace(&self, listener: ol_core::platform::TrashListener) -> AppResult<()> {
        self.backspace.start(listener)
    }
    fn stop_backspace(&self) {
        self.backspace.stop();
    }
    fn backspace_on(&self) -> bool {
        self.backspace.is_on()
    }
    fn list_apps(&self) -> AppResult<Vec<AppInfo>> {
        Ok(apps::list())
    }
    fn launch_app(&self, app_id: &str) -> AppResult<()> {
        apps::launch(app_id, true)
    }
    fn reveal(&self, path: &std::path::Path) -> AppResult<()> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
        Ok(())
    }
    fn open_url(&self, url: &str) -> AppResult<()> {
        let target = NSURL::URLWithString(&NSString::from_str(url))
            .ok_or_else(|| AppError::invalid("주소가 올바르지 않습니다."))?;
        if NSWorkspace::sharedWorkspace().openURL(&target) {
            Ok(())
        } else {
            Err(AppError::internal("브라우저를 열지 못했습니다."))
        }
    }
    fn app_icon(&self, app_id: &str, size: u32) -> AppResult<Vec<u8>> {
        apps::icon(app_id, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unavailable_capability_has_a_reason() {
        let caps = MacAdapter::default().capabilities();
        assert!(caps.len() >= PERMISSIONS.len());
        assert!(caps.iter().all(|c| c.state == CapabilityState::Available || c.reason.is_some()));
    }

    #[test]
    fn unknown_settings_page_is_refused() {
        assert!(MacAdapter::default().open_settings("https://example.com").is_err());
        assert!(MacAdapter::default().open_settings("spaces_switch").is_err());
    }

    #[test]
    fn installed_apps_have_ids_and_real_icons() {
        let apps = MacAdapter::default().list_apps().unwrap();
        assert!(apps.iter().any(|a| a.id == "com.apple.finder" && a.running));
        assert!(apps.iter().all(|a| !a.name.is_empty() && !a.name.ends_with(".app")));
        let png = MacAdapter::default().app_icon("com.apple.finder", 64).unwrap();
        assert!(png.starts_with(b"\x89PNG") && png.len() > 500);
    }

    #[test]
    fn launching_refuses_anything_but_an_installed_identifier() {
        for bad in ["", "/bin/ls", "com.apple.finder; ls", "../x"] {
            assert_eq!(MacAdapter::default().launch_app(bad).unwrap_err().code, ol_core::ErrorCode::InvalidInput);
        }
        let e = MacAdapter::default().launch_app("example.not-installed").unwrap_err();
        assert_eq!(e.code, ol_core::ErrorCode::NotFound);
    }

    #[test]
    fn made_up_window_ids_are_not_found_or_denied() {
        for id in ["", "mac-", "mac-999", "win-1"] {
            assert!(MacAdapter::default().window(id).is_err());
        }
    }
}
