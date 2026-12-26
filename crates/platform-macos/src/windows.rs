//! Windows of other apps through Accessibility; stacking order through CGWindowList.

use crate::ax::Element;
use crate::displays;
use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption};
use ol_core::window::{display_for, Rect, WindowInfo};
use ol_core::{AppError, AppResult, ErrorCode};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

struct Known {
    pid: i32,
    element: Element,
}

/// Hands out opaque IDs. An ID is never reused while the app runs, so a stale one can only be "not found".
#[derive(Default)]
pub struct Windows {
    known: Mutex<(u64, HashMap<u64, Known>)>,
}

fn gone() -> AppError {
    AppError::new(ErrorCode::NotFound, "창이 이미 닫혔습니다.")
}

pub fn require_access() -> AppResult<()> {
    if crate::ax_trusted() {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::PermissionDenied, "손쉬운 사용 권한이 필요합니다. 시스템 설정에서 허용하세요."))
    }
}

fn is_ordinary(w: &Element) -> bool {
    w.string("AXSubrole").as_deref() == Some("AXStandardWindow")
}

fn user_apps() -> Vec<(i32, objc2::rc::Retained<NSRunningApplication>)> {
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular && !a.isTerminated())
        .map(|a| (a.processIdentifier(), a))
        .filter(|(pid, _)| *pid > 0 && *pid != own)
        .collect()
}

/// (pid, bounds) of normal-level windows on the current Space, front to back.
fn stacking() -> Vec<(i32, Rect)> {
    on_screen(true)
}

/// As above; with `ordinary` off also dialogs, panels, menus and everything else that can lie on top.
pub(crate) fn on_screen(ordinary: bool) -> Vec<(i32, Rect)> {
    layers(|level, _| !ordinary || level == Some(0))
}

/// The app and the level of the uppermost window at a place, ours left out.
pub(crate) fn under(x: f64, y: f64) -> Option<(i32, i64)> {
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    let levels = std::cell::RefCell::new(Vec::new());
    let there = layers(|l, r| {
        let inside = (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y);
        if inside {
            levels.borrow_mut().push(l.unwrap_or(0));
        }
        inside
    });
    there.into_iter().map(|(pid, _)| pid).zip(levels.into_inner()).find(|(pid, _)| *pid != own)
}

/// Whether a menu is open somewhere: nothing else may come under the pointer then.
pub fn menu_open() -> bool {
    const MENU: i64 = 101;
    !layers(|level, _| level == Some(MENU)).is_empty()
}

fn layers(include: impl Fn(Option<i64>, Rect) -> bool) -> Vec<(i32, Rect)> {
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else { return Vec::new() };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<objc2_core_foundation::CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
        d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64()
    };
    list.iter()
        .filter_map(|d| {
            let pid = i32::try_from(number(&d, "kCGWindowOwnerPID")?).ok()?;
            let bounds = d.get(&CFString::from_str("kCGWindowBounds"))?;
            let bounds = bounds.downcast_ref::<CFDictionary>()?;
            let mut r = CGRect::default();
            // SAFETY: the dictionary is the CGRect representation this function reads; `r` is a valid out-pointer.
            unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut r) }
                .then(|| (pid, Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)))
                .filter(|(_, r)| include(number(&d, "kCGWindowLayer"), *r))
        })
        .collect()
}

/// The number the window server has for a window at a place.
pub(crate) fn number_of(pid: i32, at: &Rect) -> Option<u32> {
    number_among(CGWindowListOption::OptionOnScreenOnly, pid, at)
}
/// The same on every desktop.
pub(crate) fn number_anywhere(pid: i32, at: &Rect) -> Option<u32> {
    number_among(CGWindowListOption::OptionAll, pid, at)
}
fn number_among(which: CGWindowListOption, pid: i32, at: &Rect) -> Option<u32> {
    let options = which | CGWindowListOption::ExcludeDesktopElements;
    let list = CGWindowListCopyWindowInfo(options, 0)?;
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<objc2_core_foundation::CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
        d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64()
    };
    list.iter().find_map(|d| {
        if number(&d, "kCGWindowLayer") != Some(0) || number(&d, "kCGWindowOwnerPID") != Some(i64::from(pid)) {
            return None;
        }
        let bounds = d.get(&CFString::from_str("kCGWindowBounds"))?;
        let mut r = CGRect::default();
        // SAFETY: the dictionary is the CGRect representation this function reads; `r` is a valid out-pointer.
        let read =
            unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds.downcast_ref::<CFDictionary>()?), &mut r) };
        let r = Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height);
        (read && r.distance(at) <= 3.0).then(|| u32::try_from(number(&d, "kCGWindowNumber")?).ok()).flatten()
    })
}

