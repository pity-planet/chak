//! The bulge at an edge of the screen on Windows, under the pointer that touches it. A small clear page draws it; it lets
//! everything through and is only there while an edge is being touched. And the switches that make the Copilot key an Alt
//! and Caps Lock the key between Hangul and Latin.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::window::{Edge, Rect};
use ol_core::{parse_args, AppResult, Router};
use ol_platform_windows::frow::{self, Does};
use ol_platform_windows::push::{Place, Said, Zone};
use ol_platform_windows::{copilot, overlay};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "nub";
/// Along the edge and away from it, in points.
const LONG: f64 = 180.0;
const DEEP: f64 = 44.0;
const COPILOT: &str = "copilot_alt";
const CAPS: &str = "caps_hangul";
/// What each key of the upper row does, and whether the lock was turned on by this app and is to be turned back.
const ROW: &str = "key_row";
const LOCKED: &str = "key_row_locked";

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default)]
struct Row {
    on: bool,
    keys: Vec<String>,
}
impl Default for Row {
    fn default() -> Self {
        let keys = frow::printed().unwrap_or([Does::Itself; 12]).map(|d| d.name().to_owned()).into();
        Self { on: false, keys }
    }
}
fn row(app: &App) -> Row {
    app.store().setting(ROW).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
/// The row as it is wanted, and the lock with it. What this app has turned on it turns off again, also after an end that
/// came too soon for that.
fn refresh_row(app: &App) {
    let r = row(app);
    let on = r.on && !app.is_paused() && !app.demo;
    let mut keys = [Does::Itself; 12];
    for (to, name) in keys.iter_mut().zip(&r.keys) {
        *to = Does::named(name).unwrap_or(Does::Itself);
    }
    frow::set(on.then_some(keys), on.then(|| Arc::new(did) as Arc<dyn Fn(Does) + Send + Sync>));
    if app.demo {
        return;
    }
    let ours = wants(app, LOCKED);
    if on && frow::lock() == Some(false) && frow::set_lock(true) {
        let _ = app.store().set_setting(LOCKED, "1");
    } else if !on && ours && frow::set_lock(false) {
        let _ = app.store().set_setting(LOCKED, "0");
    }
}
static HANDLE: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
/// For what a key of the row shows.
pub fn know(app: &AppHandle) {
    let _ = HANDLE.set(app.clone());
}
fn did(d: Does) {
    match d {
        Does::Mic => {
            if let (Ok(silent), Some(app)) =
                (ol_platform_windows::actions::mic(|_| Ok(None), |_, _| Ok(())), HANDLE.get())
            {
                crate::media_keys::sign(app, if silent { "close" } else { "mic" }, None);
            }
        }
        Does::Screens => ol_platform_windows::keys_media::screens(),
        Does::Play => {
            let _ = ol_platform_windows::actions::media(false);
        }
        _ => {}
    }
}
/// When the app ends.
pub fn leave_row(app: &App) {
    if wants(app, LOCKED) && frow::set_lock(false) {
        let _ = app.store().set_setting(LOCKED, "0");
    }
}

static TURN: AtomicU64 = AtomicU64::new(0);
static AT_EDGE: Mutex<Option<(Rect, &'static str, f64)>> = Mutex::new(None);

fn anchored(screen: Rect, side: &str, along: f64, k: f64) -> Rect {
    let s = ol_platform_windows::attachment::visible_room(screen);
    let (long, deep) = (LONG * k, DEEP * k);
    match side {
        "left" => Rect::new(s.x, along - long / 2., deep, long),
        "right" => Rect::new(s.x + s.w - deep, along - long / 2., deep, long),
        _ => Rect::new(along - long / 2., s.y, long, deep),
    }
}
pub fn reanchor(app: &AppHandle, screens: &[ol_core::window::Display]) {
    let Some((screen, side, along)) = *AT_EDGE.lock().unwrap_or_else(PoisonError::into_inner) else { return };
    if let Some(h) = app.get_webview_window(LABEL).and_then(|w| w.hwnd().ok()) {
        if let Some(d) = screens.iter().find(|d| d.frame == screen) {
            let _ = overlay::put(h.0 as isize, anchored(screen, side, along, d.scale));
        } else {
            overlay::hide(h.0 as isize);
        }
    }
}
static NOW: Mutex<Value> = Mutex::new(Value::Null);

fn side(p: Place) -> &'static str {
    match p {
        Place::Side(Edge::Left) | Place::Corner(Edge::Left) => "left",
        Place::Side(Edge::Right) | Place::Corner(Edge::Right) => "right",
        Place::Top => "top",
    }
}
/// The page is made ahead of time, or the first touch would show nothing.
pub fn prepare(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let made = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#nub".into()))
        .title("Edge")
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
        if let Ok(h) = w.hwnd().map(|h| h.0 as isize) {
            let _ = app.run_on_main_thread(move || overlay::bare(h));
        }
    }
}
pub fn show(app: &AppHandle, z: &Zone, said: Said) {
    let Some(h) = app.get_webview_window(LABEL).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize) else { return };
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let share = match said {
        Said::Near { along, share } => {
            let at = anchored(z.screen, side(z.place), along, z.scale);
            // It stays where it came out; the pointer may tremble along the edge meanwhile.
            if !app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false)) {
                *AT_EDGE.lock().unwrap_or_else(PoisonError::into_inner) = Some((z.screen, side(z.place), along));
                let _ = overlay::put(h, at);
                let _ = overlay::show(h);
            }
            Some(share)
        }
        Said::Open | Said::Gone => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(600));
                if TURN.load(Ordering::SeqCst) == turn && app.get_webview_window(LABEL).is_some() {
                    *AT_EDGE.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    overlay::hide(h);
                }
            });
            None
        }
    };
    let v = json!({ "turn": turn, "side": side(z.place), "share": share, "reduce": crate::slide::reduce_motion(app) });
    *NOW.lock().unwrap_or_else(PoisonError::into_inner) = v.clone();
    app.state::<Arc<App>>().bus.publish("edge.nub", None, v);
}

