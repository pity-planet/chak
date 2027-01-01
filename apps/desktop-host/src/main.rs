#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agenda;
mod ai;
#[cfg(windows)]
mod air;
#[cfg(windows)]
#[path = "airdrop_win.rs"]
mod airdrop;
mod alarm;
mod ambient_commands;
mod app;
mod ask;
mod atlas;
#[cfg(target_os = "macos")]
mod bar;
#[cfg(windows)]
#[path = "bar_win.rs"]
mod bar;
mod bureau;
mod codex_win;
mod commands;
mod context;
#[cfg(any(windows, target_os = "macos"))]
mod corners;
#[cfg(windows)]
#[path = "dark_win.rs"]
mod dark;
mod data;
#[cfg(any(windows, target_os = "macos"))]
mod drag_snap;
#[cfg(windows)]
#[path = "edges_win.rs"]
mod edges;
mod feeds;
mod file_commands;
mod find;
mod flow;
mod focus;
#[cfg(any(windows, target_os = "macos"))]
mod gestures;
mod hotkeys;
#[cfg(windows)]
#[path = "hud_win.rs"]
mod hud;
#[cfg(windows)]
#[path = "iphone_win.rs"]
mod iphone;
#[cfg(any(windows, target_os = "macos"))]
mod media_keys;
#[cfg(windows)]
#[path = "menu_win.rs"]
mod menu;
#[cfg(target_os = "macos")]
mod menubar;
#[cfg(windows)]
#[path = "meter_win.rs"]
mod meter;
#[cfg(windows)]
#[path = "near_win.rs"]
mod near;
mod operator;
#[cfg(target_os = "macos")]
mod over;
#[cfg(windows)]
#[path = "over_win.rs"]
mod over;
#[cfg(windows)]
#[path = "pad_win.rs"]
mod pad;
mod pager;
mod perf;
#[cfg(target_os = "macos")]
mod pip;
#[cfg(windows)]
#[path = "pip_win.rs"]
mod pip;
mod pomodoro;
mod progress;
mod recall;
mod remote;
#[cfg(windows)]
#[path = "rim_win.rs"]
mod rim;
#[cfg(any(windows, target_os = "macos"))]
mod ring;
#[cfg(feature = "selftest")]
mod selftest;
mod share;
mod shell;
mod shot;
mod slide;
mod spend;
mod system_commands;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod update_win;
mod window_commands;

use app::App;
use ol_core::{AppError, ModuleId, PlatformAdapter};
use serde_json::json;
use std::error::Error;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, Manager, RunEvent};

/// Given by the system when it starts the app at login.
const AT_LOGIN: &str = "--at-login";

/// The name people see, always in small letters and with the point. What the system knows the app by stays as it was: the
/// settings and rights of everybody who has it hang on that.
pub const NAME: &str = ".wildchak";

/// What the system offers. Both have the same names for what the app does on either.
#[cfg(target_os = "macos")]
use ol_platform_macos as native;
#[cfg(windows)]
use ol_platform_windows as native;

#[cfg(target_os = "macos")]
fn platform() -> Arc<dyn PlatformAdapter> {
    Arc::new(ol_platform_macos::MacAdapter::default())
}
#[cfg(windows)]
fn platform() -> Arc<dyn PlatformAdapter> {
    Arc::new(ol_platform_windows::WinAdapter::default())
}