/// The numbers of all ordinary windows of an app, on every desktop.
pub(crate) fn numbers_of(pid: i32) -> Vec<u32> {
    let options = CGWindowListOption::OptionAll | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else { return Vec::new() };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<objc2_core_foundation::CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
        d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64()
    };
    list.iter()
        .filter(|d| number(d, "kCGWindowLayer") == Some(0) && number(d, "kCGWindowOwnerPID") == Some(i64::from(pid)))
        .filter_map(|d| u32::try_from(number(&d, "kCGWindowNumber")?).ok())
        .collect()
}

/// The app the user is working in. While our panel has the keyboard, macOS names us as the front app although the
/// user's app kept its place; the topmost ordinary window that is not ours then tells which one that is.
pub fn front_pid(own: i32) -> Option<i32> {
    match NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()) {
        Some(pid) if pid != own => Some(pid),
        _ => stacking().iter().find(|(pid, _)| *pid != own).map(|(pid, _)| *pid),
    }
}

impl Windows {
    fn id_for(&self, pid: i32, element: &Element) -> String {
        let mut k = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((id, _)) = k.1.iter().find(|(_, v)| v.pid == pid && v.element == *element) {
            return format!("mac-{id}");
        }
        k.0 += 1;
        let id = k.0;
        k.1.insert(id, Known { pid, element: element.clone() });
        format!("mac-{id}")
    }

    pub(crate) fn find(&self, id: &str) -> AppResult<(i32, Element)> {
        require_access()?;
        let n: u64 = id.strip_prefix("mac-").and_then(|s| s.parse().ok()).ok_or_else(gone)?;
        let k = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        k.1.get(&n).map(|w| (w.pid, w.element.clone())).ok_or_else(gone)
    }

    fn describe(&self, pid: i32, app: &NSRunningApplication, w: &Element, focused: bool) -> AppResult<WindowInfo> {
        let bounds = w.bounds()?;
        let displays = displays::list()?;
        Ok(WindowInfo {
            id: self.id_for(pid, w),
            app_id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(),
            app_name: app.localizedName().map(|s| s.to_string()).unwrap_or_default(),
            title: w.string("AXTitle").filter(|t| !t.is_empty()),
            bounds,
            display_id: display_for(&bounds, &displays).map(|d| d.id.clone()),
            minimized: w.flag("AXMinimized").unwrap_or(false),
            focused,
            movable: w.settable("AXPosition"),
            resizable: w.settable("AXSize"),
            fullscreen: w.flag("AXFullScreen").unwrap_or(false),
        })
    }

    pub fn list(&self) -> AppResult<Vec<WindowInfo>> {
        require_access()?;
        let front = NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
        let mut out = Vec::new();
        let mut alive = Vec::new();
        for (pid, app) in user_apps() {
            let root = Element::app(pid);
            // One silent app must not hide the windows of all others.
            let Ok(windows) = root.elements("AXWindows") else { continue };
            let focused = (front == Some(pid)).then(|| root.element("AXFocusedWindow").ok()).flatten();
            for w in windows.iter().filter(|w| is_ordinary(w)) {
                if let Ok(info) = self.describe(pid, &app, w, focused.as_ref() == Some(w)) {
                    out.push((pid, info));
                }
            }
            alive.push(pid);
        }
        let order = stacking();
        out.sort_by_key(|(pid, w)| {
            order.iter().position(|(p, r)| p == pid && r.distance(&w.bounds) <= 2.0).unwrap_or(usize::MAX)
        });
        // Forget handles whose process has ended.
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .retain(|_, k| alive.contains(&k.pid) || running(k.pid).is_some());
        Ok(out.into_iter().map(|(_, w)| w).collect())
    }

    /// Windows of one app. The main and the focused window are asked for by name, because the ordinary list leaves out
    /// everything on other desktops.
    pub fn of_app(&self, app_id: &str) -> AppResult<Vec<WindowInfo>> {
        require_access()?;
        let mut out = Vec::new();
        for (pid, app) in user_apps() {
            if app.bundleIdentifier().is_none_or(|b| b.to_string() != app_id) {
                continue;
            }
            let root = Element::app(pid);
            let mut seen = root.elements("AXWindows").unwrap_or_default();
            for name in ["AXMainWindow", "AXFocusedWindow"] {
                if let Ok(w) = root.element(name) {
                    if !seen.contains(&w) {
                        seen.push(w);
                    }
                }
            }
            out.extend(seen.iter().filter(|w| is_ordinary(w)).filter_map(|w| self.describe(pid, &app, w, false).ok()));
        }
        Ok(out)
    }

