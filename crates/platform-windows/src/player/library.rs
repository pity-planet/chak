use windows::core::BOOL;
use windows::Win32::{
    Foundation::{HWND, LPARAM},
    System::{
        Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        Variant::VARIANT,
    },
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

fn meaning(id: &str, name: &str, toggled: Option<bool>) -> Option<bool> {
    let id = id.to_ascii_lowercase();
    match id.as_str() {
        "remove-from-library-button" | "remove-from-liked-songs" => return Some(true),
        "add-to-library-button" | "add-to-liked-songs" => return Some(false),
        "like-button" | "save-button" | "now-playing-widget-like-button" if toggled.is_some() => return toggled,
        _ => {}
    }
    match name.trim().to_lowercase().as_str() {
        "remove from liked songs"
        | "remove from your library"
        | "remove from library"
        | "좋아요 표시한 곡에서 삭제"
        | "내 라이브러리에서 삭제"
        | "내 라이브러리에서 제거"
        | "좋아요 취소" => Some(true),
        "save to your liked songs"
        | "add to liked songs"
        | "add to your library"
        | "save to your library"
        | "좋아요 표시한 곡에 추가하기"
        | "좋아요 표시한 곡에 추가"
        | "add to your liked songs"
        | "내 라이브러리에 저장"
        | "내 라이브러리에 추가"
        | "좋아요" => Some(false),
        _ => None,
    }
}

fn spotify() -> Option<HWND> {
    extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows calls synchronously with the pointer below.
        unsafe {
            if IsWindowVisible(h).as_bool()
                && crate::windows::program(h).is_some_and(|s| s.eq_ignore_ascii_case("spotify"))
            {
                *(data.0 as *mut HWND) = h;
                return false.into();
            }
        }
        true.into()
    }
    let mut h = HWND::default();
    // SAFETY: the callback cannot outlive h.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut h as *mut _ as isize));
    }
    (!h.0.is_null()).then_some(h)
}

#[derive(Debug, PartialEq)]
struct Heart {
    index: usize,
    liked: bool,
    actionable: bool,
}

// Only the ordered buttons under one contentinfo landmark count, even off screen.
fn heart(names: &[String]) -> Option<Heart> {
    let mut groups = names.windows(4).enumerate().filter(|(_, row)| {
        matches!(
            row[0].as_str(),
            "셔플"
                | "shuffle"
                | "enable shuffle"
                | "disable shuffle"
                | "셔플 켜기"
                | "셔플 끄기"
                | "셔플 재생"
                | "셔플 사용"
                | "셔플 사용 안 함"
        ) && matches!(row[1].as_str(), "이전" | "이전 곡" | "previous" | "previous track")
            && matches!(
                row[2].as_str(),
                "일시 정지하기"
                    | "일시정지하기"
                    | "일시정지"
                    | "재생하기"
                    | "일시 정지"
                    | "재생"
                    | "play"
                    | "pause"
            )
            && matches!(row[3].as_str(), "다음" | "다음 곡" | "next" | "next track")
    });
    let index = groups.next()?.0.checked_sub(1)?;
    if groups.next().is_some() {
        return None;
    }
    let name = names[index].as_str();
    let state = meaning("", name, None);
    if state.is_none()
        && !matches!(
            name,
            "플레이리스트에 추가" | "add to playlist" | "add to playlists" | "플레이리스트 편집" | "edit playlists"
        )
    {
        return None;
    }
    Some(Heart { index, liked: state.unwrap_or(true), actionable: state.is_some() })
}

fn find(ui: &IUIAutomation, h: HWND, title: &str) -> Option<(IUIAutomationElement, Heart)> {
    // SAFETY: UIA objects stay in the media worker's COM apartment.
    unsafe {
        let root = ui.ElementFromHandle(h).ok()?;
        let role = |value: &str| ui.CreatePropertyCondition(UIA_AriaRolePropertyId, &VARIANT::from(value));
        let condition = ui.CreateOrCondition(&role("contentinfo").ok()?, &role("footer").ok()?).ok()?;
        let bars = root.FindAll(TreeScope_Descendants, &condition).ok()?;
        let buttons =
            ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0)).ok()?;
        let song = ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(title)).ok()?;
        let mut found = None;
        for i in 0..bars.Length().ok()? {
            let bar = bars.GetElement(i).ok()?;
            if bar.FindFirst(TreeScope_Descendants, &song).is_err() {
                continue;
            }
            let items = bar.FindAll(TreeScope_Descendants, &buttons).ok()?;
            let mut names = Vec::new();
            for j in 0..items.Length().ok()? {
                names.push(
                    String::from_utf16_lossy(&items.GetElement(j).ok()?.CurrentName().ok()?).trim().to_lowercase(),
                );
            }
            if let Some(hit) = heart(&names) {
                if found.is_some() {
                    return None;
                }
                let item = items.GetElement(hit.index as i32).ok()?;
                found = Some((item, hit));
            }
        }
        found
    }
}

