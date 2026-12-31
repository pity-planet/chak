//! Decides whether plain Backspace may mean "Move to Trash" right now, from what Finder itself reports.
//! Anything unclear is a refusal, and a refusal always leaves the key alone.

use crate::ax::Element;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSString, NSURL};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotFinder,
    /// Focus is in a text field, a dialog or anything else that is not a known file list.
    NotFileList,
    NoSelection,
    /// Finder did not say which files are selected.
    UnknownItems,
    InTrash,
    /// The volume offers no Trash, is read-only or is not local.
    NoTrash,
    Cloud,
    /// The menu command is missing or disabled.
    NoCommand,
}

pub struct Selection {
    pub window: Element,
    pub files: Vec<FileId>,
}

/// A file as it is known to its volume, whatever its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileId {
    pub path: PathBuf,
    pub volume: u64,
    pub number: u64,
}

pub fn app() -> Option<Element> {
    pid().map(Element::app)
}
pub(crate) fn pid() -> Option<i32> {
    let id = NSString::from_str("com.apple.finder");
    let list = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    list.firstObject().map(|a| a.processIdentifier())
}

/// The file a list item stands for. Finder hands out file-reference URLs, which are resolved here.
pub fn path_of(item: &Element) -> Option<PathBuf> {
    fn search(e: &Element, depth: u8) -> Option<String> {
        if let Some(u) = e.url("AXURL") {
            return Some(u);
        }
        if depth == 0 {
            return None;
        }
        e.elements("AXChildren").ok()?.iter().take(6).find_map(|c| search(c, depth - 1))
    }
    let url = NSURL::URLWithString(&NSString::from_str(&search(item, 3)?))?;
    Some(PathBuf::from(url.filePathURL()?.path()?.to_string()))
}

/// Where files lie on the desktop. Only their places are asked for, no name and no address.
pub fn desktop_places() -> Vec<ol_core::window::Rect> {
    let Some(finder) = app() else { return Vec::new() };
    let desktop = |e: &Element| e.string("AXRole").as_deref() == Some("AXScrollArea");
    let inside = |e: &Element| e.elements("AXChildren").unwrap_or_default();
    // The desktop is the one scroll area that belongs to the app itself and not to a window; in it lies one group.
    let groups = inside(&finder).into_iter().filter(desktop).flat_map(|d| inside(&d));
    let each = groups.flat_map(|g| {
        let all = inside(&g);
        if all.is_empty() {
            vec![g]
        } else {
            all
        }
    });
    each.take(400).filter_map(|e| e.bounds().ok()).filter(|r| r.w < 400.0 && r.h < 400.0).collect()
}

/// The file whose row or picture lies at a point of the screen, on the desktop too.
pub fn file_at(finder: &Element, x: f64, y: f64) -> Option<PathBuf> {
    let mut here = Some(finder.part_at(x, y));
    // The name, the picture and the row belong to one item; what is above them is the list.
    for _ in 0..5 {
        let e = here?;
        let role = e.string("AXRole").unwrap_or_default();
        if matches!(role.as_str(), "AXList" | "AXOutline" | "AXTable" | "AXBrowser" | "AXWindow" | "AXScrollArea") {
            return None;
        }
        // A group may hold the whole desktop, whose first file is not the one that is meant.
        let own = role != "AXGroup" || e.url("AXURL").is_some();
        if let Some(p) = own.then(|| path_of(&e)).flatten() {
            return Some(p);
        }
        here = parent(&e);
    }
    None
}

