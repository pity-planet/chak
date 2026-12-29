use ol_core::{platform::Selected, AppResult};
use std::path::PathBuf;
use windows::{
    core::Interface,
    Win32::{
        Foundation::*,
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
};

/// Walk the z order once, before the picker creates any windows.
pub(crate) fn capture_windows() -> Vec<(isize, ol_core::window::Rect)> {
    use windows::core::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows is synchronous. Only copy the handle and DWM bounds.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut cloak = 0u32;
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if pid == std::process::id()
                || !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
                || desktop(h)
                || ex & WS_EX_TRANSPARENT.0 != 0
                || DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloak).cast(), 4).is_err()
                || cloak != 0
            {
                return BOOL(1);
            }
            let mut name = [0; 64];
            GetClassNameW(h, &mut name);
            if matches!(crate::displays::wide(&name).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return BOOL(1);
            }
            if let Some((_, r)) = crate::windows::frames(h) {
                let found = &mut *(data.0 as *mut Vec<(isize, ol_core::window::Rect)>);
                found.push((h.0 as isize, r));
            }
        }
        BOOL(1)
    }
    let mut found = Vec::new();
    // SAFETY: vector is uniquely borrowed during enumeration.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut found) as isize)) };
    found
}

pub fn explorer(h: HWND) -> bool {
    let mut name = [0; 64];
    // SAFETY: class buffer length is provided by the slice.
    unsafe { GetClassNameW(h, &mut name) };
    matches!(crate::displays::wide(&name).as_str(), "CabinetWClass" | "ExploreWClass")
}
/// The window behind all others, or the one that carries the icons on it.
pub fn desktop(h: HWND) -> bool {
    let mut name = [0; 64];
    // SAFETY: class buffer length is provided by the slice.
    unsafe { GetClassNameW(h, &mut name) };
    matches!(crate::displays::wide(&name).as_str(), "Progman" | "WorkerW")
}
/// The list of files a window of the Explorer shows, or that of the desktop.
fn view(h: HWND) -> Option<IFolderView2> {
    // SAFETY: interfaces of this apartment.
    unsafe {
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let within = |d: IDispatch| {
            let services: IServiceProvider = d.cast().ok()?;
            let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser).ok()?;
            browser.QueryActiveShellView().ok()
        };
        if desktop(h) {
            let (none, mut found) = (VARIANT::default(), 0);
            let d = shell.FindWindowSW(&none, &none, SWC_DESKTOP, &mut found, SWFO_NEEDDISPATCH).ok()?;
            return within(d)?.cast().ok();
        }
        // Every tab is a window of its own there; only one of them is to be seen.
        (0..shell.Count().ok()?).find_map(|i| {
            let d = shell.Item(&VARIANT::from(i)).ok()?;
            let browser: IWebBrowser2 = d.cast().ok()?;
            if browser.HWND().ok()?.0 as usize != h.0 as usize {
                return None;
            }
            let v = within(d)?;
            IsWindowVisible(v.GetWindow().ok()?).as_bool().then(|| v.cast().ok())?
        })
    }
}
/// The name of the item of a list at a place.
fn name_at(p: POINT) -> Option<String> {
    // SAFETY: interfaces of this apartment, asked for what lies at a point.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let walker = automation.ControlViewWalker().ok()?;
        let mut e = automation.ElementFromPoint(p).ok()?;
        for _ in 0..4 {
            let kind = e.CurrentControlType().ok()?;
            if kind == UIA_ListItemControlTypeId || kind == UIA_DataItemControlTypeId {
                return String::try_from(&e.CurrentName().ok()?).ok().filter(|n| !n.is_empty());
            }
            e = walker.GetParentElement(&e).ok()?;
        }
        None
    }
}
/// The file at a place, with all that are chosen when it is one of them.
pub fn at(h: HWND, p: POINT) -> Selected {
    // So many are looked through at most: a press must not wait.
    const MOST: i32 = 4000;
    let h = h.0 as usize;
    let found = crate::apps::shell(move |_| {
        let look = || {
            let name = name_at(p)?;
            let view = view(HWND(h as _))?;
            // SAFETY: interfaces of this apartment; the names are given back once read.
            unsafe {
                let path = |i: &IShellItem| crate::apps::string(i.GetDisplayName(SIGDN_FILESYSPATH)).map(PathBuf::from);
                let named = |i: &IShellItem| {
                    crate::apps::string(i.GetDisplayName(SIGDN_NORMALDISPLAY)).is_some_and(|n| n == name)
                };
                if let Ok(chosen) = view.GetSelection(false) {
                    let all: Vec<IShellItem> =
                        (0..chosen.GetCount().unwrap_or(0)).filter_map(|i| chosen.GetItemAt(i).ok()).collect();
                    if all.iter().any(named) {
                        return Some(all.iter().filter_map(path).collect::<Vec<_>>());
                    }
                }
                let count = view.ItemCount(SVGIO_ALLVIEW).ok()?.min(MOST);
                let one = (0..count).filter_map(|i| view.GetItem::<IShellItem>(i).ok()).find(named)?;
                Some(vec![path(&one)?])
            }
        };
        Ok(look().unwrap_or_default())
    });
    match found {
        Ok(f) if !f.is_empty() => Selected::Files(f),
        _ => Selected::Nothing,
    }
}
pub fn files(h: HWND, strict: bool) -> Option<(HWND, Vec<PathBuf>)> {
    // SAFETY: apartment-local interfaces, visible child view of the requested foreground frame only.
    unsafe {
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut found = None;
        for i in 0..shell.Count().ok()? {
            let dispatch = shell.Item(&VARIANT::from(i)).ok()?;
            let browser: IWebBrowser2 = dispatch.cast().ok()?;
            if browser.HWND().ok()?.0 as usize != h.0 as usize {
                continue;
            }
            let services: IServiceProvider = dispatch.cast().ok()?;
            let shell_browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser).ok()?;
            let view = shell_browser.QueryActiveShellView().ok()?;
            let child = view.GetWindow().ok()?;
            if !IsChild(h, child).as_bool() || !IsWindowVisible(child).as_bool() {
                continue;
            }
            if found.is_some() {
                return None;
            }
            let folder: IFolderView2 = view.cast().ok()?;
            let selection = folder.GetSelection(false).ok()?;
            let count = selection.GetCount().ok()?;
            if strict && !crate::logic::view_selection(true, count as usize) {
                return None;
            }
            let parent = if strict {
                let object: IPersistFolder2 = folder.GetFolder().ok()?;
                let item: IShellItem = SHGetItemFromObject(&object).ok()?;
                Some(PathBuf::from(crate::apps::string(item.GetDisplayName(SIGDN_FILESYSPATH))?))
            } else {
                None
            };
            let mut paths = Vec::new();
            for j in 0..count {
                let item = selection.GetItemAt(j).ok()?;
                let path = crate::apps::string(item.GetDisplayName(SIGDN_FILESYSPATH))?;
                let path = PathBuf::from(path);
                if parent.is_some() && path.parent() != parent.as_deref() {
                    return None;
                }
                paths.push(path);
            }
            if paths.is_empty() {
                return None;
            }
            found = Some((child, paths));
        }
        found
    }
}
pub fn focused(h: HWND) -> Option<IUIAutomationElement> {
    // SAFETY: compare the focused provider PID with the foreground process.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = automation.GetFocusedElement().ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0
            || element.CurrentProcessId().ok()? as u32 != pid
            || !element.CurrentHasKeyboardFocus().ok()?.as_bool()
            || element.CurrentIsPassword().ok()?.as_bool()
        {
            return None;
        }
        Some(element)
    }
}
fn text(h: HWND) -> Option<Selected> {
    // SAFETY: one selection request and one bounded range read, with no clipboard operations.
    unsafe {
        let element = focused(h)?;
        let pattern: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let ranges = pattern.GetSelection().ok()?;
        if ranges.Length().ok()? != 1 {
            return None;
        }
        let value = String::from_utf16(&ranges.GetElement(0).ok()?.GetText(100_000).ok()?).ok()?;
        (!value.is_empty() && element.CurrentHasKeyboardFocus().ok()?.as_bool())
            .then(|| Selected::Text(value.chars().take(100_000).collect()))
    }
}
pub fn read() -> AppResult<Selected> {
    // SAFETY: capture only the handle before dispatch.
    let front = unsafe { GetForegroundWindow() }.0 as usize;
    crate::apps::shell(move |_| {
        // SAFETY: borrowed HWND is checked before and after the read.
        unsafe {
            let h = GetForegroundWindow();
            if front == 0 || front != h.0 as usize {
                return Ok(Selected::Nothing);
            }
            let selection = if explorer(h) {
                files(h, false).and_then(|(view, paths)| {
                    let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as _, ..Default::default() };
                    GetGUIThreadInfo(0, &mut gui).ok()?;
                    (gui.hwndActive == h
                        && gui.hwndCaret.is_invalid()
                        && (view == gui.hwndFocus || IsChild(view, gui.hwndFocus).as_bool()))
                    .then_some(Selected::Files(paths))
                })
            } else {
                text(h)
            };
            Ok(selection.filter(|_| GetForegroundWindow() == h).unwrap_or_default())
        }
    })
}
