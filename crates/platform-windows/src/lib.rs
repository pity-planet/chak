#[cfg(windows)]
mod adapter;
#[cfg(windows)]
mod apps;
#[cfg(windows)]
mod displays;
mod logic;
#[cfg(windows)]
mod vault;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use adapter::WinAdapter;
#[cfg(windows)]
pub use vault::CredentialVault;
#[cfg(windows)]
pub mod backdrop;
#[cfg(windows)]
mod backspace;
#[cfg(windows)]
mod brightness;
#[cfg(windows)]
mod clipboard;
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
#[cfg(windows)]
pub use media::WinMedia;
#[cfg(windows)]
pub use player::WinPlayers;
pub mod over;
#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
mod sendto;
#[cfg(windows)]
pub mod shot;
#[cfg(windows)]
pub mod taskbar;

pub(crate) const BACKGROUND: &str = "Windows에서는 사용할 수 없습니다.";
pub(crate) const EVENTS: &str = "Windows에서는 잠금, 절전, 화면 변경을 바로 확인할 수 없습니다.";
pub(crate) const WEB: &str = "날씨 같은 인터넷 기능은 아직 Windows에서 사용할 수 없습니다.";
pub(crate) const PATH: &str = "Windows에서는 파일을 바로 열 수 없습니다. 파일 탐색기에서 여세요.";
pub(crate) const RING: &str =
    "마우스 포인터 옆에 열리는 링은 아직 Windows에서 사용할 수 없습니다. F1을 누르면 검색에서 같은 일을 고를 수 있습니다.";
/// Why this command does nothing here.
pub fn unavailable(command: &str) -> Option<&'static str> {
    UNAVAILABLE.iter().find(|(.., names)| names.contains(&command)).map(|(_, _, reason, _)| *reason)
}
pub const UNAVAILABLE: &[(&str, &str, &str, &[&str])] = &[
    (
        "bar",
        "메뉴 막대",
        "Windows에는 메뉴 막대가 없습니다.",
        &["bar.get", "bar.set", "shelf.fit", "shelf.items", "shelf.icon", "shelf.press", "shelf.load", "tile.open"],
    ),
    (
        "menubar",
        "메뉴 막대 꾸미기",
        "Windows 작업 표시줄의 바탕과 아이콘은 바꿀 수 없습니다.",
        &["menubar.get", "menubar.set"],
    ),
    (
        "gestures",
        "트랙패드 제스처",
        "트랙패드 제스처는 아직 Windows에서 사용할 수 없습니다.",
        &["gestures.get", "gestures.set"],
    ),
    (
        "corners",
        "화면 모서리에서 열기",
        "Windows에서는 화면 가장자리에서만 열 수 있습니다.",
        &["corners.get", "corners.set", "corners.try", "today.wish"],
    ),
    ("ring", "링 메뉴", RING, &["ring.get", "ring.set", "ring.open", "ring.run"]),
    ("pip", "화면 속 화면", "Windows에서는 사용할 수 없습니다.", &["pip.get", "pip.set", "pip.drag"]),
    ("shot_text", "스크린샷 글자 인식", "글자 인식은 아직 Windows에서 사용할 수 없습니다.", &[]),
    ("background_apps", "다른 앱을 뒤에서 조절하기", BACKGROUND, &[]),
    ("system_events", "시스템 변경 알림", EVENTS, &[]),
    ("web_requests", "외부 서비스 요청", WEB, &[]),
    ("open_path", "기본 앱으로 열기", PATH, &[]),
    ("system_load", "시스템 사용량", "Windows에서는 발열과 앱별 사용량을 확인할 수 없습니다.", &[]),
    ("spend_dot", "AI 사용량 화면 표시", "AI 사용량 화면 표시는 아직 Windows에서 사용할 수 없습니다.", &[]),
    ("clipboard_files", "복사한 파일 기록", "Windows에서는 복사한 텍스트만 저장합니다.", &[]),
    ("agent_parents", "AI 작업을 실행한 앱 확인", "Windows에서는 어느 앱의 작업인지 확인할 수 없습니다.", &[]),
    ("display_edges", "모든 화면의 가장자리", "Windows에서는 주 화면의 가장자리만 사용할 수 있습니다.", &[]),
    ("over_fullscreen", "전체 화면 앱 위에 표시", "전체 화면 게임 같은 앱 위에는 표시할 수 없습니다.", &[]),
    ("drag_snap", "창을 화면 끝으로 끌어 크기 맞추기", "Windows의 창 맞춤 기능을 사용하세요.", &[]),
    ("media_keys", "음량·밝기 키를 누르면 슬라이더 표시", "Windows에서는 기본 표시가 나타납니다.", &[]),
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