/// Both keys have their new meaning while their switch is on and the app is not paused.
pub fn refresh_keys(app: &App) -> AppResult<()> {
    refresh_row(app);
    let on = !app.is_paused();
    copilot::set(on && wants(app, COPILOT), on && wants(app, CAPS))
}
fn wants(app: &App, key: &str) -> bool {
    app.store().setting(key).ok().flatten().as_deref() == Some("1")
}
fn keys(app: &App) -> Value {
    json!({ "alt": wants(app, COPILOT), "hangul": wants(app, CAPS), "row": row(app), "lock": frow::lock() })
}
pub fn register(r: &mut Router, app: &Arc<App>) {
    r.register(read("edge.nub"), |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(NOW.lock().unwrap_or_else(PoisonError::into_inner).clone())
    });
    let a = app.clone();
    r.register(read("keys.special"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(keys(&a))
    });
    let a = app.clone();
    r.register(write("keys.set_special"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            alt: Option<bool>,
            hangul: Option<bool>,
            row: Option<Row>,
        }
        let args = parse_args::<Args>(args)?;
        for (key, on) in [(COPILOT, args.alt), (CAPS, args.hangul)] {
            if let Some(on) = on {
                a.store().set_setting(key, if on { "1" } else { "0" })?;
            }
        }
        if let Some(r) = args.row {
            if r.keys.len() != 12 || r.keys.iter().any(|k| Does::named(k).is_none()) {
                return Err(ol_core::AppError::invalid("없는 기능입니다."));
            }
            a.store().set_setting(ROW, &json!(r).to_string())?;
        }
        refresh_keys(&a)?;
        Ok(keys(&a))
    });
}
