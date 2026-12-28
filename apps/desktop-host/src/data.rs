//! Taking everything along, and leaving nothing behind.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, vault::SecretVault, AppError, AppResult, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

/// Set once the user has asked for it; the files go when the app has let go of them.
static ERASE: AtomicBool = AtomicBool::new(false);
/// Beginnings of the names of files this app writes into its own folder. Nothing else there is touched.
const OURS: &[&str] =
    &["operating-layer.db", "backup-v", "damaged-", "agent.sock", "dock-keeper", "claude-settings.json", "file-names"];

pub fn folder(app: &AppHandle, state: &App) -> AppResult<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|_| AppError::internal("데이터 폴더를 찾지 못했습니다."))?;
    Ok(if state.perf {
        dir.join("perf")
    } else if state.demo {
        dir.join("demo")
    } else {
        dir
    })
}

fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let link = e.path().symlink_metadata().map_or(true, |m| m.is_symlink() || m.is_dir());
        if !link && OURS.iter().any(|o| name.starts_with(o)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    // Only goes when nothing else is in it.
    let _ = std::fs::remove_dir(dir);
}

/// Last thing before the process ends.
pub fn finish(app: &AppHandle) {
    if !ERASE.load(Ordering::SeqCst) {
        return;
    }
    let state = app.state::<Arc<App>>();
    state.store().close();
    let Ok(dir) = folder(app, &state) else { return };
    if !state.demo && !state.perf {
        sweep(&dir.join("demo"));
        sweep(&dir.join("perf"));
    }
    sweep(&dir);
}

#[cfg(target_os = "macos")]
pub fn vault() -> impl SecretVault {
    ol_platform_macos::KeychainVault::new("Operating Layer")
}
#[cfg(windows)]
pub fn vault() -> impl SecretVault {
    ol_platform_windows::CredentialVault::new("Operating Layer")
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn vault() -> impl SecretVault {
    ol_core::vault::MemoryVault::default()
}

pub fn register(r: &mut Router, handle: &AppHandle, app: &Arc<App>) {
    let a = app.clone();
    r.register(read("data.export"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new()
            .set_title("모든 데이터 내보내기")
            .set_file_name("Operating Layer 데이터.db")
            .save_file();
        let Some(path) = picked else { return Ok(json!({ "saved": false })) };
        export(&a, &path)?;
        Ok(json!({ "saved": true }))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(write("data.erase"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// Typed by the user.
            confirm: String,
        }
        if parse_args::<Args>(args)?.confirm.trim() != "삭제" {
            return Err(AppError::invalid("확인을 위해 “삭제”라고 입력하세요."));
        }
        // First what this app has left with others, since that needs it to be running.
        crate::progress::forget(&h)?;
        if !a.demo {
            let auto = h.autolaunch();
            if auto.is_enabled().unwrap_or(false) {
                auto.disable().map_err(|_| AppError::internal("로그인 시 자동으로 열기를 끄지 못했습니다."))?;
            }
            h.state::<std::sync::Arc<crate::feeds::Feeds>>().forget()?;
            for account in ["remote-host", "claude-api-key", crate::share::ACCOUNT] {
                vault().delete(account)?;
            }
        }
        crate::window_commands::stop(&h);
        ERASE.store(true, Ordering::SeqCst);
        h.exit(0);
        Ok(Value::Null)
    });
}

/// To a place that was chosen just now.
pub fn export(a: &App, path: &Path) -> AppResult<()> {
    let place = ol_file::output::Place::chosen(path);
    let copy = place.temp()?;
    a.store().copy_to(copy.path())?;
    place.take(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Nowhere;
    impl ol_core::PlatformAdapter for Nowhere {
        fn os_name(&self) -> &'static str {
            "test"
        }
        fn capabilities(&self) -> Vec<ol_core::CapabilityInfo> {
            Vec::new()
        }
    }

    #[test]
    fn an_export_is_whole_private_and_replaces_only_what_was_asked_about() {
        let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = ol_storage::Store::open(d.path()).unwrap();
        store.set_setting("theme", "light").unwrap();
        let app = App::new(store, Arc::new(Nowhere), false, false).unwrap();
        let path = out.path().join("데이터.db");
        export(&app, &path).unwrap();
        // The dialog has asked about the file that is there now.
        app.store().set_setting("theme", "dark").unwrap();
        export(&app, &path).unwrap();
        std::fs::copy(&path, out.path().join("operating-layer.db")).unwrap();
        assert_eq!(ol_storage::Store::open(out.path()).unwrap().setting("theme").unwrap().as_deref(), Some("dark"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions()) & 0o777, 0o600);
        let left = std::fs::read_dir(out.path()).unwrap().flatten();
        assert!(left.into_iter().all(|e| !e.file_name().to_string_lossy().starts_with(".operating-layer-")));
    }
}
