//! Every action goes through one router, whatever its source.

use crate::app::{App, AppGate, BUILT_STAGE};
use crate::hotkeys::Hotkeys;
use crate::shell;
use ol_core::{
    parse_args, AppError, AppResult, CommandSpec, ErrorCode, Gate, LedgerEntry, ModuleId, Response, Router, Source,
};
use ol_storage::OpenOutcome;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

/// The pages of the settings window, in the order of its list: `settings/index.ts`.
pub const PAGES: &[&str] = &[
    "overview",
    "features",
    "permissions",
    "dock",
    "menubar",
    "taskbar",
    "panel",
    "windows",
    "music",
    "songs",
    "pad",
    "edges",
    "dial",
    "ring",
    "hotkeys",
    "keys",
    "share",
    "usage",
    "ai",
    "iphone",
    "remote",
    "today",
    "pomodoro",
    "search",
    "files",
    "shot",
    "recall",
    "storage",
    "atlas",
    "projects",
    "bureau",
    "flow",
    "operator",
    "look",
    "activity",
    "general",
];

/// Setting key and its allowed values; the first one is the default.
const SETTINGS: &[(&str, &[&str])] = &[
    #[cfg(windows)]
    ("autoUpdate", &["1", "0"]),
    ("theme", &["dark", "light", "system"]),
    ("motion", &["system", "reduced"]),
    ("contrast", &["system", "high"]),
    ("palette", &["neutral", "lcd", "amber", "blue", "pixel"]),
    ("textSize", &["normal", "large", "larger"]),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

const UI: &[Source] = &[Source::LocalUi];
pub const UI_AND_HOTKEY: &[Source] = &[Source::LocalUi, Source::Hotkey];
/// Also for paired phones, after `remote` has checked their rights.
pub const UI_AND_REMOTE: &[Source] = &[Source::LocalUi, Source::Remote, Source::Workflow];
/// Steps of a workflow use the same commands; only those listed in `ol_operator::ACTIONS` can be reached.
pub const UI_AND_WORKFLOW: &[Source] = &[Source::LocalUi, Source::Workflow];
pub const ANYWHERE: &[Source] = &[Source::LocalUi, Source::Hotkey, Source::Remote, Source::Workflow];

pub fn read(name: &'static str) -> CommandSpec {
    CommandSpec { name, module: None, mutating: false, sources: UI, allowed_when_paused: true }
}
pub fn write(name: &'static str) -> CommandSpec {
    CommandSpec { mutating: true, ..read(name) }
}

fn login_error<E>(_: E) -> AppError {
    AppError::internal("로그인 시 자동으로 열기 설정을 바꾸지 못했습니다.")
}

fn settings(app: &App) -> AppResult<Value> {
    let store = app.store();
    let mut out = serde_json::Map::new();
    for (key, allowed) in SETTINGS {
        let saved = store.setting(key)?.filter(|v| allowed.contains(&v.as_str()));
        out.insert((*key).into(), saved.unwrap_or_else(|| allowed[0].to_owned()).into());
    }
    Ok(out.into())
}

pub fn build_router(handle: &AppHandle, app: &Arc<App>) -> Router {
    let mut r = Router::new(Box::new(AppGate(app.clone())));

    let (h, a) = (handle.clone(), app.clone());
    r.register(read("app.status"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let store = a.store();
        let storage = match store.outcome() {
            OpenOutcome::Ready => json!({ "state": "ready" }),
            OpenOutcome::Migrated { from } => json!({ "state": "migrated", "from": from }),
            OpenOutcome::Recovered => json!({ "state": "recovered" }),
        };
        Ok(json!({
            "version": h.package_info().version.to_string(),
            "os": a.platform.os_name(),
            "demo": a.demo,
            "perf": a.perf,
            "tourStart": store.setting("tour.start")?,
            "paused": a.is_paused(),
            "storage": storage,
            "schemaVersion": store.schema_version()?,
            "revision": a.bus.revision(),
        }))
    });

    let a = app.clone();
    r.register(read("capabilities.snapshot"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(a.platform.capabilities()))
    });

    let a = app.clone();
    r.register(write("permissions.open"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
        }
        a.platform.open_settings(&parse_args::<Args>(args)?.id)?;
        Ok(Value::Null)
    });

    let (h, a) = (handle.clone(), app.clone());
    r.register(write("app.pause"), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            paused: bool,
        }
        let paused = parse_args::<Args>(args)?.paused;
        if a.set_paused(paused, Some(ctx.request_id)) {
            let keys = h.state::<Hotkeys>();
            if paused {
                #[cfg(windows)]
                crate::shot::refresh(&h);
                crate::window_commands::stop(&h);
                a.platform.stop_backspace();
                h.state::<Arc<crate::file_commands::Files>>().queue.cancel_all();
                h.state::<Arc<crate::bureau::Bureau>>().queue.cancel_all();
                let _ = crate::ambient_commands::refresh(&h);
                keys.suspend(&h);
            } else {
                keys.resume(&h, &a);
                if a.is_enabled(ModuleId::Keys) {
                    let _ = crate::system_commands::start_keys(&a);
                }
                let _ = crate::slide::refresh(&h);
                let _ = crate::ambient_commands::start(&h);
            }
            #[cfg(windows)]
            {
                crate::taskbar::refresh(&a);
                let _ = crate::bar::refresh(&h);
                let _ = crate::edges::refresh_keys(&a);
                let _ = crate::gestures::refresh(&h);
                let _ = crate::media_keys::refresh(&h);
                let _ = crate::pip::refresh(&h);
                let _ = crate::slide::refresh_edges(&h);
                crate::iphone::refresh(&h);
            }
            #[cfg(target_os = "macos")]
            {
                let _ = crate::bar::refresh(&h);
                let _ = crate::menubar::refresh(&h);
                let _ = crate::pip::refresh(&h);
                let _ = crate::gestures::refresh(&h);
                let _ = crate::media_keys::refresh(&h);
                crate::shot::refresh(&h);
            }
            let _ = crate::progress::refresh(&h);
            let _ = crate::spend::refresh(&h);
            crate::focus::refresh(&h);
            crate::recall::refresh(&h);
            crate::flow::refresh(&h);
            crate::operator::refresh(&h);
            let _ = h.state::<Arc<crate::remote::Remote>>().refresh();
            let _ = h.state::<Arc<crate::share::Shares>>().refresh();
            a.bus.publish("hotkeys.changed", Some(ctx.request_id), Value::Null);
        }
        // The OS flips the tray check mark by itself, so always write the real state back.
        if let Some(tray) = h.try_state::<shell::Tray>() {
            tray.show_paused(paused);
        }
        Ok(json!({ "paused": paused }))
    });

    let h = handle.clone();
    r.register(write("app.quit"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        crate::window_commands::stop(&h);
        h.exit(0);
        Ok(Value::Null)
    });

    let h = handle.clone();
    let show = write("surface.show");
    #[cfg(target_os = "macos")]
    let show = CommandSpec { sources: UI_AND_HOTKEY, ..show };
    r.register(show, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            page: Option<String>,
        }
        let page = parse_args::<Args>(args)?.page;
        if page.as_deref().is_some_and(|p| !PAGES.contains(&p)) {
            return Err(AppError::invalid("열 수 없는 화면입니다."));
        }
        #[cfg(target_os = "macos")]
        if matches!(page.as_deref(), Some("iphone" | "taskbar")) {
            return Err(AppError::invalid("Windows에서만 열 수 있는 설정입니다."));
        }
        shell::show(&h, page.as_deref())?;
        Ok(json!({ "visible": true }))
    });
    let h = handle.clone();
    r.register(write("surface.hide"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        shell::hide(&h)?;
        Ok(json!({ "visible": false }))
    });
    // Where the system draws no title bar, the page has the buttons of the window.
    for (name, minimize) in [("surface.minimize", true), ("surface.grow", false)] {
        let h = handle.clone();
        r.register(read(name), move |_, args| {
            parse_args::<NoArgs>(args)?;
            shell::size(&h, minimize).map(|()| Value::Null)
        });
    }
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..write("surface.toggle") }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        let show = !shell::is_visible(&h);
        if show {
            shell::show(&h, None)?;
        } else {
            shell::hide(&h)?;
        }
        Ok(json!({ "visible": show }))
    });

    let a = app.clone();
    r.register(read("settings.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        settings(&a)
    });
    let a = app.clone();
    #[cfg(any(windows, target_os = "macos"))]
    let h = handle.clone();
    r.register(write("settings.set"), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            key: String,
            value: String,
        }
        let Args { key, value } = parse_args(args)?;
        let known = SETTINGS.iter().any(|(k, allowed)| *k == key && allowed.contains(&value.as_str()));
        if !known {
            return Err(AppError::invalid("사용할 수 없는 설정값입니다."));
        }
        a.store().set_setting(&key, &value)?;
        #[cfg(any(windows, target_os = "macos"))]
        if matches!(key.as_str(), "motion" | "contrast" | "palette") {
            crate::spend::style(&h);
        }
        let all = settings(&a)?;
        a.bus.publish("settings.changed", Some(ctx.request_id), all.clone());
        Ok(all)
    });

    let h = handle.clone();
    r.register(read("login.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "enabled": h.autolaunch().is_enabled().map_err(login_error)? }))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(write("login.set"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            enabled: bool,
        }
        let wanted = parse_args::<Args>(args)?.enabled;
        if a.demo {
            return Err(AppError::new(ErrorCode::Conflict, "데모 모드에서는 시스템 설정을 바꿀 수 없습니다."));
        }
        let auto = h.autolaunch();
        if auto.is_enabled().map_err(login_error)? != wanted {
            if wanted { auto.enable() } else { auto.disable() }.map_err(login_error)?;
        }
        // Report what the OS says now, not what was asked for.
        Ok(json!({ "enabled": auto.is_enabled().map_err(login_error)? }))
    });

    let a = app.clone();
    r.register(read("modules.list"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(ModuleId::ALL
            .iter()
            .map(|m| {
                json!({ "id": m, "label": m.label(), "stage": m.stage(), "built": m.stage() <= BUILT_STAGE,
                        "enabled": a.is_enabled(*m) })
            })
            .collect())
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(write("modules.set"), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: ModuleId,
            enabled: bool,
        }
        let Args { id, enabled } = parse_args(args)?;
        if enabled && id.stage() > BUILT_STAGE {
            return Err(AppError::unsupported("아직 준비 중인 기능입니다."));
        }
        if id == ModuleId::Keys && enabled && !a.is_paused() {
            // Refused before anything is saved when macOS or Windows does not allow it.
            crate::system_commands::start_keys(&a)?;
        }
        a.set_module(id, enabled)?;
        match (id, enabled) {
            (ModuleId::Window, false) => crate::window_commands::stop(&h),
            (ModuleId::Keys, false) => a.platform.stop_backspace(),
            (ModuleId::File, false) => h.state::<Arc<crate::file_commands::Files>>().queue.cancel_all(),
            (ModuleId::Bureau, false) => h.state::<Arc<crate::bureau::Bureau>>().queue.cancel_all(),
            _ => {}
        }
        if id == ModuleId::Remote {
            h.state::<Arc<crate::remote::Remote>>().refresh()?;
        }
        if id == ModuleId::Share {
            h.state::<Arc<crate::share::Shares>>().refresh()?;
        }
        if id == ModuleId::Operator {
            crate::operator::refresh(&h);
        }
        if id == ModuleId::Flow {
            crate::flow::refresh(&h);
        }
        if id == ModuleId::Recall {
            crate::recall::refresh(&h);
        }
        #[cfg(any(windows, target_os = "macos"))]
        if id == ModuleId::System {
            crate::ring::refresh(&h);
            let _ = crate::media_keys::refresh(&h);
        }
        if id == ModuleId::Shot {
            crate::shot::refresh(&h);
        }
        if id == ModuleId::Focus {
            crate::focus::refresh(&h);
            crate::alarm::refresh(&h);
        }
        if id == ModuleId::Agent {
            let _ = crate::spend::refresh(&h);
            crate::progress::refresh(&h)?;
        }
        if id == ModuleId::Media {
            crate::ambient_commands::start(&h)?;
        }
        #[cfg(target_os = "macos")]
        if matches!(id, ModuleId::Window | ModuleId::Focus) {
            let _ = crate::bar::refresh(&h);
            let _ = crate::menubar::refresh(&h);
            let _ = crate::pip::refresh(&h);
            let _ = crate::gestures::refresh(&h);
            let _ = crate::media_keys::refresh(&h);
        }
        #[cfg(windows)]
        {
            let _ = crate::bar::refresh(&h);
            if matches!(id, ModuleId::Window | ModuleId::Focus) {
                let _ = crate::pip::refresh(&h);
                let _ = crate::gestures::refresh(&h);
            }
        }
        let _ = crate::slide::refresh(&h);
        if !a.is_paused() {
            h.state::<Hotkeys>().resume(&h, &a);
        }
        a.bus.publish("modules.changed", Some(ctx.request_id), json!({ "id": id, "enabled": enabled }));
        Ok(json!({ "id": id, "enabled": enabled }))
    });

    let h = handle.clone();
    r.register(read("hotkeys.list"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Hotkeys>().list()))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(CommandSpec { allowed_when_paused: false, ..write("hotkeys.set") }, move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            action: String,
            accelerator: Option<String>,
        }
        let Args { action, accelerator } = parse_args(args)?;
        let keys = h.state::<Hotkeys>();
        keys.set(&h, &a, &action, accelerator.as_deref())?;
        a.bus.publish("hotkeys.changed", Some(ctx.request_id), Value::Null);
        Ok(json!(keys.list()))
    });

    let a = app.clone();
    r.register(read("activity.list"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            limit: u32,
        }
        Ok(json!(a.store().ledger(parse_args::<Args>(args)?.limit.min(500))?))
    });
    let a = app.clone();
    r.register(write("activity.clear"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "removed": a.store().clear_ledger()? }))
    });

    crate::window_commands::register(&mut r, handle, app);
    crate::progress::register(&mut r, handle);
    crate::alarm::register(&mut r, handle);
    crate::ask::register(&mut r, handle);
    crate::spend::register(&mut r, handle);
    crate::focus::register(&mut r, handle);
    crate::agenda::register(&mut r, handle);
    crate::pager::register(&mut r, handle);
    crate::recall::register(&mut r, handle);
    crate::flow::register(&mut r, handle);
    crate::operator::register(&mut r, handle);
    crate::atlas::register(&mut r, handle);
    crate::find::register(&mut r, handle);
    crate::bureau::register(&mut r, handle);
    crate::ai::register(&mut r, handle);
    crate::data::register(&mut r, handle, app);
    crate::context::register(&mut r, handle, app);
    crate::remote::register(&mut r, &handle.state::<Arc<crate::remote::Remote>>());
    crate::share::register(&mut r, handle);
    #[cfg(any(windows, target_os = "macos"))]
    crate::over::register(&mut r, handle);
    #[cfg(target_os = "macos")]
    crate::bar::register(&mut r, handle);
    #[cfg(target_os = "macos")]
    crate::menubar::register(&mut r, handle);
    #[cfg(target_os = "macos")]
    crate::pip::register(&mut r, handle);
    #[cfg(target_os = "macos")]
    crate::gestures::register(&mut r, handle);
    crate::shot::register(&mut r, handle);
    #[cfg(windows)]
    {
        crate::air::register(&mut r, handle);
        crate::rim::register(&mut r, handle);
        crate::menu::register(&mut r);
        crate::pip::register(&mut r, handle);
        crate::hud::register(&mut r, handle);
        crate::meter::register(&mut r, handle);
        crate::gestures::register(&mut r, handle);
        crate::iphone::register(&mut r, handle);
        crate::pad::register(&mut r, handle);
        crate::near::register(&mut r, handle);
        crate::update_win::register(&mut r, handle);
        crate::airdrop::register(&mut r, handle);
        crate::airdrop::begin(handle);
        crate::edges::register(&mut r, app);
        crate::slide::register_surface(&mut r);
        crate::taskbar::register(&mut r, app);
        crate::bar::register(&mut r, handle);
        for &(_, _, reason, names) in ol_platform_windows::UNAVAILABLE {
            for &name in names {
                let spec = if name.ends_with(".get") { read(name) } else { write(name) };
                r.register(spec, move |_, _| Err(AppError::unsupported(reason)));
            }
        }
    }
    crate::system_commands::register(&mut r, handle, app);
    crate::file_commands::register(&mut r, handle, app);
    crate::ambient_commands::register(&mut r, handle);

    if app.perf {
        let h = handle.clone();
        r.register(read("diag.painted"), move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields, rename_all = "camelCase")]
            struct Args {
                frames_while_hidden: u32,
            }
            let frames = parse_args::<Args>(args)?.frames_while_hidden;
            if let Some(p) = h.try_state::<crate::perf::Painted>() {
                p.report(frames);
            }
            Ok(Value::Null)
        });
    }
    r
}

