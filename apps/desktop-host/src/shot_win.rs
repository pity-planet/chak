//! Windows uses the drawing page directly, without a separate floating card.
use super::{canvas, name, shots, size_of, Room, Shot, HOME};
use crate::{app::App, slide};
use ol_core::{AppError, AppResult, ErrorCode, ModuleId};
use ol_platform_windows::shot;
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager};

pub(super) fn copy(png: &[u8]) -> AppResult<()> {
    ol_platform_windows::clipboard::set_picture(png)
        .ok_or_else(|| AppError::internal("스크린샷을 클립보드에 복사하지 못했습니다."))
}

pub(super) fn text(s: &Shot) -> AppResult<String> {
    let os = crate::file_commands::native();
    let text = os.letters(&os.decode_image(&s.file)?)?.trim().to_owned();
    if !text.is_empty() {
        crate::system_commands::copy(text.clone())?;
    }
    Ok(text)
}

pub(super) fn folder(h: &AppHandle) -> AppResult<PathBuf> {
    let fail = || AppError::internal("스크린샷을 저장하지 못했습니다. 사진 폴더를 확인하세요.");
    let dir = h.path().picture_dir().map_err(|_| fail())?.join("Screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("Screenshots 폴더를 만들지 못했습니다. ({e})")))?;
    Ok(dir)
}

pub(super) fn start(h: &AppHandle, whole: bool) -> AppResult<()> {
    let round = shots(h).held().round;
    let h = h.clone();
    std::thread::Builder::new()
        .spawn(move || {
            if let Err(e) = take(&h, whole, round) {
                if e.code != ErrorCode::Cancelled {
                    h.state::<Arc<App>>().bus.publish("shot.failed", None, json!({"message":e.message}));
                    crate::alarm::trouble(&h, "스크린샷", &e.message);
                }
            }
        })
        .map_err(|_| AppError::internal("스크린샷을 시작하지 못했습니다."))?;
    Ok(())
}

fn take(h: &AppHandle, whole: bool, round: u64) -> AppResult<()> {
    let app = h.state::<Arc<App>>();
    let shots = shots(h);
    let active = || {
        shots.held().round == round && !app.is_paused() && app.is_enabled(ModuleId::Shot) && !app.platform.is_locked()
    };
    if !active() {
        return Ok(());
    }
    if slide::is_visible(h) && !slide::shows(h, "shot") {
        slide::hide(h)?;
    }
    let (png, scale, screen) = shot::capture_on_display(whole, active)?;
    if !active() {
        return Ok(());
    }
    let fail = || AppError::internal("스크린샷을 저장하지 못했습니다.");
    let size = size_of(&png).ok_or_else(fail)?;
    let room = Room::new().map_err(|_| fail())?;
    *HOME.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = folder(h).ok();
    let file = room.path().join(name(&app));
    std::fs::write(&file, &png).map_err(|_| fail())?;
    let room = room.seal(&file).map_err(|_| fail())?;
    let id = {
        let mut held = shots.held();
        if held.round != round {
            return Ok(());
        }
        held.last += 1;
        let id = held.last;
        let mut picture = Shot { id, room, file, drawn: false, automatic: None, done: Arc::default(), size, scale, screen };
        if app.store().setting("shot_auto")?.as_deref() == Some("1") {
            picture.automatic = Some(super::save(h, &picture).map(drop).map_err(|e| e.message.to_string()));
        }
        canvas(&picture);
        held.page.push(picture);
        id
    };
    let copied = copy(&png);
    if !active() {
        return Ok(());
    }
    app.bus.publish("shot.changed", None, json!({"id":id}));
    slide::show(h, Some("shot"), true)?;
    copied
}
