//! Windows uses the drawing page directly, without a separate floating card.
use super::{canvas, name, shots, size_of, Room, Shot, HOME};
use crate::{app::App, slide};
use ol_core::{AppError, AppResult, ErrorCode, ModuleId};
use ol_platform_windows::shot;
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager};

pub(super) fn copy(png: &[u8]) -> AppResult<()> {
    let bad = || AppError::invalid("스크린샷을 읽지 못했습니다.");
    let (w, h) = size_of(png).ok_or_else(bad)?;
    if u64::from(w) * u64::from(h) > 64_000_000 {
        return Err(bad());
    }
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).map_err(|_| bad())?;
    shot::copy(w, h, image.into_rgba8().into_raw())
}

pub(super) fn text(_: &Shot) -> AppResult<String> {
    Err(AppError::unsupported("글자 인식은 아직 Windows에서 사용할 수 없습니다."))
}

pub(super) fn folder(h: &AppHandle) -> AppResult<PathBuf> {
    let fail = || AppError::internal("스크린샷을 저장하지 못했습니다. 사진 폴더를 확인하세요.");
    let dir = h.path().picture_dir().map_err(|_| fail())?.join("Screenshots");
    std::fs::create_dir_all(&dir).map_err(|_| fail())?;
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
    let (png, scale) = shot::capture(whole, active)?;
    if !active() {
        return Ok(());
    }
    let fail = || AppError::internal("스크린샷을 저장하지 못했습니다.");
    let size = size_of(&png).ok_or_else(fail)?;
    let screen = slide::display_in_use(h)?.frame;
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
        let picture = Shot { id, room, file, drawn: false, done: Arc::default(), size, scale, screen };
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