    pub fn foreground(&self) -> AppResult<Option<WindowInfo>> {
        require_access()?;
        let own = i32::try_from(std::process::id()).unwrap_or(-1);
        let Some(pid) = front_pid(own) else { return Ok(None) };
        let Some(app) = running(pid) else { return Ok(None) };
        match Element::app(pid).element("AXFocusedWindow") {
            Ok(w) if is_ordinary(&w) => self.describe(pid, &app, &w, true).map(Some),
            _ => Ok(None),
        }
    }

    pub fn get(&self, id: &str) -> AppResult<WindowInfo> {
        let (pid, w) = self.find(id)?;
        let app = running(pid).ok_or_else(gone)?;
        let focused = app.isActive() && Element::app(pid).element("AXFocusedWindow").is_ok_and(|f| f == w);
        self.describe(pid, &app, &w, focused)
    }

    pub fn place(&self, id: &str, rect: Rect) -> AppResult<Rect> {
        if !rect.is_valid() {
            return Err(AppError::invalid("창 위치 값이 올바르지 않습니다."));
        }
        let (_, w) = self.find(id)?;
        if w.flag("AXFullScreen").unwrap_or(false) {
            return Err(AppError::new(
                ErrorCode::Conflict,
                "전체 화면에서는 창을 옮길 수 없습니다. 전체 화면을 먼저 해제하세요.",
            ));
        }
        unminimize(&w)?;
        // Shrink, move, then size again: macOS clamps a size to the display the window is on at that moment.
        let resizable = w.settable("AXSize");
        if resizable {
            patiently(|| w.set_size(&rect))?;
        }
        patiently(|| w.set_position(&rect))?;
        if resizable {
            patiently(|| w.set_size(&rect))?;
        }
        settle(&w)
    }

    /// Position only, and no waiting: for tucking a window away and bringing it back.
    pub fn shift(&self, id: &str, x: f64, y: f64) -> AppResult<()> {
        let w = self.find(id)?.1;
        patiently(|| w.set_position(&Rect::new(x, y, 0.0, 0.0)))
    }

    pub fn set_minimized(&self, id: &str, minimized: bool) -> AppResult<()> {
        let w = self.find(id)?.1;
        if minimized {
            patiently(|| w.set_flag("AXMinimized", true))
        } else {
            unminimize(&w)
        }
    }

    pub fn activate(&self, id: &str) -> AppResult<()> {
        let (pid, w) = self.find(id)?;
        let app = running(pid).ok_or_else(gone)?;
        unminimize(&w)?;
        match patiently(|| w.press("AXRaise")) {
            // Some apps, Calculator among them, have no raise action; bringing the app forward is enough for them.
            Err(e) if e.code != ErrorCode::Unsupported => return Err(e),
            _ => {}
        }
        // Not every app lets its main window be chosen; raising already did the visible part.
        let _ = w.set_flag("AXMain", true);
        app.activateWithOptions(NSApplicationActivationOptions::empty());
        if !became_front(pid, 45) {
            // macOS may ignore the request of an app that is not active itself, such as ours.
            Element::app(pid).set_flag("AXFrontmost", true)?;
            if !became_front(pid, 800) {
                return Err(AppError::new(ErrorCode::Timeout, "앱을 앞으로 가져오지 못했습니다."));
            }
        }
        Ok(())
    }

    pub fn is_away(&self, id: &str) -> bool {
        let Ok((pid, w)) = self.find(id) else { return false };
        w.flag("AXMinimized").unwrap_or(false) || running(pid).is_some_and(|a| a.isHidden())
    }
    pub fn is_here(&self, id: &str) -> bool {
        let Ok((pid, w)) = self.find(id) else { return false };
        w.bounds().is_ok_and(|at| stacking().iter().any(|(p, r)| *p == pid && r.distance(&at) <= 2.5))
    }
    /// Before the other windows of its app, and before those of all apps when the app is in front.
    pub fn raise(&self, id: &str) -> AppResult<()> {
        self.find(id)?.1.press("AXRaise")
    }
    pub fn make_main(&self, id: &str) -> AppResult<()> {
        self.find(id)?.1.set_flag("AXMain", true)
    }

