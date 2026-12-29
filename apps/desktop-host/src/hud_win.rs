//! The sign for the volume keys and for what is switched elsewhere, on Windows. As `hud.rs` on the Mac: a drop at the edge
//! of the screen, there for a moment. A small clear page draws it, and it lets everything through.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use ol_core::window::{Edge, Rect};
use ol_core::{parse_args, CommandSpec, ModuleId, Router};
use ol_platform_windows::hud::{self, Sign};
use ol_platform_windows::keys_media::Key;
use ol_platform_windows::overlay::{self, Spot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "hud";
const SIZE: (f64, f64) = (72.0, 260.0);
/// It stays 1.3 seconds and takes a little longer to go.
const GONE: Duration = Duration::from_millis(2000);

static TURN: AtomicU64 = AtomicU64::new(0);
static NOW: Mutex<Value> = Mutex::new(Value::Null);

/// A page that is hidden sleeps, and takes a tenth of a second to wake up. So this one is never hidden: while nothing is
/// said, no part of its window is there, and nothing of it is drawn.
fn clear(h: isize) {
    overlay::cut(h, &[Spot::Box(Rect::new(-9.0, -9.0, 1.0, 1.0))]);
}
fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(LABEL)?.hwnd().ok().map(|h| h.0 as isize)
}
/// The page is made ahead of time, so that the first press shows something as well.
pub fn prepare(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let made = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#hud".into()))
        .title("Sign")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .on_navigation(crate::shell::own_page)
        .build();
    if let Ok(w) = made {
        let _ = w.set_ignore_cursor_events(true);
        if let Some(h) = handle(app) {
            let _ = app.run_on_main_thread(move || {
                overlay::bare(h);
                clear(h);
                let _ = overlay::show(h);
            });
        }
    }
}
fn show(app: &AppHandle, screen: Rect, edge: Edge, sign: Sign, reduce: bool) {
    prepare(app);
    let Some(h) = handle(app) else { return };
    let displays = app.state::<Arc<App>>().platform.list_displays().unwrap_or_default();
    let k = displays.iter().find(|d| d.frame == screen).map_or(1.0, |d| d.scale);
    let (w, tall) = (SIZE.0 * k, SIZE.1 * k);
    let x = if edge == Edge::Left { screen.x } else { screen.x + screen.w - w };
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let mut v = json!({ "turn": turn, "side": edge, "reduce": reduce });
    match sign {
        Sign::Level(level, end) => (v["level"], v["end"]) = (json!(level), json!(end)),
        Sign::Picture(icon, number) => (v["icon"], v["number"]) = (json!(icon), json!(number)),
    }
    let _ = overlay::put(h, Rect::new(x, screen.y + (screen.h - tall) / 2.0, w, tall));
    overlay::whole(h);
    let _ = overlay::show(h);
    *NOW.lock().unwrap_or_else(PoisonError::into_inner) = v.clone();
    app.state::<Arc<App>>().bus.publish("hud.show", None, v);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(GONE);
        if TURN.load(Ordering::SeqCst) == turn && handle(&app).is_some() {
            clear(h);
        }
    });
}
pub fn listen(app: &AppHandle) {
    let h = app.clone();
    hud::listen(Arc::new(move |screen, edge, sign, reduce| show(&h, screen, edge, sign, reduce)));
}
pub fn register(r: &mut Router, handle_: &AppHandle) {
    r.register(read("hud.now"), |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(NOW.lock().unwrap_or_else(PoisonError::into_inner).clone())
    });
    // As a key for the brightness, for a chord of the person's own.
    let h = handle_.clone();
    let spec = CommandSpec { sources: UI_AND_HOTKEY, module: Some(ModuleId::System), ..write("brightness.step") };
    r.register(spec, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            up: bool,
        }
        let up = parse_args::<Args>(args)?.up;
        crate::media_keys::press_once(&h, if up { Key::BrightnessUp } else { Key::BrightnessDown })?;
        Ok(Value::Null)
    });
}