fn setup(handle: &tauri::AppHandle, demo: bool, perf: bool, launched: Instant) -> Result<(), Box<dyn Error>> {
    // Demo and measurement runs never touch the user's own data.
    let mut dir = handle.path().app_data_dir()?;
    if demo || perf {
        dir.push(if perf { "perf" } else { "demo" });
    }
    // Tests begin with nothing. The Mac gives them a home of their own; Windows knows the folder from no variable.
    #[cfg(feature = "selftest")]
    if let Some(own) = std::env::var_os("OL_TEST_DATA").filter(|_| demo) {
        dir = own.into();
    }
    let fresh = dir.join("operating-layer.db").try_exists().is_ok_and(|exists| !exists);
    let state = Arc::new(App::new(ol_storage::Store::open(&dir)?, platform(), demo, perf)?);
    if fresh && cfg!(windows) && !perf && !demo {
        let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() / 86400;
        state.store().set_setting("tour.start", &day.to_string())?;
    }
    let emitter = handle.clone();
    state.bus.subscribe(move |event| {
        let _ = emitter.emit("ol:event", event);
    });
    handle.manage(state.clone());
    #[cfg(windows)]
    if !demo && !perf {
        near::watch_cable(handle);
    }
    handle.manage(ol_window::WindowService::new(state.platform.clone(), Box::new(app::WindowData(state.clone()))));
    handle.manage(slide::Slide::load(&state)?);
    #[cfg(target_os = "macos")]
    {
        handle.manage(bar::Bar::load(&state)?);
        handle.manage(menubar::Menubar::default());
    }
    #[cfg(windows)]
    {
        handle.manage(Arc::new(over::Over::new(&state)));
        handle.manage(Arc::new(air::Air::default()));
        handle.manage(iphone::Phone::default());
        handle.manage(bar::Bar::load(&state)?);
    }
    handle.manage(Arc::new(agenda::Connected::new(&state)));
    handle.manage(Arc::new(feeds::Feeds::new(&state)));
    handle.manage(Arc::new(focus::Focus::new(&state)));
    #[cfg(target_os = "macos")]
    handle.manage(Arc::new(over::Over::new(&state)));
    #[cfg(any(target_os = "macos", windows))]
    {
        #[cfg(target_os = "macos")]
        {
            let app = handle.clone();
            ol_platform_macos::spaces::watch(move || {
                over::desktop_came();
                let app = app.clone();
                std::thread::spawn(move || {
                    bar::desktop_changed(&app);
                    over::desktop_changed(&app);
                });
            })?;
        }
        let app = handle.clone();
        state.platform.watch_front(Arc::new(move |pid| {
            let app = app.clone();
            std::thread::spawn(move || {
                over::front_changed(&app, pid);
                window_commands::front_changed(&app);
                focus::front_changed(&app, pid);
                operator::front_changed(&app, pid);
                recall::front_changed(&app, pid);
                context::front_changed(&app, pid);
                #[cfg(windows)]
                bar::front_changed(&app);
            });
        }))?;
    }
    handle.manage(ask::Ask::default());
    handle.manage(spend::Spend::default());
    handle.manage(Arc::new(alarm::Alarms::default()));
    handle.manage(pager::Pager::default());
    {
        handle.manage(Arc::new(shot::Shots::default()));
        shot::sweep();
    }
    handle.manage(Arc::new(recall::Recall::new(&state)));
    handle.manage(Arc::new(flow::Flow::new(&state)));
    handle.manage(Arc::new(atlas::Atlas::new(&state)));
    handle.manage(Arc::new(bureau::Bureau::new(&state)));
    handle.manage(Arc::new(find::Find::new(handle, &state)));
    handle.manage(Arc::new(find::Space::new(&state)));
    handle.manage(Arc::new(ai::Ai::new(&state)));
    handle.manage(context::Context::default());
    pager::listen(handle, &state);
    handle.manage(Arc::new(operator::Operator::new(handle, &state)));
    operator::listen(handle, &state);
    handle.manage(Arc::new(progress::Progress::new(handle)));
    handle.manage(system_commands::Picked::default());
    handle.manage(Arc::new(file_commands::Files::new(&state)));
    handle.manage(remote::Remote::new(handle, &state));
    handle.manage(share::Shares::new(handle, &state));
    handle.manage(commands::build_router(handle, &state));
    let keys = hotkeys::Hotkeys::default();
    keys.start(handle, &state)?;
    handle.manage(keys);
    handle.manage(Arc::new(ambient_commands::Ambient::load(&state)?));
    shell::build_tray(handle)?;
    if state.is_enabled(ModuleId::Keys) {
        // Without permission the module stays on but idle; its page says why.
        let _ = system_commands::start_keys(&state);
    }
    let _ = slide::refresh(handle);
    #[cfg(windows)]
    {
        taskbar::refresh(&state);
        let _ = bar::refresh(handle);
        edges::know(handle);
        let _ = edges::refresh_keys(&state);
    }
    if state.is_enabled(ModuleId::Window) {
        // Windows an interrupted run left at the side go back to where the user had them.
        let app = handle.clone();
        std::thread::spawn(move || app.state::<ol_window::WindowService>().recover());
    }
    let _ = ambient_commands::start(handle);
    {
        let app = handle.clone();
        // Not every system reports this; then only time without input counts as being away.
        let _ = state.platform.watch_presence(Arc::new(move |p| {
            use ol_core::platform::Presence;
            #[cfg(target_os = "macos")]
            if matches!(p, Presence::Locked | Presence::Asleep) {
                app.state::<Arc<share::Shares>>().interrupt();
            }
            // Nothing of ours stays over a locked screen, and a phone hears about it at once.
            if matches!(p, Presence::Locked | Presence::Unlocked) {
                let locked = p == Presence::Locked;
                #[cfg(windows)]
                {
                    edges::session(locked);
                    if !locked {
                        let _ = edges::refresh_keys(&app.state::<Arc<App>>());
                    }
                }
                app.state::<Arc<App>>().bus.publish("presence.locked", None, serde_json::json!({ "locked": locked }));
                if locked {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        let _ = slide::hide(&app);
                        over::put_aside(&app);
                    });
                }
            }
            if p == Presence::Awake {
                #[cfg(windows)]
                airdrop::release();
                app.state::<Arc<share::Shares>>().wake();
            }
            focus::presence_changed(&app, p);
        }));
        let app = handle.clone();
        #[cfg(target_os = "macos")]
        {
            let h = handle.clone();
            // What listens to keys and fingers begins as soon as it may, and ends when it may no longer.
            let app = handle.clone();
            let _ = ol_platform_macos::watch_access(move |allowed| {
                if !allowed {
                    app.state::<Arc<share::Shares>>().interrupt();
                }
                let state = app.state::<Arc<App>>();
                for (what, r) in [("gestures", gestures::refresh(&app)), ("keys", media_keys::refresh(&app))] {
                    if let Err(e) = r {
                        eprintln!("{what}: {}", e.message);
                    }
                }
                if state.is_enabled(ModuleId::Keys) && !state.is_paused() {
                    let _ = system_commands::start_keys(&state);
                }
                state.bus.publish("access.changed", None, serde_json::Value::Null);
            });
            let _ = ol_platform_macos::watch_accessibility(move || {
                let app = h.clone();
                std::thread::spawn(move || spend::style(&app));
            });
        }
        let _ = state.platform.watch_displays(Arc::new(move || {
            let app = app.clone();
            // The system settles its own windows first.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                over::put_aside(&app);
                slide::displays_changed(&app);
                let _ = ambient_commands::start(&app);
                #[cfg(windows)]
                {
                    let _ = bar::refresh(&app);
                    let _ = pip::refresh(&app);
                    let _ = spend::refresh(&app);
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = bar::refresh(&app);
                    let _ = menubar::refresh(&app);
                    let _ = pip::refresh(&app);
                    let _ = spend::refresh(&app);
                }
            });
        }));
        let app = handle.clone();
        let _ = state.platform.watch_audio(Arc::new(move || {
            let state = app.state::<Arc<App>>();
            if let Ok(audio) = state.platform.audio() {
                state.bus.publish("control.changed", None, serde_json::json!({ "audio": audio }));
            }
        }));
        focus::refresh(handle);
        recall::refresh(handle);
        // Looks through folders, which may take a while on a slow disk.
        let app = handle.clone();
        std::thread::spawn(move || {
            flow::refresh(&app);
            operator::refresh(&app);
            loop {
                recall::tidy(&app);
                // Every six hours the one, every ten minutes the other.
                for _ in 0..36 {
                    std::thread::sleep(std::time::Duration::from_secs(600));
                    context::save_places(&app);
                }
            }
        });
    }
    let _ = progress::refresh(handle);
    alarm::watch(handle);
    pomodoro::restore(handle);
    agenda::watch(handle);
    {
        // The key vault may stop to ask the user, and the app must not wait for that.
        let remote = handle.state::<Arc<remote::Remote>>().inner().clone();
        std::thread::spawn(move || {
            if let Err(e) = remote.refresh() {
                eprintln!("remote failed: {}", e.message);
            }
        });
        let shares = handle.state::<Arc<share::Shares>>().inner().clone();
        std::thread::spawn(move || {
            if let Err(e) = shares.refresh() {
                eprintln!("share failed: {}", e.message);
            }
            // Started just for this.
            if let Some((id, paths)) = share::asked_to_send(&std::env::args().collect::<Vec<_>>()) {
                shares.send_from_outside(&id, &paths);
            }
        });
    }
    #[cfg(windows)]
    {
        iphone::refresh(handle);
        iphone::begin_direct(handle);
        hud::listen(handle);
        meter::listen(handle);
        let edges = handle.clone();
        ol_platform_windows::attachment::watch(move |screens| {
            meter::reanchor(&edges, &screens);
            edges::reanchor(&edges, &screens);
            bar::reanchor(&edges);
            pip::reanchor(&edges);
            over::reanchor(&edges);
        });
        media_keys::listen(handle);
        let app = handle.clone();
        std::thread::spawn(move || {
            if let Err(e) = gestures::refresh(&app) {
                eprintln!("gestures: {}", e.message);
            }
            if let Err(e) = media_keys::refresh(&app) {
                eprintln!("volume keys failed: {}", e.message);
            }
            if let Err(e) = pip::refresh(&app) {
                eprintln!("card failed: {}", e.message);
            }
            if let Err(e) = spend::refresh(&app) {
                eprintln!("usage failed: {}", e.message);
            }
            // Its page takes a moment, and nothing at the start waits for it.
            std::thread::sleep(std::time::Duration::from_secs(4));
            hud::prepare(&app);
            // What is opened most, one after the other, so that the first time is as quick as any other.
            if ol_platform_windows::roomy() {
                for make in [slide::prepare, air::prepare, menu::prepare] {
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    make(&app);
                }
            }
        });
    }
    #[cfg(target_os = "macos")]
    {
        // Reading the Dock and restarting it wait on other processes.
        let app = handle.clone();
        std::thread::spawn(move || {
            if let Err(e) = gestures::refresh(&app) {
                eprintln!("gestures failed: {}", e.message);
            }
            media_keys::listen(&app);
            if let Err(e) = media_keys::refresh(&app) {
                eprintln!("volume keys failed: {}", e.message);
            }
            if let Err(e) = spend::refresh(&app) {
                eprintln!("usage failed: {}", e.message);
            }
            if let Err(e) = pip::refresh(&app) {
                eprintln!("card failed: {}", e.message);
            }
            menubar::listen(&app);
            if let Err(e) = menubar::refresh(&app) {
                eprintln!("menu bar failed: {}", e.message);
            }
            if let Err(e) = bar::refresh(&app) {
                eprintln!("dock failed: {}", e.message);
            }
        });
    }
    #[cfg(feature = "selftest")]
    if selftest::start(handle, state.platform.clone()) {
        return Ok(());
    }
    if perf && !std::env::args().any(|a| a == "--perf-idle") {
        perf::start(handle, launched);
    }
    Ok(())
}

