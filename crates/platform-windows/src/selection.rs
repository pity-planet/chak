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

pub fn explorer(h: HWND) -> bool {
    let mut name = [0; 64];
    // SAFETY: class buffer length is provided by the slice.
    unsafe { GetClassNameW(h, &mut name) };
    matches!(crate::displays::wide(&name).as_str(), "CabinetWClass" | "ExploreWClass")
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
