//! Only the settings window can request installation. Keep the checked release here.
use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, Router};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

static OFFER: Mutex<Option<Update>> = Mutex::new(None);
const DAY: u64 = 86400;

fn enabled(a: &App) -> bool {
    !a.demo && !a.perf
}

fn automatic(a: &App) -> bool {
    enabled(a) && !a.is_paused() && a.store().setting("autoUpdate").is_ok_and(|v| v.as_deref() != Some("0"))
}

fn due(now: u64, last: u64) -> bool {
    now < last || now - last >= DAY
}

fn release_url(version: &str) -> String {
    format!("https://github.com/pity-planet/chak/releases/download/v{version}-windows.1/Chak-{version}-setup.exe")
}

// Router handlers can run inside Tauri's async runtime. Never nest block_on on that thread.
fn worker<T: Send>(task: impl FnOnce() -> AppResult<T> + Send) -> AppResult<T> {
    std::thread::scope(|scope| scope.spawn(task).join())
        .map_err(|_| AppError::invalid("업데이트 작업을 마치지 못했습니다."))?
}

fn check(h: &AppHandle) -> AppResult<Option<Update>> {
    let updater = h
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| AppError::invalid("업데이트 설정을 확인할 수 없습니다."))?;
    let mut update = tauri::async_runtime::block_on(updater.check()).map_err(|_| {
        AppError::invalid("업데이트 정보를 가져오지 못했습니다. 인터넷 연결을 확인한 뒤 다시 시도하세요.")
    })?;
    if let Some(u) = &mut update {
        u.timeout = Some(Duration::from_secs(600));
        if u.download_url.as_str() != release_url(&u.version) {
            return Err(AppError::invalid("공식 설치 파일 주소를 확인할 수 없습니다."));
        }
    }
    Ok(update)
}

