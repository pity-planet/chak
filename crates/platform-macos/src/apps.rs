//! Installed apps: found by bundle in the standard folders, started by bundle identifier.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSRunningApplication,
    NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{NSBundle, NSDictionary, NSError, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSURL};
use ol_core::window::AppInfo;
use ol_core::{AppError, AppResult, ErrorCode};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["/Applications", "/System/Applications"].map(PathBuf::from).to_vec();
    if let Some(home) = std::env::var_os("HOME") {
        v.push(Path::new(&home).join("Applications"));
    }
    v
}

fn bundles(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == "app") {
            out.push(path);
        } else if depth > 0 && path.is_dir() && !path.is_symlink() {
            bundles(&path, depth - 1, out);
        }
    }
}

pub fn list() -> Vec<AppInfo> {
    let mut paths = vec![PathBuf::from("/System/Library/CoreServices/Finder.app")];
    for f in folders() {
        bundles(&f, 3, &mut paths);
    }
    // Apps kept elsewhere are known at least while they run.
    let regular = objc2_app_kit::NSApplicationActivationPolicy::Regular;
    let open = NSWorkspace::sharedWorkspace().runningApplications();
    paths.extend(
        open.iter()
            .filter(|a| a.activationPolicy() == regular)
            .filter_map(|a| Some(PathBuf::from(a.bundleURL()?.path()?.to_string()))),
    );
    let files = NSFileManager::defaultManager();
    let mut found: BTreeMap<String, AppInfo> = BTreeMap::new();
    for p in paths {
        let text = NSString::from_str(&p.to_string_lossy());
        let Some(id) = NSBundle::bundleWithPath(&text).and_then(|b| b.bundleIdentifier()) else { continue };
        let name = files.displayNameAtPath(&text).to_string();
        let name = name.strip_suffix(".app").unwrap_or(&name).to_owned();
        let running = !NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).is_empty();
        found.entry(id.to_string()).or_insert(AppInfo { id: id.to_string(), name, running });
    }
    let mut out: Vec<_> = found.into_values().collect();
    out.sort_by_cached_key(|a| a.name.to_lowercase());
    out
}

fn locate(app_id: &str) -> AppResult<Retained<NSURL>> {
    let well_formed = !app_id.is_empty()
        && app_id.len() <= 255
        && app_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !well_formed {
        return Err(AppError::invalid("앱을 찾을 수 없습니다."));
    }
    NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(app_id))
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "설치된 앱을 찾지 못했습니다."))
}

pub fn launch(app_id: &str, activate: bool) -> AppResult<()> {
    open(app_id, activate, None)
}
pub fn open(app_id: &str, activate: bool, path: Option<&str>) -> AppResult<()> {
    opened(app_id, activate, false, path)
}
/// Opens an app without showing it.
pub fn launch_hidden(app_id: &str) -> AppResult<()> {
    opened(app_id, false, true, None)
}
fn opened(app_id: &str, activate: bool, hidden: bool, path: Option<&str>) -> AppResult<()> {
    let url = locate(app_id)?;
    let (tx, rx) = channel();
    let done = RcBlock::new(move |_app: *mut NSRunningApplication, error: *mut NSError| {
        let _ = tx.send(error.is_null());
    });
    let how = NSWorkspaceOpenConfiguration::configuration();
    how.setActivates(activate);
    how.setHides(hidden);
    let ws = NSWorkspace::sharedWorkspace();
    if let Some(path) = path {
        let files =
            objc2_foundation::NSArray::from_retained_slice(&[NSURL::fileURLWithPath(&NSString::from_str(path))]);
        ws.openURLs_withApplicationAtURL_configuration_completionHandler(&files, &url, &how, Some(&done));
    } else {
        ws.openApplicationAtURL_configuration_completionHandler(&url, &how, Some(&done));
    }
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(AppError::internal("앱을 열지 못했습니다.")),
        Err(_) => Err(AppError::new(ErrorCode::Timeout, "앱이 열리지 않습니다. 잠시 뒤 다시 시도하세요.")),
    }
}