/// Read only the already open queue. A heading for the next source ends the list.
pub fn spotify_queue() -> Vec<(String, String)> {
    crate::media::run(|| Ok(open_queue().unwrap_or_default())).unwrap_or_default()
}

fn open_queue() -> Option<Vec<(String, String)>> {
    let h = spotify()?;
    // SAFETY: UI Automation is confined to the worker's apartment and reads only Spotify.
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = ui.ElementFromHandle(h).ok()?;
        let named = |value: &str| ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(value));
        let queue = ui.CreateOrCondition(&named("재생 대기열").ok()?, &named("Queue").ok()?).ok()?;
        let panels = root.FindAll(TreeScope_Descendants, &queue).ok()?;
        let link =
            ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_HyperlinkControlTypeId.0)).ok()?;
        let heading = ui.CreatePropertyCondition(UIA_AriaRolePropertyId, &VARIANT::from("heading")).ok()?;
        let rows = ui.CreateOrCondition(&link, &heading).ok()?;
        for i in 0..panels.Length().ok()? {
            let pane = panels.GetElement(i).ok()?;
            if pane.CurrentIsOffscreen().ok()?.as_bool() {
                continue;
            }
            let nodes = pane.FindAll(TreeScope_Descendants, &rows).ok()?;
            let mut next = false;
            let mut songs = Vec::new();
            for j in 0..nodes.Length().ok()?.min(32) {
                let node = nodes.GetElement(j).ok()?;
                let label = String::from_utf16_lossy(&node.CurrentName().ok()?);
                if node.CurrentControlType().ok()? != UIA_HyperlinkControlTypeId {
                    if next {
                        break;
                    }
                    next = matches!(label.as_str(), "다음 곡" | "다음 재생 곡" | "Next up" | "Next in queue")
                        || label.starts_with("Next from:");
                } else if next && !label.is_empty() {
                    let href = String::from_utf16_lossy(
                        &node
                            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                            .ok()?
                            .CurrentValue()
                            .ok()?,
                    );
                    if href.contains("/track/") {
                        if songs.len() == 2 {
                            break;
                        }
                        songs.push((label, String::new()));
                    } else if href.contains("/artist/") {
                        if let Some((_, artist)) = songs.last_mut().filter(|(_, artist)| artist.is_empty()) {
                            *artist = label;
                        }
                    }
                }
            }
            if next {
                return Some(songs.into_iter().filter(|(_, a)| !a.is_empty()).collect());
            }
        }
    }
    None
}

pub(super) fn button(title: &str, request: Option<bool>, start: std::time::Instant) -> Option<bool> {
    use std::time::Duration;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().ok()?;
    let h = spotify()?;
    // SAFETY: Invoke does not activate or restore the window.
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut invoked = false;
        for at in [0, 200, 500, 900, 1300, 1750, 2100, 2400, 2700] {
            std::thread::sleep(Duration::from_millis(at).saturating_sub(start.elapsed()));
            if start.elapsed() >= Duration::from_secs(3) {
                break;
            }
            let Some((item, hit)) = find(&ui, h, title) else { continue };
            if request.is_none_or(|want| want == hit.liked) {
                return Some(hit.liked);
            }
            if !invoked {
                if !hit.actionable
                    || !item.CurrentIsEnabled().ok()?.as_bool()
                    || start.elapsed() >= Duration::from_secs(3)
                {
                    return None;
                }
                let action = item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?;
                if start.elapsed() >= Duration::from_millis(2700) {
                    return None;
                }
                action.Invoke().ok()?;
                invoked = true;
            }
        }
    }
    None
}

#[test]
fn spotify_footer() {
    let parse = |row: &str| heart(&row.split('|').map(str::to_lowercase).collect::<Vec<_>>());
    assert_eq!(parse(""), None);
    assert_eq!(parse("Add to Liked Songs|Previous|Play|Next"), None);
    // Minimized snapshot has no bounds. The panel duplicate precedes the transport.
    let row =
        "좋아요 표시한 곡에 추가|지금 재생 중 보기|곡 숨기기|좋아요 표시한 곡에 추가|셔플|이전|일시 정지하기|다음";
    assert_eq!(parse(&format!("{row}|{row}")), None);
    assert_eq!(parse(row), Some(Heart { index: 3, liked: false, actionable: true }));
    assert_eq!(
        parse("플레이리스트에 추가|셔플|이전|재생하기|다음"),
        Some(Heart { index: 0, liked: true, actionable: false })
    );
    assert_eq!(
        parse("Remove from Liked Songs|Shuffle|Previous|Pause|Next"),
        Some(Heart { index: 0, liked: true, actionable: true })
    );
    assert_eq!(
        parse("Add to Liked Songs|Shuffle|Previous|Play|Next"),
        Some(Heart { index: 0, liked: false, actionable: true })
    );
    assert_eq!(parse("곡 숨기기|셔플|이전|재생하기|다음"), None);
}
