//! Commands of the window module. All are refused while the module is off.

use crate::app::App;
use crate::commands::{read, write, NoArgs, ANYWHERE, UI_AND_HOTKEY, UI_AND_REMOTE};
use crate::slide::{self, Mode, Slide};
use base64::Engine;
use ol_core::window::{Edge, Preset};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ModuleId, Router};
use ol_window::{FoldMode, WindowService};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub const DOCK_KEY: &str = "dock.favorites";
const DOCK_LIMIT: usize = 24;
pub const PAGES: &[&str] = &["windows", "dock", "layouts", "today", "progress", "games", "recall"];

fn on(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::Window), allowed_when_paused: false, ..spec }
}
fn hot(name: &'static str) -> CommandSpec {
    CommandSpec { sources: UI_AND_HOTKEY, ..on(write(name)) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotId {
    slot: u32,
}

/// Settings of the panel that only macOS can carry out, by the names the page has for them.
const MAC_ONLY: [&str; 6] = ["overFullscreen", "cornerDial", "edgeCalls", "allDisplays", "keyDisplay", "dragSnap"];

/// Elsewhere they are refused before anything is stored, so that no setting only looks as if it did something.
fn can_be_set(args: &Value, mac: bool) -> AppResult<()> {
    if !mac && MAC_ONLY.iter().any(|name| args.get(name).is_some_and(|v| !v.is_null())) {
        return Err(AppError::unsupported("이 설정은 macOS에서만 사용할 수 있습니다."));
    }
    Ok(())
}

/// Windows an interrupted run left behind can only be put back once their app shows them again.
pub fn front_changed(app: &AppHandle) {
    if let Some(s) = app.try_state::<WindowService>().filter(|s| s.is_waiting()) {
        let _ = s.recover();
    }
}

/// Puts borrowed windows back and removes every surface of the module. Used by quit, pause and module off.
pub fn stop(app: &AppHandle) {
    let _ = app.state::<Arc<App>>().platform.preview(None);
    slide::stop(app);
    #[cfg(any(windows, target_os = "macos"))]
    crate::over::release_all(app);
    if let Some(s) = app.try_state::<WindowService>() {
        s.release_all();
    }
}

pub fn register(r: &mut Router, handle: &AppHandle, app: &Arc<App>) {
    /// Registers a handler that gets the window service and its parsed arguments.
    macro_rules! service {
        ($spec:expr, $args:ty, |$s:ident, $a:pat_param| $body:expr) => {{
            let h = handle.clone();
            r.register($spec, move |_, args| {
                let $a = parse_args::<$args>(args)?;
                let $s = h.state::<WindowService>();
                Ok(json!($body))
            });
        }};
    }

    let a = app.clone();
    r.register(on(read("window.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(a.platform.list_windows()?))
    });
    let a = app.clone();
    r.register(on(read("window.foreground")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(a.platform.foreground_window()?))
    });
    let a = app.clone();
    r.register(on(write("window.activate")), move |_, args| {
        a.platform.activate_window(&parse_args::<Id>(args)?.id)?;
        Ok(Value::Null)
    });
    let a = app.clone();
    r.register(hot("window.minimize"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// `None` is the window in front.
            id: Option<String>,
            minimized: bool,
        }
        let Args { id, minimized } = parse_args(args)?;
        let front = || a.platform.foreground_window().ok().flatten().map(|w| w.id);
        let id = id
            .or_else(front)
            .ok_or_else(|| AppError::new(ol_core::ErrorCode::NotFound, "현재 열려 있는 창이 없습니다."))?;
        a.platform.set_minimized(&id, minimized)?;
        Ok(json!(a.platform.window(&id)?))
    });
    let a = app.clone();
    r.register(on(write("window.close")), move |_, args| {
        a.platform.close_window(&parse_args::<Id>(args)?.id)?;
        Ok(Value::Null)
    });

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Snap {
        id: Option<String>,
        preset: Preset,
    }
    let h = handle.clone();
    r.register(CommandSpec { sources: ANYWHERE, ..hot("window.snap") }, move |_, args| {
        let Snap { id, preset } = parse_args(args)?;
        let s = h.state::<WindowService>();
        // A window in full screen has no size of its own: it steps out of that first, which takes about a second.
        #[cfg(target_os = "macos")]
        let id = match s.resolve(id.as_deref())? {
            w if w.fullscreen => Some(crate::over::leave_full(&h, &w)?.id),
            _ => id,
        };
        Ok(json!(s.snap(id.as_deref(), preset)?))
    });
    service!(CommandSpec { sources: ANYWHERE, ..hot("window.restore") }, Target, |s, Target { id }| s
        .restore(id.as_deref())?);
    service!(hot("window.next_display"), Target, |s, Target { id }| s.move_to_next_display(id.as_deref())?);

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Register {
        id: Option<String>,
        edge: Edge,
        width: f64,
        fold: FoldMode,
    }
    service!(on(write("window.register_edge_slot")), Register, |s, Register { id, edge, width, fold }| s
        .register_slot(id.as_deref(), edge, width, fold)?);
    service!(on(write("window.recall_slot")), SlotId, |s, SlotId { slot }| s.recall_slot(slot)?);
    service!(on(write("window.fold_slot")), SlotId, |s, SlotId { slot }| s.fold_slot(slot)?);
    service!(hot("window.toggle_slot"), NoArgs, |s, NoArgs {}| s.toggle_slot()?);
    let h = handle.clone();
    r.register(hot("window.release_all_slots"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        // Slide Over first: it knows what is hidden or waits past the edge.
        #[cfg(any(windows, target_os = "macos"))]
        crate::over::release_all(&h);
        Ok(json!(h.state::<WindowService>().release_all()))
    });
    service!(on(write("window.release_slot")), SlotId, |s, SlotId { slot }| s.release_slot(slot)?);
    service!(on(read("window.slots")), NoArgs, |s, NoArgs {}| json!({
        "slots": s.slots(),
        "pendingRecovery": s.pending_recovery()?.len(),
    }));
    service!(on(write("window.recover")), NoArgs, |s, NoArgs {}| s.recover()?);

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Save {
        name: String,
    }
    service!(on(read("layout.list")), NoArgs, |s, NoArgs {}| s.layouts()?);
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RestoreLayout {
        id: String,
        /// Also opens apps of the layout that are not running.
        #[serde(default)]
        launch: bool,
    }
    service!(on(write("layout.restore")), RestoreLayout, |s, RestoreLayout { id, launch }| s
        .restore_layout(&id, launch)?);
    service!(on(write("layout.delete")), Id, |s, Id { id }| s.delete_layout(&id)?);
    let h = handle.clone();
    r.register(on(write("layout.save")), move |ctx, args| {
        let id = format!("layout-{}", ctx.request_id);
        Ok(json!(h.state::<WindowService>().save_layout(&id, &parse_args::<Save>(args)?.name)?))
    });

    let a = app.clone();
    r.register(on(read("apps.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(a.platform.list_apps()?))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(CommandSpec { sources: UI_AND_REMOTE, ..on(write("apps.launch")) }, move |_, args| {
        let id = parse_args::<Id>(args)?.id;
        if crate::focus::asks_first(&h, &id) {
            return Ok(json!({ "asked": true }));
        }
        a.platform.launch_app(&id)?;
        crate::system_commands::remember_app(&a, &id)?;
        Ok(Value::Null)
    });
    let a = app.clone();
    r.register(on(read("apps.icon")), move |_, args| {
        let png = a.platform.app_icon(&parse_args::<Id>(args)?.id, 64)?;
        Ok(json!(base64::engine::general_purpose::STANDARD.encode(png)))
    });
    let a = app.clone();
    r.register(on(read("dock.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let saved = a.store().setting(DOCK_KEY)?;
        Ok(json!(saved.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default()))
    });
    let a = app.clone();
    r.register(on(write("dock.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<String>,
        }
        let ids = parse_args::<Args>(args)?.ids;
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        if ids.len() > DOCK_LIMIT || unique.len() != ids.len() || ids.iter().any(|i| i.is_empty() || i.len() > 255) {
            return Err(AppError::invalid("즐겨찾기에는 앱을 24개까지 추가할 수 있습니다."));
        }
        a.store().set_setting(DOCK_KEY, &json!(ids).to_string())?;
        a.bus.publish("dock.changed", None, json!(ids));
        Ok(json!(ids))
    });

    let (h, a) = (handle.clone(), app.clone());
    r.register(on(read("window.preview")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: Option<String>,
            preset: Option<Preset>,
        }
        let Args { id, preset } = parse_args(args)?;
        let rect = preset.map(|p| h.state::<WindowService>().target(id.as_deref(), p)).transpose()?;
        a.platform.preview(rect)?;
        // Where it would really stand, inside the work area of its screen.
        Ok(json!(rect))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(CommandSpec { sources: ANYWHERE, ..hot("desktop.step") }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Direction {
            Previous,
            Next,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            direction: Direction,
        }
        let forward = matches!(parse_args::<Args>(args)?.direction, Direction::Next);
        if !h.state::<Slide>().prefs().desktop_keys {
            return Err(AppError::new(
                ol_core::ErrorCode::PermissionDenied,
                "설정의 ‘창과 Slide Over’에서 ‘데스크톱 전환’을 먼저 켜세요.",
            ));
        }
        a.platform.step_desktop(forward)?;
        Ok(Value::Null)
    });

    let h = handle.clone();
    r.register(on(read("window.here")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let screens = h.state::<Arc<App>>().platform.list_displays()?.len();
        Ok(json!({ "displayId": slide::display_in_use(&h)?.id, "screens": screens }))
    });
    let h = handle.clone();
    r.register(on(read("slide.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let slide = h.state::<Slide>();
        let mut all = json!(slide.prefs());
        all["slider"] = slide.slider();
        Ok(all)
    });
    let h = handle.clone();
    // Works on a slider that is out, whichever module brought it.
    r.register(CommandSpec { allowed_when_paused: false, ..write("quick.switch") }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            target: slide::Subject,
        }
        slide::switch(&h, parse_args::<Args>(args)?.target, true)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(hot("slide.toggle"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            page: Option<String>,
        }
        let page = parse_args::<Args>(args)?.page;
        if page.as_deref().is_some_and(|p| p != "now" && !PAGES.contains(&p)) {
            return Err(AppError::invalid("열 수 없는 화면입니다."));
        }
        let show = slide::toggle(&h, page.as_deref())?;
        Ok(json!({ "visible": show }))
    });
    let h = handle.clone();
    r.register(hot("slide.pin"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Slide>().change(&h, |p| p.pinned = !p.pinned)?))
    });
    let h = handle.clone();
    r.register(on(write("slide.hide")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        slide::hide(&h)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("slide.drag")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if h.state::<Slide>().prefs().mode == Mode::Floating {
            slide::drag(&h)?;
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("slide.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            edge: Option<Edge>,
            width: Option<f64>,
            mode: Option<Mode>,
            pinned: Option<bool>,
            edge_trigger: Option<bool>,
            over_fullscreen: Option<bool>,
            desktop_keys: Option<bool>,
            corner_dial: Option<bool>,
            edge_opens_slider: Option<bool>,
            read_selection: Option<bool>,
            darkest: Option<f64>,
            dial_reverse: Option<bool>,
            dial_step: Option<f64>,
            dial_look: Option<slide::DialLook>,
            dial_holds: Option<Vec<slide::DialJob>>,
            key_display: Option<bool>,
            monitor: Option<slide::Monitor>,
            drag_snap: Option<bool>,
            edge_calls: Option<slide::Calls>,
            over_leaves: Option<bool>,
            all_displays: Option<bool>,
        }
        #[cfg(windows)]
        let can_be_set = |args: &Value, mac| {
            let mut other = args.clone();
            if let Some(map) = other.as_object_mut() {
                map.remove("edgeCalls");
            }
            can_be_set(&other, mac)
        };
        can_be_set(&args, cfg!(target_os = "macos"))?;
        let a: Args = parse_args(args)?;
        if a.width.is_some_and(|w| !(slide::WIDTH.0..=slide::WIDTH.1).contains(&w)) {
            return Err(AppError::invalid("패널 너비는 320~640 사이로 정하세요."));
        }
        let prefs = h.state::<Slide>().change(&h, |p| {
            p.edge = a.edge.unwrap_or(p.edge);
            p.width = a.width.unwrap_or(p.width);
            p.mode = a.mode.unwrap_or(p.mode);
            p.pinned = a.pinned.unwrap_or(p.pinned);
            p.edge_trigger = a.edge_trigger.unwrap_or(p.edge_trigger);
            p.over_fullscreen = a.over_fullscreen.unwrap_or(p.over_fullscreen);
            p.desktop_keys = a.desktop_keys.unwrap_or(p.desktop_keys);
            p.corner_dial = a.corner_dial.unwrap_or(p.corner_dial);
            p.edge_opens_slider = a.edge_opens_slider.unwrap_or(p.edge_opens_slider);
            p.read_selection = a.read_selection.unwrap_or(p.read_selection);
            p.darkest = a.darkest.unwrap_or(p.darkest);
            p.dial_reverse = a.dial_reverse.unwrap_or(p.dial_reverse);
            p.dial_step = a.dial_step.unwrap_or(p.dial_step);
            p.dial_look = a.dial_look.unwrap_or(p.dial_look);
            if let Some(h) = a.dial_holds {
                p.dial_holds = h;
            }
            p.key_display = a.key_display.unwrap_or(p.key_display);
            p.monitor = a.monitor.unwrap_or(p.monitor);
            p.drag_snap = a.drag_snap.unwrap_or(p.drag_snap);
            p.edge_calls = a.edge_calls.unwrap_or(p.edge_calls);
            p.over_leaves = a.over_leaves.unwrap_or(p.over_leaves);
            p.all_displays = a.all_displays.unwrap_or(p.all_displays);
        })?;
        slide::refresh(&h)?;
        #[cfg(target_os = "macos")]
        crate::media_keys::refresh(&h)?;
        Ok(json!(prefs))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ol_core::ErrorCode;

    #[test]
    fn what_only_macos_can_do_is_refused_elsewhere() {
        let known = json!(slide::Prefs::default());
        for name in MAC_ONLY {
            assert!(!known[name].is_null(), "{name} is a setting of the panel");
            for on in [true, false] {
                let args = json!({ "edgeTrigger": true, name: on });
                assert_eq!(can_be_set(&args, false).unwrap_err().code, ErrorCode::Unsupported);
                assert!(can_be_set(&args, true).is_ok());
            }
        }
        let rest = json!({ "edge": "left", "edgeTrigger": true, "edgeOpensSlider": true, "cornerDial": null });
        assert!(can_be_set(&rest, false).is_ok());
    }
}
