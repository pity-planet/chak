//! What our Dock at the lower edge needs of the system: when the pointer calls it, a menu, files that are pulled out of it
//! and the folder of the screenshots.

use crate::veil::{at_edge, inside, Side, Turn};
use ol_core::{window::Rect, AppError, AppResult};
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::{
    BHID_DataObject, FOLDERID_Screenshots, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop, SHGetKnownFolderPath,
    SHQueryUserNotificationState, KF_FLAG_DEFAULT, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Default)]
pub struct Watch(Turn);
impl Watch {
    /// Looks once where the pointer is. `at` is where the Dock stands, `busy` keeps it there, and `over_full` says whether
    /// it comes over an app that fills the screen. Answers whether it is to be seen.
    pub fn look(&mut self, at: Rect, near: f64, busy: bool, over_full: bool) -> bool {
        let mut p = POINT::default();
        // SAFETY: a live output.
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return self.0.shown;
        }
        let Some(screen) = screen() else { return self.0.shown };
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        // On it or just beside it, down to the edge of the screen.
        let on = inside(p, screen) && x >= at.x - near && x <= at.x + at.w + near && y >= at.y - near;
        let edge = at_edge(p, screen, Side::Bottom) && (self.0.shown || over_full || !full());
        self.0 = self.0.next(edge, self.0.shown && (busy || on));
        self.0.shown
    }
}
/// A game, a film or a presentation has the screen.
pub fn full() -> bool {
    // SAFETY: only asks.
    unsafe { SHQueryUserNotificationState() }
        .is_ok_and(|s| [QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&s))
}
fn screen() -> Option<RECT> {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: a live output of the size given.
    unsafe {
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m)
            .as_bool()
            .then_some(m.rcMonitor)
    }
}

/// A menu at the pointer. Waits for the choice, so never on the thread of a window.
pub fn menu(items: &[&str]) -> Option<usize> {
    let mut p = POINT::default();
    // SAFETY: the menu and its owner belong to this thread, live until the choice is made, and are given back here.
    unsafe {
        GetCursorPos(&mut p).ok()?;
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let owner =
            CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, p.x, p.y, 0, 0, None, None, None, None).ok()?;
        let chosen = CreatePopupMenu().ok().map(|m| {
            for (i, text) in items.iter().enumerate() {
                let _ = AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(*text));
            }
            // Otherwise it stays when the person presses elsewhere.
            let _ = SetForegroundWindow(owner);
            let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN;
            let n = TrackPopupMenu(m, how, p.x, p.y, None, owner, None).0;
            let _ = DestroyMenu(m);
            n
        });
        let _ = DestroyWindow(owner);
        usize::try_from(chosen?).ok()?.checked_sub(1)
    }
}

/// Lets the person carry a file from here into another app. On the thread of the window, while the button is held.
pub fn pull_file(window: isize, path: &Path) -> AppResult<()> {
    carried(window, path).map(|_| ())
}
/// The same, and says whether somebody took it.
pub(crate) fn carried(window: isize, path: &Path) -> AppResult<bool> {
    let bad = |_| AppError::invalid("다시 끌어 주세요.");
    // The shell knows no path with steps back in it.
    struct Carries;
    impl Drop for Carries {
        fn drop(&mut self) {
            crate::catch::CARRIES.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    crate::catch::CARRIES.store(true, std::sync::atomic::Ordering::SeqCst);
    let _until = Carries;
    let path = std::path::absolute(path).map_err(|_| AppError::invalid("파일을 찾지 못했습니다."))?;
    // SAFETY: interfaces of this thread; the call ends when the button is let go.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).map_err(bad)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).map_err(bad)?;
        let how: DROPEFFECT = SHDoDragDrop(Some(HWND(window as _)), &data, None, DROPEFFECT_COPY).map_err(bad)?;
        Ok(how.0 != 0)
    }
}
/// Where Windows puts its own screenshots.
pub fn screenshots() -> Option<PathBuf> {
    // SAFETY: the text belongs to us and is given back once it has been read.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.map(PathBuf::from)
    }
}
pub use crate::apps::file_of;
pub fn minimize(id: &str) -> AppResult<()> {
    crate::windows::minimize(id, true)
}