    /// Presses whatever is at a point of a window whose app must not come forward. Text fields get the caret; keys
    /// then follow through the card.
    pub fn press_at(&self, id: &str, x: f64, y: f64) -> AppResult<()> {
        let (_, w) = self.find(id)?;
        // Keys go to the app's main window, which need not be this one.
        let _ = w.set_flag("AXMain", true);
        let mut at = Some(w.part_at(x, y));
        for _ in 0..6 {
            let Some(e) = at.filter(|e| *e != w) else { break };
            let role = e.string("AXRole").unwrap_or_default();
            if matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") {
                return e.set_flag("AXFocused", true);
            }
            match e.press("AXPress") {
                Ok(()) => return Ok(()),
                // It opened a menu or a question, and only answers when that is closed.
                Err(e) if e.code == ErrorCode::Timeout => return Ok(()),
                Err(_) if e.settable("AXSelected") && e.set_flag("AXSelected", true).is_ok() => return Ok(()),
                Err(_) => {}
            }
            at = e.element("AXParent").ok();
        }
        Err(AppError::unsupported("전체 화면에서는 이 앱의 이 부분을 누를 수 없습니다."))
    }

    /// Waits until the window has the keyboard; before that, an app only wakes up on a click instead of obeying it.
    pub fn wait_for_focus(&self, id: &str, within: Duration) -> bool {
        let Ok((pid, w)) = self.find(id) else { return false };
        let deadline = Instant::now() + within;
        loop {
            let focused = Element::app(pid).element("AXFocusedWindow").is_ok_and(|f| f == w);
            if focused {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn set_full_screen(&self, id: &str, on: bool) -> AppResult<()> {
        self.find(id)?.1.set_flag("AXFullScreen", on)
    }

    pub fn owner(&self, id: &str) -> AppResult<i32> {
        self.find(id).map(|(pid, _)| pid)
    }

    pub fn hide_app(&self, id: &str, hidden: bool) -> AppResult<()> {
        let (pid, _) = self.find(id)?;
        let app = running(pid).ok_or_else(gone)?;
        let root = Element::app(pid);
        // An app that does not answer is told all the same, and one that says so while its windows are on the screen.
        let there = || stacking().iter().any(|(p, r)| *p == pid && r.w > 3.0 && r.h > 3.0);
        if root.flag("AXHidden").ok() == Some(hidden) && !(hidden && there()) {
            return Ok(());
        }
        // Either way works for most apps; asking twice does no harm.
        let _ = if hidden { app.hide() } else { app.unhide() };
        let deadline = Instant::now() + Duration::from_millis(700);
        while root.flag("AXHidden").unwrap_or(hidden) != hidden {
            if Instant::now() > deadline {
                // Without the right to ask this one fails, although the app has done it.
                return root.set_flag("AXHidden", hidden).or_else(|e| {
                    if app.isHidden() == hidden {
                        Ok(())
                    } else {
                        Err(e)
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Ok(())
    }

    pub fn close(&self, id: &str) -> AppResult<()> {
        self.find(id)?.1.element("AXCloseButton")?.press("AXPress")
    }
}

fn running(pid: i32) -> Option<objc2::rc::Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid).filter(|a| !a.isTerminated())
}

/// Asks the app itself: NSWorkspace only learns of a switch when our main run loop turns.
fn became_front(pid: i32, within_ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(within_ms);
    loop {
        if Element::app(pid).flag("AXFrontmost").unwrap_or(false) {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// An app stops answering for a moment while it animates a window into or out of the Dock. Every request used here
/// may safely be sent twice.
fn patiently<T>(mut ask: impl FnMut() -> AppResult<T>) -> AppResult<T> {
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match ask() {
            Err(e) if e.code == ErrorCode::Timeout && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40));
            }
            other => return other,
        }
    }
}

fn unminimize(w: &Element) -> AppResult<()> {
    if !patiently(|| w.flag("AXMinimized")).unwrap_or(false) {
        return Ok(());
    }
    patiently(|| w.set_flag("AXMinimized", false))?;
    let deadline = Instant::now() + Duration::from_millis(1500);
    while patiently(|| w.flag("AXMinimized"))? {
        if Instant::now() > deadline {
            return Err(AppError::new(ErrorCode::Timeout, "창이 열리지 않습니다. 잠시 뒤 다시 시도하세요."));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Reads the position until two reads agree; some apps animate or correct their size afterwards.
fn settle(w: &Element) -> AppResult<Rect> {
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut last = patiently(|| w.bounds())?;
    loop {
        std::thread::sleep(Duration::from_millis(30));
        let now = patiently(|| w.bounds())?;
        if now == last || Instant::now() > deadline {
            return Ok(now);
        }
        last = now;
    }
}

pub fn yield_front(pid: i32) -> AppResult<()> {
    if !Element::app(pid).flag("AXFrontmost").unwrap_or(false) {
        return Ok(());
    }
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    // Wider than a sliver, so the window just tucked away does not count.
    let screen = displays::list()?.into_iter().find(|d| d.primary).map(|d| d.frame);
    let seen = |r: &Rect| screen.is_none_or(|s| r.x < s.x + s.w - 3.0 && r.y < s.y + s.h - 3.0);
    match stacking().iter().find(|(p, r)| *p != own && *p != pid && seen(r)) {
        Some((next, _)) => Element::app(*next).set_flag("AXFrontmost", true),
        None => Ok(()),
    }
}

/// The windows of an app that have a name, on every desktop. Many apps keep some ready that nobody has ever seen; those
/// have a name at times, but no desktop.
pub fn named(app_id: &str) -> usize {
    let pids: Vec<i64> = user_apps()
        .into_iter()
        .filter(|(_, a)| a.bundleIdentifier().is_some_and(|b| b.to_string() == app_id))
        .map(|(pid, _)| i64::from(pid))
        .collect();
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionAll, 0) else { return 0 };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<objc2_core_foundation::CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
        d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64()
    };
    let name = |d: &CFDictionary<CFString, CFType>| {
        let n = d.get(&CFString::from_str("kCGWindowName"))?;
        Some(!n.downcast_ref::<CFString>()?.to_string().trim().is_empty())
    };
    list.iter()
        .filter(|d| {
            number(d, "kCGWindowLayer") == Some(0)
                && number(d, "kCGWindowOwnerPID").is_some_and(|p| pids.contains(&p))
                && name(d) == Some(true)
                && number(d, "kCGWindowNumber")
                    .and_then(|n| u32::try_from(n).ok())
                    .is_none_or(crate::stack::on_a_desktop)
        })
        .count()
}

/// Shows an app again that was hidden as a whole. Needs no right to do so.
pub fn unhide(app_id: &str) -> bool {
    user_apps()
        .into_iter()
        .filter(|(_, a)| a.isHidden() && a.bundleIdentifier().is_some_and(|b| b.to_string() == app_id))
        .fold(false, |any, (_, a)| a.unhide() || any)
}

/// Lives as long as this app does.
pub fn watch_front(listener: std::sync::Arc<dyn Fn(i32) + Send + Sync>) -> AppResult<()> {
    use objc2_app_kit::{NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification};
    use objc2_foundation::NSNotification;
    crate::displays::on_main(move |_| {
        let block = block2::RcBlock::new(move |n: std::ptr::NonNull<NSNotification>| {
            // SAFETY: valid for the duration of the block; the key is a framework constant.
            let app = unsafe { n.as_ref().userInfo().and_then(|i| i.objectForKey(NSWorkspaceApplicationKey)) };
            if let Some(app) = app.and_then(|a| a.downcast::<NSRunningApplication>().ok()) {
                listener(app.processIdentifier());
            }
        });
        // SAFETY: a system notification name; the observer is meant to stay for good.
        let token = unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(token);
    })
}

/// Ends such a thread. A loop that is only just starting, or between two rounds, does not hear the first call.
pub(crate) fn end<T>(thread: &std::thread::JoinHandle<T>, stop: impl Fn()) {
    while !thread.is_finished() {
        stop();
        std::thread::sleep(Duration::from_millis(4));
    }
}
/// Runs the loop of a thread that gets events before the system does, until it is stopped or the person takes the right
/// away. A tap that stays without the right would hold up every key and click of the computer.
pub(crate) fn run_while_allowed() {
    use objc2_core_foundation::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRunResult};
    // SAFETY: a constant string exported by Core Foundation.
    let mode = unsafe { kCFRunLoopDefaultMode };
    while CFRunLoop::run_in_mode(mode, 1.0, false) == CFRunLoopRunResult::TimedOut && require_access().is_ok() {}
}