pub fn selected(list: &Element) -> Vec<Element> {
    ["AXSelectedRows", "AXSelectedChildren", "AXSelectedCells"]
        .iter()
        .find_map(|n| list.elements(n).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

fn parent(e: &Element) -> Option<Element> {
    e.element("AXParent").ok()
}

/// True only for the four file views of an ordinary Finder window. The sidebar, the Desktop, text fields and
/// dialogs all look different and fall through to `false`.
fn is_file_list(focused: &Element) -> bool {
    let role = focused.string("AXRole").unwrap_or_default();
    let id = focused.string("AXIdentifier").unwrap_or_default();
    let known = match (role.as_str(), id.as_str()) {
        ("AXOutline", "ListView") | ("AXList", "IconView" | "GalleryView") => true,
        // A column has no name of its own; the browser around it does.
        ("AXList", _) => std::iter::successors(parent(focused), parent)
            .take(3)
            .any(|p| p.string("AXIdentifier").as_deref() == Some("ColumnView")),
        _ => false,
    };
    known
        && focused.element("AXWindow").is_ok_and(|w| {
            w.string("AXIdentifier").as_deref() == Some("FinderWindow")
                && w.string("AXSubrole").as_deref() == Some("AXStandardWindow")
                && !w.flag("AXModal").unwrap_or(true)
        })
}

/// Pure part of the check, so every rule can be tested without Finder.
pub fn check_path(path: &str, mounts: &[String]) -> Result<(), Refusal> {
    let has = |part: &str| path.split('/').any(|c| c == part);
    if has(".Trash") || has(".Trashes") {
        return Err(Refusal::InTrash);
    }
    if path.ends_with(".icloud")
        || path.contains("/Library/Mobile Documents/")
        || path.contains("/Library/CloudStorage/")
    {
        return Err(Refusal::Cloud);
    }
    // Only the volume the system runs from is certain to have a working Trash. Anything mounted elsewhere is left
    // to Finder's own shortcut, which can ask before deleting for good.
    let inside =
        |m: &String| path.strip_prefix(m.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let foreign = mounts.iter().filter(|m| m.as_str() != "/" && m.as_str() != "/System/Volumes/Data").any(inside);
    if foreign || path.starts_with("/Volumes/") || path.starts_with("/Network/") || !path.starts_with('/') {
        return Err(Refusal::NoTrash);
    }
    Ok(())
}

/// Reads the kernel's mount table; touches no file on any volume.
fn mounts() -> Vec<String> {
    let mut list: *mut libc::statfs = std::ptr::null_mut();
    // SAFETY: getmntinfo points `list` at a buffer it owns for this thread's next call; it is copied out at once.
    unsafe {
        let n = libc::getmntinfo(&mut list, libc::MNT_NOWAIT);
        if n <= 0 || list.is_null() {
            return Vec::new();
        }
        std::slice::from_raw_parts(list, usize::try_from(n).unwrap_or(0))
            .iter()
            .map(|m| std::ffi::CStr::from_ptr(m.f_mntonname.as_ptr()).to_string_lossy().into_owned())
            .collect()
    }
}

/// What is selected in the front app: files in a Finder list, or text in the focused element of any other app.
pub fn selection() -> ol_core::AppResult<ol_core::platform::Selected> {
    use ol_core::platform::Selected;
    const MAX_TEXT: usize = 100_000;
    crate::windows::require_access()?;
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    let Some(pid) = crate::windows::front_pid(own) else { return Ok(Selected::Nothing) };
    let front = Element::app(pid);
    let Ok(focused) = front.element("AXFocusedUIElement") else { return Ok(Selected::Nothing) };
    // Password fields never give out their content, and none is asked for here either.
    if focused.string("AXSubrole").as_deref() == Some("AXSecureTextField") {
        return Ok(Selected::Nothing);
    }
    if app().is_some_and(|f| f == front) && is_file_list(&focused) {
        let paths: Vec<_> = selected(&focused).iter().take(500).filter_map(path_of).collect();
        return Ok(if paths.is_empty() { Selected::Nothing } else { Selected::Files(paths) });
    }
    Ok(match focused.string("AXSelectedText").filter(|t| !t.trim().is_empty()) {
        Some(t) => Selected::Text(t.chars().take(MAX_TEXT).collect()),
        None => Selected::Nothing,
    })
}

const COMMAND_BACKSPACE: i64 = 51;

/// Finder's own "Move to Trash": the enabled item whose shortcut is exactly Command-Backspace. The dangerous
/// neighbours, "Delete Immediately" and "Empty Trash", use the same key with other modifiers and never match.
fn trash_command(finder: &Element) -> Option<Element> {
    let is_it = |m: &Element| {
        m.number("AXMenuItemCmdVirtualKey") == Some(COMMAND_BACKSPACE) && m.number("AXMenuItemCmdModifiers") == Some(0)
    };
    for menu in finder.element("AXMenuBar").ok()?.elements("AXChildren").ok()? {
        for list in menu.elements("AXChildren").unwrap_or_default() {
            if let Some(hit) = list.elements("AXChildren").unwrap_or_default().into_iter().find(is_it) {
                return Some(hit);
            }
        }
    }
    None
}

/// Remembers the menu item, because looking it up takes longer than a key press may wait.
#[derive(Default)]
pub struct Gate {
    command: Option<Element>,
}

/// More than this takes too long to look at within one key press, and nothing goes unlooked at.
const MOST: usize = 40;
/// Locked by the user or the system, or only a stand-in for a file that lives elsewhere.
const HELD: u32 = libc::UF_IMMUTABLE | libc::UF_APPEND | libc::SF_IMMUTABLE | libc::SF_APPEND | SF_DATALESS;
const SF_DATALESS: u32 = 0x4000_0000;

/// `None` for anything Finder could not simply move to this volume's Trash.
fn file_id(path: PathBuf, mounts: &[String]) -> Option<FileId> {
    use std::os::macos::fs::MetadataExt as _;
    use std::os::unix::fs::MetadataExt as _;
    let m = path.symlink_metadata().ok()?;
    if m.st_flags() & HELD != 0 {
        return None;
    }
    // Through a linked folder the file may lie on another volume; the place it really is in decides.
    let folder = path.parent()?.canonicalize().ok()?;
    check_path(folder.to_str()?, mounts).ok()?;
    let c = std::ffi::CString::new(folder.as_os_str().as_encoded_bytes()).ok()?;
    let mut fs = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: a valid path and room for the answer, which is only read after success.
    let flags = unsafe { (libc::statfs(c.as_ptr(), fs.as_mut_ptr()) == 0).then(|| fs.assume_init().f_flags)? };
    let local = flags & libc::MNT_LOCAL as u32 != 0 && flags & libc::MNT_RDONLY as u32 == 0;
    local.then(|| FileId { volume: m.dev(), number: m.ino(), path })
}

/// Volume and number of everything in the Trash; `None` when macOS does not let us look.
pub fn in_trash() -> Option<std::collections::HashSet<(u64, u64)>> {
    use std::os::unix::fs::MetadataExt;
    let list = std::fs::read_dir(PathBuf::from(std::env::var_os("HOME")?).join(".Trash")).ok()?;
    Some(list.flatten().filter_map(|e| e.path().symlink_metadata().ok()).map(|m| (m.dev(), m.ino())).collect())
}

/// Nothing between the focus and its window takes text.
fn no_text_around(focused: &Element, window: &Element) -> bool {
    let mut at = focused.clone();
    for _ in 0..12 {
        if at == *window {
            return true;
        }
        let Some(role) = at.string("AXRole") else { return false };
        if role.contains("Text") || role == "AXComboBox" || at.flag("AXEditable").unwrap_or(false) {
            return false;
        }
        let Some(up) = parent(&at) else { return false };
        at = up;
    }
    false
}

impl Gate {
    pub fn warm_up(&mut self) {
        self.command = app().as_ref().and_then(trash_command);
    }

    pub fn check(&mut self) -> Result<Selection, Refusal> {
        let finder = app().ok_or(Refusal::NotFinder)?;
        if !finder.flag("AXFrontmost").unwrap_or(false) {
            return Err(Refusal::NotFinder);
        }
        let focused = finder.element("AXFocusedUIElement").map_err(|_| Refusal::NotFileList)?;
        if !is_file_list(&focused) {
            return Err(Refusal::NotFileList);
        }
        let items = selected(&focused);
        if items.is_empty() {
            return Err(Refusal::NoSelection);
        }
        if items.len() > MOST {
            return Err(Refusal::UnknownItems);
        }
        let window = finder.element("AXFocusedWindow").map_err(|_| Refusal::NotFileList)?;
        if focused.element("AXWindow").ok().as_ref() != Some(&window) || !no_text_around(&focused, &window) {
            return Err(Refusal::NotFileList);
        }
        let mounts = mounts();
        // Not knowing what is mounted where is no answer.
        if !mounts.iter().any(|m| m == "/") {
            return Err(Refusal::NoTrash);
        }
        let mut files = Vec::with_capacity(items.len());
        for item in &items {
            let path = path_of(item).ok_or(Refusal::UnknownItems)?;
            check_path(path.to_str().ok_or(Refusal::UnknownItems)?, &mounts)?;
            files.push(file_id(path, &mounts).ok_or(Refusal::NoTrash)?);
        }
        let usable = |c: &Element| {
            c.number("AXMenuItemCmdVirtualKey") == Some(COMMAND_BACKSPACE)
                && c.number("AXMenuItemCmdModifiers") == Some(0)
                && c.flag("AXEnabled").unwrap_or(false)
        };
        if !self.command.as_ref().is_some_and(usable) {
            self.warm_up();
        }
        if !self.command.as_ref().is_some_and(usable) {
            return Err(Refusal::NoCommand);
        }
        Ok(Selection { window, files })
    }

    /// Lets Finder do the move. Never called without a fresh `check`.
    pub fn press(&self) -> bool {
        // A slow answer still means the press was delivered, for example while Finder shows its own question.
        self.command.as_ref().is_some_and(|c| match c.press("AXPress") {
            Ok(()) => true,
            Err(e) => e.code == ol_core::ErrorCode::Timeout,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ordinary_places_on_the_system_volume_pass() {
        let mounts: Vec<String> =
            ["/", "/System/Volumes/Data", "/Volumes/USB", "/Users/me/share"].map(String::from).to_vec();
        let check = |p: &str| check_path(p, &mounts);
        assert_eq!(check("/Users/me/Downloads/a.txt"), Ok(()));
        assert_eq!(check("/private/tmp/x/a.txt"), Ok(()));
        assert_eq!(check("/Users/me/.Trash/a.txt"), Err(Refusal::InTrash));
        assert_eq!(check("/Volumes/USB/.Trashes/501/a"), Err(Refusal::InTrash));
        assert_eq!(check("/Volumes/USB/a.txt"), Err(Refusal::NoTrash));
        assert_eq!(check("/Users/me/share/a.txt"), Err(Refusal::NoTrash));
        assert_eq!(check("/Users/me/shared/a.txt"), Ok(()));
        assert_eq!(check("/Users/me/Library/Mobile Documents/com~apple~CloudDocs/a"), Err(Refusal::Cloud));
        assert_eq!(check("/Users/me/Library/CloudStorage/Box/a"), Err(Refusal::Cloud));
        assert_eq!(check("/Users/me/Documents/.report.pdf.icloud"), Err(Refusal::Cloud));
        assert_eq!(check("relative"), Err(Refusal::NoTrash));
        assert_eq!(check("/Users/me/my.Trash notes.txt"), Ok(()));
    }

    #[test]
    fn files_are_known_by_number_and_locked_ones_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("ol-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mounts = vec!["/".to_owned()];
        // A Korean name, composed and decomposed: the same file either way.
        let file = dir.join("한글 이름.txt");
        std::fs::write(&file, "x").unwrap();
        let id = file_id(file.clone(), &mounts).unwrap();
        let other = file_id(dir.join("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} 이름.txt"), &mounts);
        assert!(other.is_none_or(|o| o.number == id.number));
        // Reached through a linked folder it is still judged by where it lies.
        let link = dir.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert_eq!(file_id(link.join("한글 이름.txt"), &mounts).unwrap().number, id.number);
        // Simulate a separate mount at the actual destination, wherever the test runs.
        let mounted = dir.canonicalize().unwrap();
        let mounts_with_disk = ["/".to_owned(), mounted.to_str().unwrap().to_owned()];
        assert!(file_id(link.join("한글 이름.txt"), &mounts_with_disk).is_none());
        let c = std::ffi::CString::new(file.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a file of this test.
        unsafe { libc::chflags(c.as_ptr(), libc::UF_IMMUTABLE) };
        assert!(file_id(file.clone(), &mounts).is_none());
        // SAFETY: as above.
        unsafe { libc::chflags(c.as_ptr(), 0) };
        assert!(file_id(dir.join("gone.txt"), &mounts).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
