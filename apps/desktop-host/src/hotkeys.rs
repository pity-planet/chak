//! Global hotkeys through the OS registration APIs (RegisterEventHotKey / RegisterHotKey).
//! Only the exact registered chord reaches the app; no other key is ever observed.
//!
//! Lock rule: the main thread must never lock `Hotkeys::rows`, because registration waits for the main thread.

use crate::app::App;
use ol_core::{AppError, AppResult, ErrorCode, ModuleId};
use serde::Serialize;
use serde_json::json;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

struct ActionDef {
    id: &'static str,
    label: &'static str,
    default: &'static str,
    command: &'static str,
    /// JSON object passed to the command.
    args: &'static str,
    /// Registered only while this module is on.
    module: ModuleId,
}

const fn window_action(
    id: &'static str,
    label: &'static str,
    default: &'static str,
    command: &'static str,
    args: &'static str,
) -> ActionDef {
    ActionDef { id, label, default, command, args, module: ModuleId::Window }
}

const fn system_action(
    id: &'static str,
    label: &'static str,
    default: &'static str,
    command: &'static str,
    args: &'static str,
) -> ActionDef {
    ActionDef { id, label, default, command, args, module: ModuleId::System }
}

const ACTIONS: &[ActionDef] = &[
    system_action("palette", "검색 열기", "Control+Shift+Space", "palette.toggle", "{}"),
    ActionDef {
        id: "drop",
        label: "파일 변환 열기",
        default: "Alt+Shift+F",
        command: "drop.toggle",
        args: "{}",
        module: ModuleId::File,
    },
    ActionDef {
        id: "shot",
        label: "스크린샷",
        default: "Alt+Shift+S",
        command: "shot.start",
        args: r#"{"mode":"area"}"#,
        module: ModuleId::Shot,
    },
    ActionDef {
        id: "shot_screen",
        label: "전체 화면 스크린샷",
        default: "",
        command: "shot.start",
        args: r#"{"mode":"screen"}"#,
        module: ModuleId::Shot,
    },
    ActionDef {
        id: "ambient",
        label: "음악 배경화면 켜기/끄기",
        default: "Alt+Shift+M",
        command: "ambient.toggle",
        args: "{}",
        module: ModuleId::Media,
    },
    system_action("dial", "다이얼 열기", "Alt+Shift+K", "quick.toggle", r#"{"page":"dial"}"#),
    system_action("help", "선택한 것으로 할 일 또는 검색 열기", "F1", "ring.help", "{}"),
    system_action("ring_open", "링 메뉴 열기/닫기", "Alt+Shift+W", "ring.open", "{}"),
    #[cfg(windows)]
    system_action("iphone", "아이폰 열기", "Alt+Shift+I", "iphone.open", "{}"),
    system_action("settings", "설정 열기", "Alt+Shift+Comma", "surface.show", "{}"),
    window_action("now", "음악·타이머 열기/닫기", "", "slide.toggle", r#"{"page":"now"}"#),
    ActionDef {
        id: "pomodoro",
        label: "뽀모도로 시작/멈춤",
        default: "",
        command: "pomodoro.control",
        args: r#"{"action":"toggle"}"#,
        module: ModuleId::Focus,
    },
    window_action("today_open", "오늘 열기/닫기", "Alt+Shift+T", "slide.toggle", r#"{"page":"today"}"#),
    window_action("toggle_slide", "옆 패널 열기/닫기", "Alt+Shift+P", "slide.toggle", r#"{"page":"windows"}"#),
    window_action("toggle_dock", "모든 앱 보기", "Alt+Shift+D", "slide.toggle", r#"{"page":"dock"}"#),
    window_action("over_toggle", "Slide Over 보기/가리기", "Alt+Shift+O", "over.toggle", "{}"),
    window_action("over_attach", "현재 앱을 Slide Over로 열기", "Alt+Shift+A", "over.attach", "{}"),
    window_action("over_next", "다음 Slide Over 앱", "Alt+Shift+N", "over.next", "{}"),
    window_action(
        "snap_left",
        "현재 창을 왼쪽 절반으로",
        "Alt+Shift+ArrowLeft",
        "window.snap",
        r#"{"preset":"left_half"}"#,
    ),
    window_action(
        "snap_right",
        "현재 창을 오른쪽 절반으로",
        "Alt+Shift+ArrowRight",
        "window.snap",
        r#"{"preset":"right_half"}"#,
    ),
    window_action("window_restore", "현재 창을 원래 위치로", "Alt+Shift+R", "window.restore", "{}"),
    window_action(
        "snap_max",
        "현재 창을 화면에 가득 채우기",
        "Alt+Shift+ArrowUp",
        "window.snap",
        r#"{"preset":"maximize"}"#,
    ),
    window_action("snap_center", "현재 창을 가운데로", "Alt+Shift+ArrowDown", "window.snap", r#"{"preset":"center"}"#),
    // Without a chord until the user gives them one, so nothing of other apps is taken.
    window_action("snap_top", "현재 창을 위쪽 절반으로", "", "window.snap", r#"{"preset":"top_half"}"#),
    window_action("snap_bottom", "현재 창을 아래쪽 절반으로", "", "window.snap", r#"{"preset":"bottom_half"}"#),
    window_action("snap_tl", "현재 창을 왼쪽 위 1/4로", "", "window.snap", r#"{"preset":"top_left"}"#),
    window_action("snap_tr", "현재 창을 오른쪽 위 1/4로", "", "window.snap", r#"{"preset":"top_right"}"#),
    window_action("snap_bl", "현재 창을 왼쪽 아래 1/4로", "", "window.snap", r#"{"preset":"bottom_left"}"#),
    window_action("snap_br", "현재 창을 오른쪽 아래 1/4로", "", "window.snap", r#"{"preset":"bottom_right"}"#),
    window_action("snap_l3", "현재 창을 왼쪽 1/3로", "", "window.snap", r#"{"preset":"left_third"}"#),
    window_action("snap_c3", "현재 창을 가운데 1/3로", "", "window.snap", r#"{"preset":"center_third"}"#),
    window_action("snap_r3", "현재 창을 오른쪽 1/3로", "", "window.snap", r#"{"preset":"right_third"}"#),
    window_action("snap_l23", "현재 창을 왼쪽 2/3로", "", "window.snap", r#"{"preset":"left_two_thirds"}"#),
    window_action("snap_r23", "현재 창을 오른쪽 2/3로", "", "window.snap", r#"{"preset":"right_two_thirds"}"#),
    window_action("next_display", "현재 창을 다음 화면으로", "", "window.next_display", "{}"),
    window_action("minimize", "현재 창 최소화", "", "window.minimize", r#"{"minimized":true}"#),
    window_action("desktop_previous", "이전 데스크톱으로 전환", "", "desktop.step", r#"{"direction":"previous"}"#),
    window_action("desktop_next", "다음 데스크톱으로 전환", "", "desktop.step", r#"{"direction":"next"}"#),
    window_action("release_all", "Slide Over 앱을 모두 원래 위치로", "", "window.release_all_slots", "{}"),
    window_action("pin", "옆 패널 고정/고정 해제", "", "slide.pin", "{}"),
    system_action("slider", "음량·밝기 슬라이더 열기", "", "quick.toggle", r#"{"page":"slider"}"#),
    // The Mac gives us its own keys for that.
    #[cfg(windows)]
    system_action("brighter", "화면 밝게", "", "brightness.step", r#"{"up":true}"#),
    #[cfg(windows)]
    system_action("darker", "화면 어둡게", "", "brightness.step", r#"{"up":false}"#),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    action: &'static str,
    label: &'static str,
    accelerator: Option<String>,
    default_accelerator: &'static str,
    active: bool,
    reason: Option<String>,
}

#[derive(Default)]
pub struct Hotkeys {
    rows: Mutex<Vec<Row>>,
}

pub fn parse(accelerator: &str) -> AppResult<Shortcut> {
    let s = Shortcut::from_str(accelerator)
        .map_err(|_| AppError::invalid("사용할 수 없는 단축키입니다. 다른 키를 누르세요."))?;
    // The keys of the top row write nothing, so they may stand alone.
    let code = s.key.to_string();
    let top = code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if !top && !s.mods.intersects(Modifiers::ALT | Modifiers::CONTROL | Modifiers::SUPER) {
        return Err(AppError::invalid(
            "Option(Alt), Control, Command(Win) 중 하나와 함께 누르세요. F1~F12는 혼자 눌러도 됩니다.",
        ));
    }
    Ok(s)
}

fn register(app: &AppHandle, shortcut: Shortcut, def: &'static ActionDef) -> AppResult<()> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                let id = format!("hotkey-{}", NEXT.fetch_add(1, Ordering::Relaxed));
                // Window work waits on other apps, so it must not run in the main thread's key handler.
                let app = app.clone();
                std::thread::spawn(move || {
                    let args = serde_json::from_str(def.args).unwrap_or_else(|_| json!({}));
                    let r = crate::commands::run(&app, &id, "hotkey", def.command, args);
                    // A key that does nothing and says nothing looks broken.
                    if let Err(e) = r.result {
                        crate::alarm::trouble(&app, def.label, &e.message);
                    }
                });
            }
        })
        .map_err(|_| {
            AppError::new(ErrorCode::Conflict, "다른 앱이나 시스템이 사용 중인 단축키입니다. 다른 키를 누르세요.")
        })
}

fn module_off(def: &ActionDef) -> String {
    format!("{} 기능이 꺼져 있습니다. 설정에서 켜세요.", def.module.label())
}

fn setting_key(action: &str) -> String {
    format!("hotkey.{action}")
}

impl Hotkeys {
    pub fn list(&self) -> Vec<Row> {
        self.rows.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Loads saved chords and registers them. A failure is kept as a visible reason, not an error.
    pub fn start(&self, app: &AppHandle, state: &App) -> AppResult<()> {
        let mut rows = Vec::new();
        for a in ACTIONS {
            let saved = state.store().setting(&setting_key(a.id))?;
            let accelerator = match saved.as_deref() {
                Some("") => None,
                Some(s) => Some(s.to_owned()),
                None => Some(a.default.to_owned()).filter(|d| !d.is_empty()),
            };
            rows.push(Row {
                action: a.id,
                label: a.label,
                accelerator,
                default_accelerator: a.default,
                active: false,
                reason: None,
            });
        }
        *self.rows.lock().unwrap_or_else(PoisonError::into_inner) = rows;
        self.resume(app, state);
        Ok(())
    }

    /// Makes the OS registrations match the current modules. Safe to call at any time.
    pub fn resume(&self, app: &AppHandle, state: &App) {
        #[cfg(all(feature = "selftest", target_os = "macos"))]
        if crate::selftest::hands_off() {
            return;
        }
        let mut rows = self.rows.lock().unwrap_or_else(PoisonError::into_inner);
        for row in rows.iter_mut() {
            let Some(def) = ACTIONS.iter().find(|a| a.id == row.action) else { continue };
            if !state.is_enabled(def.module) {
                if row.active {
                    if let Some(s) = row.accelerator.as_deref().and_then(|a| parse(a).ok()) {
                        let _ = app.global_shortcut().unregister(s);
                    }
                }
                row.active = false;
                row.reason = Some(module_off(def));
                continue;
            }
            if row.active {
                continue;
            }
            // A chord that could only answer that it does nothing is left to other apps.
            #[cfg(windows)]
            if let Some(reason) = ol_platform_windows::unavailable(def.command) {
                row.reason = Some(reason.into());
                continue;
            }
            let Some(acc) = &row.accelerator else {
                row.reason = Some("단축키가 없습니다.".into());
                continue;
            };
            let result = parse(acc).and_then(|s| register(app, s, def));
            row.active = result.is_ok();
            row.reason = result.err().map(|e| e.message);
        }
    }

    pub fn suspend(&self, app: &AppHandle) {
        let mut rows = self.rows.lock().unwrap_or_else(PoisonError::into_inner);
        for row in rows.iter_mut().filter(|r| r.active) {
            if let Some(s) = row.accelerator.as_deref().and_then(|a| parse(a).ok()) {
                let _ = app.global_shortcut().unregister(s);
            }
            row.active = false;
            row.reason = Some("모든 기능이 일시 정지되어 있습니다.".into());
        }
    }

    /// Registers the new chord before dropping the old one, so a refusal leaves the old one working.
    pub fn set(&self, app: &AppHandle, state: &App, action: &str, accelerator: Option<&str>) -> AppResult<()> {
        let def = ACTIONS
            .iter()
            .find(|a| a.id == action)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "단축키를 지정할 수 없는 기능입니다."))?;
        let mut rows = self.rows.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = accelerator.map(parse).transpose()?;
        if let Some(w) = wanted {
            let taken = rows.iter().any(|r| {
                r.action != action && r.accelerator.as_deref().and_then(|a| parse(a).ok()).is_some_and(|s| s == w)
            });
            if taken {
                return Err(AppError::new(ErrorCode::Conflict, "이 앱의 다른 기능에서 사용 중인 단축키입니다."));
            }
        }
        let row = rows
            .iter_mut()
            .find(|r| r.action == action)
            .ok_or_else(|| AppError::internal("아직 단축키를 바꿀 수 없습니다. 잠시 뒤 다시 시도하세요."))?;
        let old = row.accelerator.as_deref().and_then(|a| parse(a).ok()).filter(|_| row.active);
        if wanted.is_some() && row.accelerator.as_deref().and_then(|a| parse(a).ok()) == wanted {
            return Ok(());
        }
        let on = state.is_enabled(def.module);
        if let Some(w) = wanted.filter(|_| on) {
            register(app, w, def)?;
        }
        if let Err(e) = state.store().set_setting(&setting_key(action), accelerator.unwrap_or("")) {
            if let Some(w) = wanted {
                let _ = app.global_shortcut().unregister(w);
            }
            return Err(e);
        }
        if let Some(o) = old {
            let _ = app.global_shortcut().unregister(o);
        }
        row.accelerator = accelerator.map(str::to_owned);
        row.active = on && wanted.is_some();
        row.reason = match wanted {
            None => Some("단축키가 없습니다.".into()),
            Some(_) => (!on).then(|| module_off(def)),
        };
        Ok(())
    }
}

/// Called while the app exits; safe on the main thread because it does not touch `rows`.
pub fn release_all(app: &AppHandle) {
    if app.try_state::<Hotkeys>().is_some() {
        let _ = app.global_shortcut().unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_parse_and_bare_keys_are_refused() {
        for a in ACTIONS {
            assert!(a.default.is_empty() || parse(a.default).is_ok());
            assert!(serde_json::from_str::<serde_json::Value>(a.args).unwrap().is_object());
            let clash = |b: &&ActionDef| (b.default == a.default && !a.default.is_empty()) || b.id == a.id;
            assert_eq!(ACTIONS.iter().filter(clash).count(), 1);
        }
        assert!(parse("F1").is_ok() && parse("Shift+F12").is_ok());
        for bad in ["Backspace", "F", "Shift+A", "", "Alt+Nope", "Alt"] {
            assert_eq!(parse(bad).unwrap_err().code, ErrorCode::InvalidInput, "{bad}");
        }
    }
}