/// Runs a command that did not come from the webview.
pub fn run(app: &AppHandle, request_id: &str, source: &str, command: &str, args: Value) -> Response {
    let raw =
        json!({ "schemaVersion": 1, "requestId": request_id, "command": command, "args": args, "source": source });
    let response = app.state::<Router>().dispatch(raw);
    if let Err(e) = &response.result {
        eprintln!("{command} failed: {}", e.code.as_str());
    }
    response
}

/// For answers put together from several commands, where a missing part is normal.
pub fn run_quietly(app: &AppHandle, request_id: &str, command: &str, args: Value) -> AppResult<Value> {
    let raw =
        json!({ "schemaVersion": 1, "requestId": request_id, "command": command, "args": args, "source": "local-ui" });
    app.state::<Router>().dispatch(raw).result
}

/// For callers on the main thread: tray menu and second launch.
pub fn run_in_background(app: &AppHandle, command: &'static str, args: Value) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let app = app.clone();
    std::thread::spawn(move || {
        let id = format!("shell-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        run(&app, &id, "local-ui", command, args);
    });
}

/// What the page in a window uses, by the label of the window: that and nothing else. Kept in step with the pages by
/// `permissions.test.mjs` beside them.
static WINDOWS: LazyLock<HashMap<&str, HashSet<&str>>> =
    LazyLock::new(|| serde_json::from_str(include_str!("windows.json")).unwrap_or_default());

fn may(window: &str, command: &str) -> bool {
    // The test driver has the desktop scene photographed in the panel.
    let posing = cfg!(feature = "selftest") && (window, command) == ("slide", "media.status");
    posing || WINDOWS.get(window).is_some_and(|all| all.contains(command))
}

/// The request as it goes on, or nothing when this window may not ask for it. Who asks is known from the window itself
/// and never taken from what it says.
fn admit(window: &str, mut request: Value) -> Option<Value> {
    if !may(window, request["command"].as_str()?) {
        return None;
    }
    let o = request.as_object_mut()?;
    o.insert("source".into(), json!("local-ui"));
    o.insert("actorId".into(), json!(window));
    Some(request)
}

/// The only entry point the webview can call.
#[tauri::command(async)]
pub fn dispatch(window: tauri::WebviewWindow, app: AppHandle, request: Value) -> Response {
    let text = |key: &str| request[key].as_str().unwrap_or_default();
    let (id, name) = (text("requestId").chars().take(64).collect(), text("command").to_owned());
    if let Some(request) = admit(window.label(), request) {
        return app.state::<Router>().dispatch(request);
    }
    // Names nobody knows come from outside and are not written down.
    let known = WINDOWS.values().find_map(|all| all.get(name.as_str())).copied().unwrap_or("unknown");
    AppGate(app.state::<Arc<App>>().inner().clone()).record(LedgerEntry {
        request_id: format!("window-{}", window.label()),
        command: known.into(),
        source: Source::LocalUi,
        outcome: ErrorCode::SecurityDenied.as_str(),
        duration_ms: 0,
    });
    Response {
        request_id: id,
        result: Err(AppError::new(ErrorCode::SecurityDenied, "이 창에서는 할 수 없는 작업입니다.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(command: &str) -> Vec<&str> {
        let mut all: Vec<_> = WINDOWS.iter().filter(|(_, c)| c.contains(command)).map(|(w, _)| *w).collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn edits_stay_in_the_windows_that_offer_them() {
        for command in ["items.erase", "notes.clear_deleted"] {
            assert_eq!(who(command), ["main", "slide"]);
        }
        for command in ["shot.save", "shot.reveal", "shot.delete"] {
            assert_eq!(who(command), ["slide"]);
        }
        assert_eq!(who("shot.auto"), ["main"]);
    }
    #[test]
    fn usage_probe_is_limited_to_usage_surfaces() {
        assert_eq!(who("spend.probe"), ["main", "meter", "slide"]);
    }
    #[test]
    fn updates_are_only_offered_in_settings() {
        assert_eq!(who("update.check"), ["main"]);
        assert_eq!(who("update.install"), ["main"]);
    }

    #[test]
    fn every_window_of_the_app_has_its_list() {
        let open: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        let mut open: Vec<&str> = open["windows"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        open.sort_unstable();
        let mut listed: Vec<&str> = WINDOWS.keys().copied().collect();
        listed.sort_unstable();
        assert_eq!(listed, open);
        assert!(WINDOWS.values().all(|c| !c.is_empty()));
    }

    #[test]
    fn everything_is_only_deleted_where_that_is_offered() {
        assert_eq!(who("data.erase"), ["main"]);
        assert_eq!(who("recall.clear"), ["main"]);
        for (window, command) in [("pip", "data.erase"), ("other", "settings.get"), ("", "app.quit"), ("main", "")] {
            assert!(!may(window, command), "{window} {command}");
        }
    }

    #[test]
    fn a_page_cannot_say_which_window_it_is_in() {
        let ask = |command: &str| {
            json!({ "schemaVersion": 1, "requestId": "r", "command": command, "args": {}, "source": "workflow",
                    "actorId": "main", "window": "main" })
        };
        assert!(admit("shelf", ask("data.erase")).is_none());
        let on = admit("main", ask("data.erase")).unwrap();
        assert_eq!((&on["source"], &on["actorId"]), (&json!("local-ui"), &json!("main")));
        assert_eq!(admit("slide", ask("recall.delete")).unwrap()["actorId"], "slide");
        assert!([Value::Null, json!([]), json!("data.erase")].into_iter().all(|odd| admit("main", odd).is_none()));
    }
}
