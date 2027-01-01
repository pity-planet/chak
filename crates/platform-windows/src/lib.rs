#[cfg(windows)]
mod adapter;
#[cfg(windows)]
mod ring;
#[cfg(windows)]
pub use ring::{adapter_keys, ring};
#[cfg(windows)]
mod apps;
#[cfg(windows)]
pub mod attachment;
#[cfg(windows)]
pub mod displays;
mod logic;
#[cfg(windows)]
mod typography;
#[cfg(windows)]
mod vault;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use adapter::WinAdapter;
#[cfg(windows)]
pub use vault::CredentialVault;
#[cfg(windows)]
pub use windows::raise as raise_window;
#[cfg(windows)]
pub mod air;

#[cfg(windows)]
pub fn launch_update(path: &std::path::Path) -> ol_core::AppResult<()> {
    use ::windows::core::{w, HSTRING, PCWSTR};
    use ::windows::Win32::UI::Shell::ShellExecuteW;
    use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
    let exe = HSTRING::from(path);
    let args = HSTRING::from(format!("/P /UPDATE /R /CHAKPID={}", std::process::id()));
    // SAFETY: the file name and parameters live through the elevation prompt.
    let result =
        unsafe { ShellExecuteW(None, w!("runas"), PCWSTR(exe.as_ptr()), PCWSTR(args.as_ptr()), None, SW_SHOW) };
    if result.0 as isize <= 32 {
        return Err(ol_core::AppError::invalid(
            "관리자 확인을 취소했거나 설치 파일을 열지 못했습니다. 지금 버전을 계속 사용합니다.",
        ));
    }
    Ok(())
}
#[cfg(windows)]
pub mod backdrop;
#[cfg(windows)]
mod backspace;
#[cfg(windows)]
pub mod brightness;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod front;
#[cfg(windows)]
mod media;
#[cfg(any(test, windows))]
mod media_logic;
#[cfg(windows)]
mod player;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod recycle;
#[cfg(windows)]
mod selection;
#[cfg(windows)]
mod sound;
#[cfg(all(windows, feature = "probe"))]
pub use media::film;
#[cfg(windows)]
pub use media::WinMedia;
#[cfg(windows)]
pub use player::{spotify_queue, WinPlayers, BROWSER_MUSIC};
#[cfg(windows)]
pub mod actions;
#[cfg(windows)]
pub mod catch;
#[cfg(windows)]
mod clock;
#[cfg(windows)]
pub mod copilot;
#[cfg(windows)]
pub mod dark;
#[cfg(windows)]
pub mod direct;
#[cfg(windows)]
pub mod dock;
#[cfg(windows)]
pub mod drag;
#[cfg(windows)]
pub mod drive;
#[cfg(windows)]
mod events;
#[cfg(windows)]
pub mod flyout;
#[cfg(windows)]
pub mod frow;
#[cfg(windows)]
pub mod hold;
#[cfg(windows)]
pub mod hud;
#[cfg(windows)]
pub mod iphone;
#[cfg(windows)]
pub mod keys_media;
#[cfg(windows)]
mod later;
#[cfg(windows)]
pub mod level;
#[cfg(windows)]
mod load;
#[cfg(windows)]
pub mod meter;
#[cfg(windows)]
pub mod mirror;
#[cfg(windows)]
mod names;
#[cfg(windows)]
mod net;
pub mod over;
#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
pub mod pad;
#[cfg(windows)]
pub mod panel;
#[cfg(windows)]
mod papers;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
pub mod press;
#[cfg(windows)]
pub mod push;
#[cfg(windows)]
mod sendto;
#[cfg(windows)]
pub mod shade;
#[cfg(windows)]
mod share;
#[cfg(windows)]
pub mod shot;
#[cfg(windows)]
pub mod snap;
#[cfg(windows)]
pub mod swipe;
#[cfg(windows)]
pub mod taskbar;
/// Only counts pixels, so both systems use the one file.
#[path = "../../platform-macos/src/tint.rs"]
pub mod tint;
#[cfg(windows)]
pub mod veil;

/// Whether this computer has memory enough to keep pages that are often used, instead of making them anew each time.
#[cfg(windows)]
pub fn roomy() -> bool {
    use ::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized record.
    unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullTotalPhys > 7 << 30 && m.dwMemoryLoad < 88
}

/// Stands where the Mac asks for its main thread. Nothing here needs one, so what both systems share runs where it is.
#[derive(Debug, Clone, Copy)]
pub struct Main;
#[allow(clippy::unnecessary_wraps)]
pub fn on_main<R>(f: impl FnOnce(Main) -> R) -> ol_core::AppResult<R> {
    Ok(f(Main))
}

#[cfg(windows)]
pub(crate) const BACKGROUND: &str = "Windows에서는 사용할 수 없습니다.";
#[cfg(windows)]
pub(crate) const PATH: &str = "실행 파일은 여기서 바로 열지 않습니다. 파일 탐색기에서 여세요.";
/// Why this command does nothing here.
pub fn unavailable(command: &str) -> Option<&'static str> {
    UNAVAILABLE.iter().find(|(.., names)| names.contains(&command)).map(|(_, _, reason, _)| *reason)
}
pub const UNAVAILABLE: &[(&str, &str, &str, &[&str])] = &[
    (
        "menubar",
        "메뉴 막대 꾸미기",
        "Windows 작업 표시줄의 바탕과 아이콘은 바꿀 수 없습니다.",
        &["menubar.get", "menubar.set"],
    ),
    (
        "system_heat",
        "발열 상태",
        "Windows에서는 발열 상태를 확인할 수 없습니다. CPU, 메모리, 네트워크는 볼 수 있습니다.",
        &[],
    ),
    (
        "over_fullscreen",
        "전체 화면 게임 위에 표시",
        "화면을 혼자 쓰는 전체 화면 게임 위에는 표시할 수 없습니다. 테두리 없는 전체 화면에서는 보입니다.",
        &[],
    ),
];

#[test]
fn unavailable_commands_are_unique_and_explained() {
    let mut names = std::collections::HashSet::new();
    for &(id, label, reason, commands) in UNAVAILABLE {
        assert!(!id.is_empty() && !label.is_empty() && !reason.is_empty());
        for command in commands {
            assert!(names.insert(command));
        }
    }
}