fn main() {
    // Started by Claude Code for one event; must be gone again in no time.
    if progress::emit() {
        return;
    }
    // The same for the helper that gives the taskbar back.
    #[cfg(windows)]
    if ol_platform_windows::veil::guard()
        || ol_platform_windows::drag::guard()
        || ol_platform_windows::mirror::serve()
        || near::probe()
    {
        return;
    }
    // The helper that gives the system Dock back never becomes an app.
    #[cfg(target_os = "macos")]
    if ol_platform_macos::dock_system::guard() {
        return;
    }
    // Every window of ours is the same page, and each would get a program of its own to draw it. Two are enough: what moves
    // beside the panel does not wait for it.
    #[cfg(windows)]
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--process-per-site --renderer-process-limit=2");
    }
    let launched = Instant::now();
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let (demo, perf) = (has("--demo"), has("--perf"));

    let mut builder = tauri::Builder::default();
    // Otherwise every window of ours takes the raw signals of the keyboard while it is in front, and then Windows tells our
    // own listeners of no key: those for the sound, for Hangul and for the Copilot key.
    #[cfg(windows)]
    {
        if !demo && !perf {
            builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
        }
        builder = builder.device_event_filter(tauri::DeviceEventFilter::Always);
    }
    // Demo and test runs have their own data, so they may run beside the copy the user works with.
    if !perf && !demo {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if let Some((id, paths)) = share::asked_to_send(&args) {
                let shares = app.state::<Arc<share::Shares>>().inner().clone();
                std::thread::spawn(move || shares.send_from_outside(&id, &paths));
                return;
            }
            commands::run_in_background(app, "surface.show", json!({}));
        }));
    }
    let built = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().args([AT_LOGIN]).build())
        .invoke_handler(tauri::generate_handler![commands::dispatch])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            if let Err(e) = setup(app.handle(), demo, perf, launched) {
                // Going down without a word would only leave the person guessing.
                let why = e.downcast_ref::<AppError>().map_or_else(|| e.to_string(), |e| e.message.clone());
                eprintln!("startup failed: {why}");
                #[cfg(target_os = "macos")]
                ol_platform_macos::alert("Operating Layer를 켤 수 없습니다", &why);
                std::process::exit(1);
            }
            #[cfg(windows)]
            if !demo && !perf {
                update_win::watch(app.handle());
            }
            // Started by hand there is something to see at once; at login it stays quietly in the menu bar.
            // A test that runs beside the copy the person works with has no keys to open anything with.
            let test = cfg!(feature = "selftest") && std::env::var_os("OL_TEST_OPEN").is_some();
            if test || !demo && !perf && !has(AT_LOGIN) && !has(share::SEND) {
                commands::run_in_background(app.handle(), "surface.show", json!({}));
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    match built {
        Ok(app) => app.run(|handle, event| match event {
            // Closing the last window leaves the tray running; only an explicit quit carries a code.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } if handle.try_state::<Arc<file_commands::Files>>().is_some() => {
                file_commands::opened(handle, &urls);
            }
            // Opened once more, for example from the Finder, while it is running.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { has_visible_windows: false, .. } => {
                commands::run_in_background(handle, "surface.show", json!({}));
            }
            RunEvent::Exit => {
                #[cfg(target_os = "macos")]
                handle.state::<Arc<share::Shares>>().interrupt();
                hotkeys::release_all(handle);
                #[cfg(windows)]
                {
                    bar::stop(handle);
                    let _ = drag_snap::refresh(handle, false);
                    gestures::stop();
                    ol_platform_windows::veil::stop();
                    ol_platform_windows::mirror::stop();
                    edges::leave_row(&handle.state::<Arc<App>>());
                }
                #[cfg(windows)]
                shot::clear(handle);
                #[cfg(windows)]
                if handle.try_state::<Arc<over::Over>>().is_some() {
                    window_commands::stop(handle);

                    ol_platform_windows::overlay::quiet();
                }
                if handle.try_state::<Arc<focus::Focus>>().is_some() {
                    focus::stop(handle);
                }
                #[cfg(target_os = "macos")]
                {
                    over::release_all(handle);
                    shot::clear(handle);
                    menubar::stop();
                    bar::stop();
                    gestures::stop();
                }
                if let Some(app) = handle.try_state::<Arc<App>>() {
                    app.platform.stop_backspace();
                    data::finish(handle);
                }
            }
            _ => {}
        }),
        Err(e) => {
            eprintln!("startup failed: {e}");
            std::process::exit(1);
        }
    }
}
