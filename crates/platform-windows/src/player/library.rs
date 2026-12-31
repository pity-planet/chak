use windows::core::BOOL;
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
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
        | "좋아요 표시한 곡에 추가"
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
                && !IsIconic(h).as_bool()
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

fn footer(r: RECT, frame: RECT) -> bool {
    let h = frame.bottom - frame.top;
    let w = frame.right - frame.left;
    r.left >= frame.left
        && r.right <= frame.left + w * 2 / 5
        && r.top >= frame.bottom - (h / 4).min(220)
        && r.bottom <= frame.bottom
        && r.right > r.left
        && r.bottom > r.top
}

fn find(ui: &IUIAutomation, h: HWND, title: &str) -> Option<(IUIAutomationElement, bool)> {
    // SAFETY: COM is initialized by media::run. All interfaces stay on this thread.
    unsafe {
        if IsIconic(h).as_bool() {
            return None;
        }
        let root = ui.ElementFromHandle(h).ok()?;
        let frame = root.CurrentBoundingRectangle().ok()?;
        let elements = |kind: UIA_CONTROLTYPE_ID| {
            let condition = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0)).ok()?;
            root.FindAll(TreeScope_Descendants, &condition).ok()
        };
        let mut candidate = None;
        let mut titles = Vec::new();
        for kind in [UIA_ButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_TextControlTypeId] {
            let Some(items) = elements(kind) else { continue };
            for i in 0..items.Length().ok()? {
                let Ok(item) = items.GetElement(i) else { continue };
                let Ok(r) = item.CurrentBoundingRectangle() else { continue };
                if !footer(r, frame) || item.CurrentIsOffscreen().ok()?.as_bool() {
                    continue;
                }
                let name = String::from_utf16_lossy(&item.CurrentName().ok()?);
                if name == title {
                    titles.push(r);
                    continue;
                }
                if kind != UIA_ButtonControlTypeId || !item.CurrentIsEnabled().ok()?.as_bool() {
                    continue;
                }
                let toggle: Option<IUIAutomationTogglePattern> = item.GetCurrentPatternAs(UIA_TogglePatternId).ok();
                let on = toggle.and_then(|p| match p.CurrentToggleState().ok()? {
                    v if v == ToggleState_On => Some(true),
                    v if v == ToggleState_Off => Some(false),
                    _ => None,
                });
                let id = item.CurrentAutomationId().map(|s| String::from_utf16_lossy(&s)).unwrap_or_default();
                if let Some(state) = meaning(&id, &name, on) {
                    if candidate.is_some() {
                        return None;
                    }
                    candidate = Some((item, state, r));
                }
            }
            if let Some((_, _, r)) = &candidate {
                if titles.iter().any(|t| t.left < r.left && t.bottom >= r.top - (r.bottom - r.top) && t.top <= r.bottom)
                {
                    return candidate.map(|(item, state, _)| (item, state));
                }
            }
        }
        None
    }
}

pub(super) fn button(title: &str, request: Option<bool>) -> Option<bool> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().ok()?;
    let h = spotify()?;
    // SAFETY: use the provider's own action on the verified button, without activation.
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let (item, state) = find(&ui, h, title)?;
        let Some(want) = request.filter(|v| *v != state) else { return Some(state) };
        if let Ok(toggle) = item.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            toggle.Toggle().ok()?;
        } else {
            item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok()?;
        }
        for delay in [80, 160, 280] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            if find(&ui, h, title).is_some_and(|(_, on)| on == want) {
                return Some(want);
            }
        }
    }
    None
}

#[test]
fn spotify_state_requires_a_specific_control() {
    assert_eq!(meaning("like-button", "", Some(true)), Some(true));
    assert_eq!(meaning("", "내 라이브러리에 추가", None), Some(false));
    assert_eq!(meaning("", "Add to playlist", Some(false)), None);
    assert!(!footer(
        RECT { left: 20, top: 50, right: 42, bottom: 72 },
        RECT { left: 0, top: 0, right: 800, bottom: 600 }
    ));
}