pub fn icon(app_id: &str, size: u32) -> AppResult<Vec<u8>> {
    let failed = || AppError::internal("앱 아이콘을 읽지 못했습니다.");
    let path = locate(app_id)?.path().ok_or_else(failed)?;
    let size = size.clamp(16, 256);
    let px = isize::try_from(size).map_err(|_| failed())?;
    let image = NSWorkspace::sharedWorkspace().iconForFile(&path);
    // SAFETY: null planes let the bitmap allocate its own storage for the stated 8-bit RGBA layout.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), px, px, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    }
    .ok_or_else(failed)?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap).ok_or_else(failed)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(size), f64::from(size))));
    NSGraphicsContext::restoreGraphicsState_class();
    // SAFETY: an empty property dictionary is valid for PNG.
    let data = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    data.map(|d| d.to_vec()).ok_or_else(failed)
}

/// The first of these processes with a place in the Dock.
pub fn first_app(pids: &[i32]) -> Option<String> {
    pids.iter().find_map(|pid| {
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(*pid)?;
        let ordinary = app.activationPolicy() == objc2_app_kit::NSApplicationActivationPolicy::Regular;
        app.bundleIdentifier().filter(|_| ordinary).map(|b| b.to_string())
    })
}

/// Processes above this one, nearest first.
pub fn parents(most: usize) -> Vec<i32> {
    let mut out = Vec::new();
    // SAFETY: plain call.
    let mut pid = unsafe { libc::getppid() };
    while pid > 1 && out.len() < most {
        out.push(pid);
        // SAFETY: all-zero bytes are a valid value of this plain C struct, and the call gets its exact size.
        let info = unsafe {
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
            let got = libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, std::ptr::from_mut(&mut info).cast(), size);
            if got != size {
                break;
            }
            info
        };
        pid = i32::try_from(info.pbi_ppid).unwrap_or(0);
    }
    out
}

pub fn is_locked() -> bool {
    // Pictures of our own windows can also be taken below the lock.
    #[cfg(feature = "probe")]
    if std::env::var_os("OL_TEST_LOCKED").is_some() {
        return false;
    }
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    let Some(d) = objc2_core_graphics::CGSessionCopyCurrentDictionary() else {
        // No session on screen at all, as after switching users.
        return true;
    };
    // SAFETY: documented to have CFString keys and CF values.
    let d: CFRetained<CFDictionary<CFString, CFType>> = unsafe { CFRetained::cast_unchecked(d) };
    d.get(&CFString::from_static_str("CGSSessionScreenIsLocked")).is_some_and(|v| {
        v.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool)
            || v.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64).is_some_and(|n| n != 0)
    })
}

pub fn tabs(app: &str, open: &[String]) -> AppResult<String> {
    use std::process::{Command, Stdio};
    let denied = || {
        AppError::new(
            ErrorCode::PermissionDenied,
            "브라우저를 조절할 권한이 없습니다. 시스템 설정 > 개인정보 보호 및 보안 > 자동화에서 허용하세요.",
        )
    };
    use std::io::Write;
    // Keep addresses out of both the script source and the process argument list.
    let data = serde_json::to_vec(open).map_err(|_| denied())?;
    let mut child = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", include_str!("tabs.js"), app])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| denied())?;
    let written = child.stdin.take().is_some_and(|mut input| input.write_all(&data).is_ok());
    // The first time the system asks the person, which takes as long as it takes. A browser that does not answer at all
    // must not hold up the page for ever.
    let id = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output()));
    let output = match rx.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(done) => done.map_err(|_| denied())?,
        Err(_) => {
            let _ = Command::new("/bin/kill").arg(id.to_string()).status();
            return Err(AppError::new(ErrorCode::Timeout, "브라우저가 응답하지 않습니다."));
        }
    };
    if !written || !output.status.success() {
        return Err(denied());
    }
    String::from_utf8(output.stdout).map_err(|_| denied())
}