pub fn watch(h: &AppHandle) {
    let h = h.clone();
    std::thread::spawn(move || {
        let a = h.state::<Arc<App>>();
        loop {
            std::thread::sleep(Duration::from_secs(60));
            if !automatic(&a) {
                continue;
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            {
                let store = a.store();
                let last = store.setting("update.last").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
                if !due(now, last) || store.set_setting("update.last", &now.to_string()).is_err() {
                    continue;
                }
            }
            let Ok(Some(u)) = check(&h) else { continue };
            if !automatic(&a) {
                continue;
            }
            {
                let store = a.store();
                if store.setting("update.notified").ok().flatten().as_ref() == Some(&u.version)
                    || store.set_setting("update.notified", &u.version).is_err()
                {
                    continue;
                }
            }
            alarm::say(
                &h,
                Note {
                    about: About::Trouble,
                    title: format!("Chak {} 업데이트가 있습니다.", u.version),
                    text: "설정 › 일반에서 바뀐 점을 확인하고 업데이트하세요.".into(),
                    buttons: Vec::new(),
                    hold: Some(9.0),
                    page: "general",
                    open: None,
                },
            );
        }
    });
}

fn install(h: &AppHandle, u: &Update) -> AppResult<()> {
    let a = h.state::<Arc<App>>();
    let progress = |message: String| a.bus.publish("update.progress", None, json!(message));
    let shares = h.state::<Arc<crate::share::Shares>>();
    let busy = || AppError::invalid("파일을 주고받는 중입니다. 전송이 끝난 뒤 다시 업데이트하세요.");
    if shares.transferring() || ol_drop::TRANSFERS.try_write().is_err() {
        return Err(busy());
    }
    let mut received = 0u64;
    let mut last = None;
    progress("설치 파일을 받고 있습니다.".into());
    let bytes = tauri::async_runtime::block_on(u.download(
        |n, total| {
            received += n as u64;
            let step = total.filter(|t| *t > 0).map_or(received >> 20, |t| received * 100 / t);
            if last != Some(step) {
                last = Some(step);
                progress(if total.unwrap_or(0) > 0 {
                    format!("받는 중 {step}%")
                } else {
                    format!("받는 중 {step} MB")
                });
            }
        },
        || {
            progress("서명을 확인하고 있습니다.".into());
        },
    ))
    .map_err(|e| {
        use tauri_plugin_updater::Error::*;
        match e {
            Minisign(_) | Base64(_) | SignatureUtf8(_) | SignedVersionMismatch { .. } | MissingSignedVersion => {
                AppError::invalid("설치 파일의 서명이 맞지 않아 업데이트를 중단했습니다.")
            }
            _ => AppError::invalid("설치 파일을 받지 못했습니다. 인터넷 연결을 확인하세요."),
        }
    })?;
    // download() verified the signature. Keep the file locked against replacement through UAC.
    let disk = |_| AppError::invalid("설치 파일을 저장하지 못했습니다. 디스크 공간을 확인하세요.");
    let dir = tempfile::tempdir().map_err(disk)?;
    let path = dir.path().join("Chak-setup.exe");
    std::fs::File::create_new(&path).and_then(|mut f| f.write_all(&bytes)).map_err(disk)?;
    let mut file = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).map_err(disk)?;
    drop(bytes);
    let mut saved = Vec::new();
    file.read_to_end(&mut saved).map_err(disk)?;
    if u.verify(&saved).is_err() {
        return Err(AppError::invalid("저장한 설치 파일이 바뀌어 중단했습니다."));
    }
    drop(saved);
    // Recheck under the admission locks, since transfers can start during the download.
    let drop_guard = ol_drop::TRANSFERS.try_write().map_err(|_| busy())?;
    let admission = ol_share::link::ADMISSION.try_write().map_err(|_| busy())?;
    if shares.transferring() {
        return Err(busy());
    }
    let radio = crate::airdrop::RADIO
        .try_write()
        .map_err(|_| AppError::invalid("에어드롭 준비가 끝난 뒤 다시 업데이트하세요."))?;
    progress("Wi-Fi 연결을 확인하고 있습니다.".into());
    crate::airdrop::restore_for_update()?;
    progress("관리자 확인을 허용하면 설치 후 Chak이 다시 열립니다.".into());
    // The plugin's install() calls its exit hook BEFORE elevation, even on cancellation.
    ol_platform_windows::launch_update(&path)?;
    // Keep admission closed until RunEvent::Exit finishes the ordinary shutdown.
    std::mem::forget((drop_guard, admission, radio));
    h.exit(0);
    Ok(())
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("update.check"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if !enabled(&h.state::<Arc<App>>()) {
            return Err(AppError::invalid("데모에서는 업데이트할 수 없습니다."));
        }
        let mut offer = OFFER.try_lock().map_err(|_| AppError::invalid("이미 업데이트를 확인 중입니다."))?;
        *offer = None;
        *offer = worker(|| check(&h))?;
        Ok(json!({"current": h.package_info().version.to_string(), "version": offer.as_ref().map(|u| &u.version),
            "notes": offer.as_ref().and_then(|u| u.body.as_ref())}))
    });
    let h = handle.clone();
    r.register(write("update.install"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if !enabled(&h.state::<Arc<App>>()) {
            return Err(AppError::invalid("데모에서는 업데이트할 수 없습니다."));
        }
        let offer = OFFER.try_lock().map_err(|_| AppError::invalid("업데이트가 진행 중입니다."))?;
        let update = offer.as_ref().ok_or_else(|| AppError::invalid("업데이트를 먼저 확인하세요."))?;
        worker(|| install(&h, update))?;
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_update_policy() {
        let config: Value = serde_json::from_str(include_str!("../tauri.windows.conf.json")).unwrap();
        let policy = &config["plugins"]["updater"];
        assert_eq!(policy["requireSignedVersion"], true);
        assert_eq!(policy["windows"]["installMode"], "passive");
        assert_eq!(
            policy["endpoints"],
            json!(["https://raw.githubusercontent.com/pity-planet/chak/windows/scripts/update-windows.json"])
        );
        assert!(config["bundle"].get("createUpdaterArtifacts").is_none());
    }

    #[test]
    fn air_transfer_defers_the_installer() {
        let transfer = ol_drop::TRANSFERS.read().unwrap();
        assert!(ol_drop::TRANSFERS.try_write().is_err());
        drop(transfer);
        let _install = ol_drop::TRANSFERS.try_write().unwrap();
        assert!(ol_drop::TRANSFERS.try_read().is_err());
    }

    #[test]
    fn ignores_addresses_and_versions_from_the_page() {
        assert!(parse_args::<NoArgs>(json!({"url": "https://example.org"})).is_err());
        assert!(parse_args::<NoArgs>(json!({"version": "2.0.0"})).is_err());
        assert!(parse_args::<NoArgs>(json!({})).is_ok());
    }

    #[test]
    fn only_the_windows_release_asset() {
        assert_eq!(
            release_url("1.2.3"),
            "https://github.com/pity-planet/chak/releases/download/v1.2.3-windows.1/Chak-1.2.3-setup.exe"
        );
    }

    #[test]
    fn once_per_day_even_across_restarts() {
        assert!(!due(DAY * 2 - 1, DAY));
        assert!(due(DAY * 2, DAY));
        assert!(due(DAY, DAY * 2));
    }
}
