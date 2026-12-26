//! Notification Center. There is no public call that opens it, so the clock in the menu bar is pressed the way
//! assistive software does it. The clock belongs to Control Center, which every Mac runs.

use crate::ax::Element;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use ol_core::{AppError, AppResult};

const OWNER: &str = "com.apple.controlcenter";
const CLOCK: &str = "com.apple.menuextra.clock";

fn clock() -> Option<Element> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(OWNER));
    let bar = Element::app(apps.firstObject()?.processIdentifier()).element("AXExtrasMenuBar").ok()?;
    let items = bar.elements("AXChildren").ok()?;
    items.into_iter().find(|i| i.string("AXIdentifier").as_deref() == Some(CLOCK))
}

/// Opens Notification Center, or closes it when it is open.
pub fn toggle() -> AppResult<()> {
    crate::windows::require_access()?;
    let clock =
        clock().ok_or_else(|| AppError::unsupported("메뉴 막대의 시계를 찾을 수 없어 알림 센터를 열지 못했습니다."))?;
    clock.press("AXPress")
}

/// Whether Notification Center is out. Its window then covers the whole screen, above all ordinary ones; the widgets on
/// the desktop belong to the same process but are small.
pub fn is_open() -> bool {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.notificationcenterui",
    ));
    let Some(pid) = apps.firstObject().map(|a| a.processIdentifier()) else { return false };
    crate::windows::on_screen(false).into_iter().any(|(owner, r)| owner == pid && r.w > 800.0 && r.h > 500.0)
}

/// What Control Center keeps in the menu bar, for tests on other versions of macOS.
#[doc(hidden)]
pub fn items() -> Vec<(String, String, String)> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(OWNER));
    let Some(a) = apps.firstObject() else { return Vec::new() };
    let Ok(bar) = Element::app(a.processIdentifier()).element("AXExtrasMenuBar") else { return Vec::new() };
    let text = |e: &Element, n: &str| e.string(n).unwrap_or_default();
    bar.elements("AXChildren")
        .unwrap_or_default()
        .iter()
        .map(|i| (text(i, "AXIdentifier"), text(i, "AXDescription"), text(i, "AXTitle")))
        .collect()
}
