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
struct Anchor {
    handle: isize,
    screen: Rect,
    side: &'static str,
    along: f64,
    scale: f64,
    area: Rect,
}
static AT_EDGE: Mutex<Option<Anchor>> = Mutex::new(None);
pub fn follow() {
    let Ok(guard) = AT_EDGE.try_lock() else { return };
    if let Some(edge) = guard.as_ref() {
        let _ = overlay::put(edge.handle, anchored(edge));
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
    TRIAL.lock().unwrap_or_else(PoisonError::into_inner).take();
    copilot::shutdown();
    if wants(app, LOCKED) && frow::set_lock(false) {
        let _ = app.store().set_setting(LOCKED, "0");
    }
}

static TURN: AtomicU64 = AtomicU64::new(0);
fn anchored(edge: &Anchor) -> Rect {
    let s = ol_platform_windows::veil::attached(edge.screen, edge.area);
    let (side, along, k) = (edge.side, edge.along, edge.scale);
    let (long, deep) = (LONG * k, DEEP * k);
    match side {
        "left" => Rect::new(s.x, along - long / 2., deep, long),
        "right" => Rect::new(s.x + s.w - deep, along - long / 2., deep, long),
        _ => Rect::new(along - long / 2., s.y, long, deep),
    }
}
pub fn reanchor(_app: &AppHandle, screens: &[ol_core::window::Display]) {
    let mut state = AT_EDGE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(edge) = state.as_mut() else { return };
    if let Some(d) = screens.iter().find(|d| d.frame == edge.screen) {
        edge.scale = d.scale;
        edge.area = d.work_area;
        let _ = overlay::put(edge.handle, anchored(edge));
    } else {
        overlay::hide(edge.handle);
        *state = None;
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
            // It stays where it came out; the pointer may tremble along the edge meanwhile.
            if !app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false)) {
                *AT_EDGE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Anchor {
                    handle: h,
                    screen: z.screen,
                    side: side(z.place),
                    along,
                    scale: z.scale,
                    area: ol_platform_windows::attachment::visible_room(z.screen),
                });
                follow();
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

const MAP: &str = "key_pairs";
type Pair = copilot::Pair;
const QUICK_ALT: Pair = (copilot::COPILOT, copilot::ALT);
const QUICK_HANGUL: Pair = (copilot::CAPS, copilot::HANGUL);

fn saved(app: &App) -> AppResult<Vec<Pair>> {
    let db = app.store();
    if let Some(value) = db.setting(MAP)? {
        let pairs: Vec<Pair> =
            serde_json::from_str(&value).map_err(|_| ol_core::AppError::invalid("키 목록을 읽지 못했습니다."))?;
        copilot::check(&pairs)?;
        return Ok(pairs);
    }
    let mut pairs = vec![];
    for (key, pair) in [(COPILOT, QUICK_ALT), (CAPS, QUICK_HANGUL)] {
        if db.setting(key)?.as_deref() == Some("1") {
            pairs.push(pair)
        }
    }
    Ok(pairs)
}

struct Trial {
    id: u64,
    until: std::time::Instant,
    pairs: Vec<Pair>,
}
static TRIAL: Mutex<Option<Trial>> = Mutex::new(None);
static SERIAL: AtomicU64 = AtomicU64::new(0);
fn apply(app: &App, pairs: Vec<Pair>, capture: bool) -> AppResult<()> {
    if app.is_paused() || app.platform.is_locked() {
        if capture {
            return Err(ol_core::AppError::invalid("일시 정지나 잠금을 먼저 풀어 주세요."));
        }
        return copilot::set(vec![], false);
    }
    copilot::set(pairs, capture)
}

pub fn refresh_keys(app: &App) -> AppResult<()> {
    refresh_row(app);
    let mut trial = TRIAL.lock().unwrap_or_else(PoisonError::into_inner);
    *trial = None;
    if app.is_paused() {
        return copilot::set(vec![], false);
    }
    apply(app, saved(app)?, false)
}

pub fn session(locked: bool) {
    copilot::lock(locked);
    if locked {
        TRIAL.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

fn wants(app: &App, key: &str) -> bool {
    app.store().setting(key).ok().flatten().as_deref() == Some("1")
}

fn keys(app: &App) -> AppResult<Value> {
    let pairs = saved(app)?;
    Ok(json!({
        "alt": pairs.contains(&QUICK_ALT),
        "hangul": pairs.contains(&QUICK_HANGUL),
        "pairs": pairs.into_iter().filter(|p| ![QUICK_ALT, QUICK_HANGUL].contains(p)).collect::<Vec<_>>(),
        "row": row(app),
        "lock": frow::lock()
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    Capture,
    Cancel,
    Add(Pair),
    Remove(u16),
    Keep(u64),
    Off,
}

fn change(app: &App, change: Change) -> AppResult<Value> {
    let mut trial = TRIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let mut pairs = if matches!(change, Change::Off) {
        // The emergency button must work even with unreadable settings.
        *trial = None;
        copilot::set(vec![], false)?;
        vec![]
    } else {
        saved(app)?
    };
    match change {
        Change::Capture => {
            *trial = None;
            apply(app, pairs, true)?;
            return Ok(Value::Null);
        }
        Change::Cancel => {
            *trial = None;
            apply(app, pairs, false)?;
            return Ok(Value::Null);
        }
        Change::Add(pair) => {
            if app.is_paused() || app.platform.is_locked() {
                return Err(ol_core::AppError::invalid("일시 정지나 잠금을 먼저 풀어 주세요."));
            }
            let original = pairs.clone();
            pairs.push(pair);
            copilot::check(&pairs)?;
            apply(app, pairs.clone(), false)?;
            let id = SERIAL.fetch_add(1, Ordering::Relaxed) + 1;
            let until = std::time::Instant::now() + Duration::from_secs(10);
            *trial = Some(Trial { id, until, pairs });
            std::thread::spawn(move || {
                std::thread::sleep(until.saturating_duration_since(std::time::Instant::now()));
                let mut trial = TRIAL.lock().unwrap_or_else(PoisonError::into_inner);
                if trial.as_ref().is_some_and(|t| t.id == id) {
                    trial.take();
                    let _ = copilot::set(original, false);
                }
            });
            return Ok(json!(id));
        }
        Change::Keep(id) => {
            let Some(t) = trial.as_ref().filter(|t| t.id == id && std::time::Instant::now() < t.until) else {
                return Err(ol_core::AppError::invalid("시험 시간이 끝나 원래대로 돌아갔습니다."));
            };
            pairs = t.pairs.clone();
        }
        Change::Remove(key) => pairs.retain(|p| p.0 != key),
        Change::Off => {}
    }
    {
        // The phone also reads the old switches directly.
        let db = app.store();
        db.set_setting(MAP, &json!(pairs).to_string())?;
        for (key, pair) in [(COPILOT, QUICK_ALT), (CAPS, QUICK_HANGUL)] {
            db.set_setting(key, if pairs.contains(&pair) { "1" } else { "0" })?;
        }
    }
    *trial = None;
    apply(app, pairs, false)?;
    keys(app)
}

pub fn register(r: &mut Router, app: &Arc<App>) {
    app.bus.subscribe(|event| {
        if event.kind == "iphone.drive" {
            let _ = copilot::driving(event.payload["on"] == true);
        }
    });
    r.register(read("edge.nub"), |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(NOW.lock().unwrap_or_else(PoisonError::into_inner).clone())
    });
    let a = app.clone();
    r.register(read("keys.special"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Query {
            poll: Option<bool>,
        }
        if parse_args::<Query>(args)?.poll == Some(true) {
            return Ok(json!(copilot::picked()));
        }
        keys(&a)
    });
    let a = app.clone();
    r.register(write("keys.set_special"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            change: Option<Change>,
            row: Option<Row>,
        }
        let args = parse_args::<Args>(args)?;
        if let Some(c) = args.change {
            return change(&a, c);
        }
        if let Some(r) = args.row {
            if r.keys.len() != 12 || r.keys.iter().any(|k| Does::named(k).is_none()) {
                return Err(ol_core::AppError::invalid("없는 기능입니다."));
            }
            a.store().set_setting(ROW, &json!(r).to_string())?;
        }
        refresh_row(&a);
        keys(&a)
    });
}
