//! The Dock with widgets on Windows. The same page, tiles, cards and commands as in `bar.rs`; what the Mac's window server
//! moves there, the page moves here (`look/liquid.ts`). Windows has no Dock of its own that this one could take the place
//! of: the taskbar stays what it is, and the tile of the system Dock holds the favourites and the running apps.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use crate::menu::{line, rule, Line};
use crate::window_commands::DOCK_KEY;
use ol_core::window::{Rect, WindowInfo};
use ol_core::{parse_args, AppError, AppResult, ModuleId, Router};
use ol_platform_windows::overlay::{self, Spot};
use ol_platform_windows::tint::{self, Look};
use ol_platform_windows::{clipboard, dock, taskbar};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const KEY: &str = "bar";
const MOVED: &str = "bar_top_moved";
const SHELF: &str = "shelf";
const HEIGHT: f64 = 66.0;
/// Room at both ends for the hollows, in points.
const END: f64 = 31.0;
const LOOK: Duration = Duration::from_millis(66);
/// Until it is back in the edge.
const BACK: Duration = Duration::from_millis(300);
const MOST: usize = 24;

/// Every tile there is. The page draws them; the host only keeps which and in what order.
const WIDGETS: &[&str] = &[
    "over", "gauges", "calendar", "battery", "clock", "weather", "photo", "today", "focus", "pomodoro", "sound",
    "media", "cpu", "memory", "network", "heat", "busy", "dock", "line", "memo", "calc", "files", "shots", "projects",
    "runs",
];
/// Tiles that unfold into a card, and how large the card is.
const CARDS: &[(&str, (f64, f64))] = &[
    ("files", (360., 360.)),
    ("shots", (360., 400.)),
    ("projects", (310., 340.)),
    ("runs", (310., 340.)),
    ("memo", (290.0, 296.0)),
    ("calc", (268.0, 392.0)),
    ("calendar", (336.0, 448.0)),
    ("weather", (332.0, 360.0)),
    ("clock", (300.0, 408.0)),
    ("media", (330.0, 452.0)),
];
const CLOCKS: &[&str] = &["led", "round", "plain"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LookName {
    Original,
    Shades,
    Marks,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    /// Only the icons, in one colour and on nothing.
    Plain,
    Widgets,
}

/// What waits behind the middle of the upper edge.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Top {
    Now,
    /// At once, without a page in between.
    #[default]
    Search,
    Notices,
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub top: Top,
    on: bool,
    kind: Kind,
    look: LookName,
    /// `#rrggbb`
    color: String,
    widgets: Vec<String>,
    clock: String,
    auto_hide: bool,
    /// Comes over an app that fills the whole screen, too.
    over_full: bool,
    /// The user's own order of the apps. What is not in it stands behind.
    order: Vec<String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            top: Top::Search,
            on: false,
            kind: Kind::Widgets,
            look: LookName::Marks,
            color: "#f2f2f5".into(),
            widgets: ["files", "shots", "projects", "line", "media", "memo", "calc", "clock", "calendar"]
                .map(String::from)
                .into(),
            clock: "led".into(),
            auto_hide: true,
            over_full: true,
            order: Vec::new(),
        }
    }
}
impl Prefs {
    /// With what only the Mac can choose, so that the pages read one shape.
    fn value(&self) -> Value {
        let mut v = json!(self);
        v["keep"] = json!(true);
        v["conflict"] = json!(taskbar::get().edge == 3);
        v
    }
}
fn rgb(s: &str) -> AppResult<[u8; 3]> {
    let bad = || AppError::invalid("색은 #rrggbb 형식이어야 합니다.");
    let hex =
        s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
/// An icon in the colour the person chose.
fn tinted(png: &[u8], look: Look) -> AppResult<Vec<u8>> {
    let bad = || AppError::internal("아이콘을 그리지 못했습니다.");
    let image = image::load_from_memory(png).map_err(|_| bad())?.to_rgba8();
    let side = image.width().min(image.height());
    let mut image = image::imageops::crop_imm(&image, 0, 0, side, side).to_image();
    let part = |v: u8, a: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
    for p in image.pixels_mut() {
        let a = p.0[3];
        p.0 = [part(p.0[0], a), part(p.0[1], a), part(p.0[2], a), a];
    }
    tint::apply(&mut image, side as usize, look);
    for p in image.pixels_mut() {
        let a = u32::from(p.0[3].max(1));
        let [r, g, b, _] = p.0.map(|v| (u32::from(v) * 255 / a).min(255) as u8);
        p.0 = [r, g, b, p.0[3]];
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).map_err(|_| bad())?;
    Ok(out.into_inner())
}
/// Names of apps, each once.
fn is_order(list: &[String]) -> bool {
    let mut once = std::collections::HashSet::new();
    list.len() <= 200 && list.iter().all(|k| !k.is_empty() && k.len() <= 600 && once.insert(k))
}

#[derive(Default)]
struct Talk {
    ready: bool,
    turn: u64,
    now: Value,
}
pub struct Bar {
    prefs: Mutex<Prefs>,
    /// One change at a time.
    changing: Mutex<()>,
    /// Raised with every start and end of the thread that looks for the pointer.
    turn: AtomicU64,
    visible: AtomicBool,
    /// A menu is open or something is being carried.
    menu: AtomicBool,
    hold: AtomicBool,
    /// Width and height the page asked for, once it has measured its tiles.
    size: Mutex<(f64, f64)>,
    tray: Mutex<Tray>,
    /// Running apps in the order they were first seen, so that none jumps, and what was last listed.
    seen: Mutex<Vec<String>>,
    listed: Mutex<Vec<(String, String)>>,
    talk: Mutex<Talk>,
    heard: Condvar,
}
fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Bar {
    pub fn load(app: &App) -> AppResult<Self> {
        let mut prefs: Prefs =
            app.store().setting(KEY)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        migrate_tiles(&mut prefs.widgets);
        // The page of the music was behind the upper edge before the search was, and was saved along with other choices.
        // Moved over once; whoever chooses it again keeps it.
        if app.store().setting(MOVED)?.is_none() {
            if prefs.top == Top::Now {
                prefs.top = Top::Search;
                app.store().set_setting(KEY, &json!(prefs).to_string())?;
            }
            app.store().set_setting(MOVED, "1")?;
        }
        Ok(Self {
            prefs: Mutex::new(prefs),
            changing: Mutex::default(),
            turn: AtomicU64::new(0),
            visible: AtomicBool::new(false),
            menu: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            size: Mutex::new((700.0, HEIGHT)),
            tray: Mutex::default(),
            seen: Mutex::default(),
            listed: Mutex::default(),
            talk: Mutex::default(),
            heard: Condvar::new(),
        })
    }
    pub fn prefs(&self) -> Prefs {
        held(&self.prefs).clone()
    }
}

fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(SHELF)?.hwnd().ok().map(|h| h.0 as isize)
}
/// Where it stands on the main screen, the scale there and the room for the tiles in points.
static FOOT: std::sync::Mutex<Option<(isize, Rect, Rect, Rect)>> = std::sync::Mutex::new(None);
pub fn follow() {
    let Ok(mut guard) = FOOT.try_lock() else { return };
    if let Some((h, frame, work, old)) = guard.as_mut() {
        let room = ol_platform_windows::veil::attached(*frame, *work);
        let mut at = *old;
        at.x = (room.x + (room.w - at.w) / 2.).round();
        at.y = room.y + room.h - at.h;
        if *old != at && overlay::put(*h, at).is_ok() {
            *old = at
        }
    }
}
fn place(app: &AppHandle) -> AppResult<(Rect, f64, f64)> {
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    let d = displays.iter().find(|d| d.primary).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
    let d = ol_platform_windows::attachment::attached(d.clone());
    let usable = ol_platform_windows::veil::attached(d.frame, d.work_area);
    let (k, room) = (d.scale, usable.w / d.scale - 16.0);
    let (w, h) = *held(&app.state::<Bar>().size);
    let w = w.clamp(120.0, room - 2.0 * END) + 2.0 * END;
    // A taskbar that stays below keeps its place; one that hides there does not count.
    let foot = usable.y + usable.h;
    let (w, h) = ((w * k).round(), (h * k).round());
    let at = Rect::new((usable.x + (usable.w - w) / 2.).round(), foot - h, w, h);
    if let Some(id) = handle(app) {
        *held(&FOOT) = Some((id, d.frame, d.work_area, at));
    }
    Ok((at, k, room - 2. * END))
}
fn put(h: isize, at: Rect, k: f64) -> AppResult<()> {
    overlay::put(h, at)?;
    // The hollows reach out only at the foot; beside the form above them the pointer goes through.
    let e = (END - 1.0) * k;
    overlay::cut(
        h,
        &[Spot::Box(Rect::new(e, 0.0, at.w - 2.0 * e, at.h)), Spot::Box(Rect::new(0.0, at.h - END * k, at.w, END * k))],
    );
    Ok(())
}
fn stands(app: &AppHandle, p: &Prefs) -> bool {
    let state = app.state::<Arc<App>>();
    p.on && !state.is_paused() && state.is_enabled(ModuleId::Window)
}

/// What the page is told to do, and when it asks for it.
fn tell(app: &AppHandle, way: &str, at: Rect, k: f64, fresh: bool) {
    let flow = {
        let bar = app.state::<Bar>();
        let mut t = held(&bar.talk);
        t.turn += 1;
        t.now = json!({
            "turn": t.turn, "way": way, "kind": "dock", "edge": null, "w": at.w / k, "h": at.h / k, "page": SHELF,
            "fresh": fresh, "whole": false, "reduce": crate::slide::reduce_motion(app),
        });
        t.now.clone()
    };
    app.state::<Arc<App>>().bus.publish("shelf.flow", None, flow);
}
fn seen(app: &AppHandle, visible: bool) {
    if app.state::<Bar>().visible.swap(visible, Ordering::SeqCst) != visible {
        app.state::<Arc<App>>().bus.publish("shelf.visibility", None, json!({ "visible": visible }));
    }
}
pub fn reanchor(app: &AppHandle) {
    if app.state::<Bar>().visible.load(Ordering::SeqCst) {
        if let (Some(h), Ok((at, k, _))) = (handle(app), place(app)) {
            let _ = put(h, at, k);
            tell(app, "come", at, k, false);
        }
    }
}
fn rise(app: &AppHandle) -> AppResult<Rect> {
    let (at, k, _) = place(app)?;
    if let Some(h) = handle(app) {
        // One that is still on its way down turns around where it is.
        let fresh = !app.get_webview_window(SHELF).is_some_and(|w| w.is_visible().unwrap_or(false));
        put(h, at, k)?;
        overlay::show(h)?;
        seen(app, true);
        tell(app, "come", at, k, fresh);
    }
    Ok(at)
}
fn sink(app: &AppHandle, at_once: bool) {
    let bar = app.state::<Bar>();
    let Some(h) = handle(app).filter(|_| bar.visible.load(Ordering::SeqCst)) else { return };
    if let (Ok((at, k, _)), false) = (place(app), at_once) {
        tell(app, "go", at, k, false);
    }
    seen(app, false);
    if !at_once {
        std::thread::sleep(BACK);
    }
    if !bar.visible.load(Ordering::SeqCst) {
        overlay::hide(h);
    }
}
fn build(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(SHELF).is_none() {
        let ui = |_| AppError::internal("Dock을 만들지 못했습니다. 다시 시도하세요.");
        *held(&app.state::<Bar>().talk) = Talk::default();
        WebviewWindowBuilder::new(app, SHELF, WebviewUrl::App("index.html#shelf".into()))
            .title("Shelf")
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
            .build()
            .map_err(ui)?;
        if let Some(h) = handle(app) {
            app.run_on_main_thread(move || overlay::bare(h)).map_err(ui)?;
        }
    }
    // A clear window without its page would only swallow clicks.
    let bar = app.state::<Bar>();
    let t = held(&bar.talk);
    let _ = bar.heard.wait_timeout_while(t, Duration::from_millis(4000), |t| !t.ready);
    Ok(())
}
/// Lets it come and go for as long as nothing about it changes.
fn watch(app: &AppHandle, turn: u64) {
    let bar = app.state::<Bar>();
    let mut watch = dock::Watch::default();
    let (mut at, mut k) = place(app).map_or((Rect::new(0.0, 0.0, 0.0, 0.0), 1.0), |(at, k, _)| (at, k));
    // What changes seldom is asked seldom: whether something fills the screen, and where the Dock belongs. A change of
    // the screens begins all of this anew.
    let (mut rounds, mut full) = (0u32, false);
    while bar.turn.load(Ordering::SeqCst) == turn {
        let p = bar.prefs();
        let seldom = rounds % 12 == 0;
        rounds = rounds.wrapping_add(1);
        if seldom {
            full = dock::full();
        }
        let busy = bar.menu.load(Ordering::SeqCst)
            || bar.hold.load(Ordering::SeqCst)
            || crate::slide::tile_is_open(app)
            || overlay::pressed() && bar.visible.load(Ordering::SeqCst);
        // It hides by itself where the person wants that, and always over an app that fills the screen.
        let shown = if p.auto_hide || full {
            watch.look(at, 8.0 * k, busy, p.over_full)
        } else {
            watch = dock::Watch::default();
            true
        };
        if shown != bar.visible.load(Ordering::SeqCst) {
            if shown {
                if let Ok(now) = rise(app) {
                    at = now;
                }
            } else {
                sink(app, false);
            }
        }
        if let Some((now, scale, _)) = seldom.then(|| place(app).ok()).flatten() {
            (at, k) = (now, scale);
        }
        // One that always stands only has to make room now and then.
        std::thread::sleep(if p.auto_hide || full { LOOK } else { LOOK * 4 });
    }
}

/// Brings what is on screen in line with the settings, the module switch and pause.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    let bar = app.state::<Bar>();
    let _one = held(&bar.changing);
    let turn = bar.turn.fetch_add(1, Ordering::SeqCst) + 1;
    if stands(app, &bar.prefs()) {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = build(&app) {
                eprintln!("shelf: {}", e.message);
                return;
            }
            watch(&app, turn);
        });
        return Ok(());
    }
    if crate::slide::tile_is_open(app) {
        let _ = crate::slide::hide(app);
    }
    sink(app, true);
    if let Some(w) = app.get_webview_window(SHELF) {
        let _ = w.destroy();
    }
    Ok(())
}
pub fn stop(app: &AppHandle) {
    held(&FOOT).take();
    if let Some(bar) = app.try_state::<Bar>() {
        bar.turn.fetch_add(1, Ordering::SeqCst);
    }
}
/// Another app is in front.
pub fn front_changed(app: &AppHandle) {
    if app.state::<Bar>().visible.load(Ordering::SeqCst) {
        app.state::<Arc<App>>().bus.publish("shelf.items", None, Value::Null);
    }
}

// ---- the apps

fn favourites(app: &App) -> Vec<String> {
    let saved = app.store().setting(DOCK_KEY).ok().flatten();
    saved.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
/// Favourites first, then what else is running, each where it was before.
fn arrange(favourites: &[String], running: &[String], order: &mut Vec<String>) -> Vec<String> {
    order.retain(|id| running.contains(id));
    for id in running {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    let rest = order.iter().filter(|id| !favourites.contains(id));
    favourites.iter().chain(rest).take(MOST).cloned().collect()
}
fn items(app: &App, bar: &Bar) -> AppResult<Value> {
    let windows = app.platform.list_windows()?;
    let mut running: Vec<String> = Vec::new();
    for w in &windows {
        if !running.contains(&w.app_id) {
            running.push(w.app_id.clone());
        }
    }
    let ids = arrange(&favourites(app), &running, &mut held(&bar.seen));
    // Asking for every installed app takes a while, and is only needed for the name of one that is not running.
    let all = if ids.iter().all(|id| running.contains(id)) { vec![] } else { app.platform.list_apps()? };
    let list: Vec<(String, String)> = ids
        .into_iter()
        .filter_map(|id| {
            let own = windows.iter().find(|w| w.app_id == id).map(|w| w.app_name.clone());
            let name = own.or_else(|| all.iter().find(|a| a.id == id).map(|a| a.name.clone()))?;
            Some((id, name))
        })
        .collect();
    let out = list.iter().map(|(id, name)| {
        json!({ "kind": "app", "name": name, "appId": id, "running": running.contains(id), "badge": null })
    });
    let out = Value::Array(out.collect());
    *held(&bar.listed) = list;
    Ok(out)
}
#[derive(Debug, PartialEq)]
enum Step<'a> {
    Launch,
    Minimize(&'a str),
    Activate(&'a str),
}
/// What a press on an app does. `windows` are those of the app, the one used last first.
fn step<'a>(windows: &'a [WindowInfo], front: Option<&str>) -> Step<'a> {
    // One that was put away stays the last in front for a while.
    let own = front.is_some_and(|f| windows.iter().any(|w| w.id == f && !w.minimized));
    match windows {
        [] => Step::Launch,
        [one] if own => Step::Minimize(&one.id),
        // From one to the next; the last one is the one not seen for longest.
        [.., last] if own => Step::Activate(&last.id),
        [first, ..] => Step::Activate(&first.id),
    }
}
fn open(h: &AppHandle, app: &App, id: &str) -> AppResult<()> {
    let windows = app.platform.windows_of(id)?;
    let front = app.platform.foreground_window().ok().flatten().map(|w| w.id);
    match step(&windows, front.as_deref()) {
        Step::Minimize(w) => dock::minimize(w),
        Step::Activate(w) => app.platform.activate_window(w),
        // The question is on the screen now; its answer opens the app.
        Step::Launch if crate::focus::asks_first(h, id) => Ok(()),
        Step::Launch => {
            app.platform.launch_app(id)?;
            crate::system_commands::remember_app(app, id)
        }
    }
}
fn choose(h: &AppHandle, lines: &[Line]) -> Option<String> {
    let bar = h.state::<Bar>();
    bar.menu.store(true, Ordering::SeqCst);
    let chosen = crate::menu::ask(h, lines);
    bar.menu.store(false, Ordering::SeqCst);
    chosen
}
/// The menu of an app in the Dock, with the lines it has on the Mac.
fn menu(h: &AppHandle, app: &App, id: &str) -> AppResult<()> {
    let file = dock::file_of(id);
    let mut lines = vec![
        line("open", "열기"),
        line("float", "Slide Over로 열기"),
        // Apps of the Store lie in a folder that Windows shows to nobody.
        line("reveal", "탐색기에서 보기").off(file.is_none()),
    ];
    if !app.platform.windows_of(id)?.is_empty() {
        lines.extend([rule(), line("hide", "가리기"), line("quit", "종료")]);
    }
    let Some(what) = choose(h, &lines) else { return Ok(()) };
    // Some time has passed since.
    let windows = || app.platform.windows_of(id);
    match (what.as_str(), file) {
        ("open", _) => open(h, app, id),
        ("float", _) => {
            crate::commands::run_in_background(h, "over.open_app", json!({ "id": id }));
            Ok(())
        }
        ("reveal", Some(file)) => app.platform.reveal(&file),
        ("hide", _) => windows()?.iter().filter(|w| !w.minimized).try_for_each(|w| dock::minimize(&w.id)),
        // Each window asks for itself whether something is to be saved.
        ("quit", _) => windows()?.iter().try_for_each(|w| app.platform.close_window(&w.id)),
        _ => Ok(()),
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("bar.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(h.state::<Bar>().prefs().value())
    });
    let on = |s: ol_core::CommandSpec| ol_core::CommandSpec {
        module: Some(ModuleId::Window),
        allowed_when_paused: false,
        ..s
    };
    let h = handle.clone();
    r.register(on(write("bar.set")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            top: Option<Top>,
            on: Option<bool>,
            kind: Option<Kind>,
            look: Option<LookName>,
            color: Option<String>,
            widgets: Option<Vec<String>>,
            clock: Option<String>,
            auto_hide: Option<bool>,
            over_full: Option<bool>,
            order: Option<Vec<String>>,
        }
        let a: Args = parse_args(args)?;
        if let Some(c) = &a.color {
            rgb(c)?;
        }
        if let Some(w) = &a.widgets {
            // Lines may repeat; every tile stands there once.
            let mut once = std::collections::HashSet::new();
            let known = |t: &String| WIDGETS.contains(&t.as_str()) && (t == "line" || once.insert(t.clone()));
            if w.len() > 42 || !w.iter().all(known) {
                return Err(AppError::invalid("위젯 목록이 올바르지 않습니다."));
            }
        }
        if a.order.as_ref().is_some_and(|o| !is_order(o)) {
            return Err(AppError::invalid("앱 순서가 올바르지 않습니다."));
        }
        if a.clock.as_ref().is_some_and(|c| !CLOCKS.contains(&c.as_str())) {
            return Err(AppError::invalid("사용할 수 없는 시계 모양입니다."));
        }
        let (bar, state) = (h.state::<Bar>(), h.state::<Arc<App>>());
        let before = bar.prefs();
        let next = Prefs {
            top: a.top.unwrap_or(before.top),
            on: a.on.unwrap_or(before.on),
            kind: a.kind.unwrap_or(before.kind),
            look: a.look.unwrap_or(before.look),
            color: a.color.unwrap_or_else(|| before.color.clone()),
            widgets: a.widgets.unwrap_or_else(|| before.widgets.clone()),
            clock: a.clock.unwrap_or_else(|| before.clock.clone()),
            auto_hide: a.auto_hide.unwrap_or(before.auto_hide),
            over_full: a.over_full.unwrap_or(before.over_full),
            order: a.order.unwrap_or_else(|| before.order.clone()),
        };
        let text = serde_json::to_string(&next).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        state.store().set_setting(KEY, &text)?;
        let turns = next.on != before.on;
        *held(&bar.prefs) = next.clone();
        // What is in it changes on the page alone.
        if turns {
            refresh(&h)?;
        }
        if next.top != before.top {
            let _ = crate::slide::refresh_edges(&h);
        }
        let value = next.value();
        state.bus.publish("bar.changed", Some(ctx.request_id), value.clone());
        Ok(value)
    });
    register_tray(r, handle, on);

    let h = handle.clone();
    r.register(on(read("shelf.flow")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let bar = h.state::<Bar>();
        let mut t = held(&bar.talk);
        t.ready = true;
        let now = t.now.clone();
        drop(t);
        bar.heard.notify_all();
        Ok(now)
    });
    let h = handle.clone();
    r.register(on(read("shelf.fit")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            width: f64,
            height: f64,
            target: Option<[f64; 4]>,
        }
        let Args { width, height, target } = parse_args(args)?;
        if !(50.0..=8000.0).contains(&width) || !(20.0..=HEIGHT).contains(&height) {
            return Err(AppError::invalid("폭이 올바르지 않습니다."));
        }
        let bar = h.state::<Bar>();
        held(&bar.tray).target = target;
        let old = std::mem::replace(&mut *held(&bar.size), (width, height));
        let changed = (old.0 - width).abs() > 0.5 || (old.1 - height).abs() > 0.5;
        let (at, k, room) = place(&h)?;
        let visible = bar.visible.load(Ordering::SeqCst);
        if let Some(w) = crate::bar::handle(&h).filter(|_| changed && visible) {
            put(w, at, k)?;
            tell(&h, "come", at, k, false);
        }
        Ok(json!({ "visible": visible, "room": room }))
    });
    let h = handle.clone();
    r.register(on(read("shelf.items")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let bar = h.state::<Bar>();
        if !bar.visible.load(Ordering::SeqCst) {
            return Ok(json!([]));
        }
        items(&h.state::<Arc<App>>(), &bar)
    });
    // The page asks for an app by its name itself, but for one that is drawn in a colour here.
    let h = handle.clone();
    r.register(on(read("shelf.icon")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            at: usize,
        }
        use base64::Engine;
        let at = parse_args::<Args>(args)?.at;
        let bar = h.state::<Bar>();
        let p = bar.prefs();
        let color = rgb(&p.color)?;
        let look = match p.look {
            LookName::Original => Look::Original,
            LookName::Shades => Look::Shades(color),
            LookName::Marks => Look::Marks(color),
        };
        let Some((id, _)) = held(&bar.listed).get(at).cloned() else { return Ok(Value::Null) };
        let png = tinted(&h.state::<Arc<App>>().platform.app_icon(&id, 104)?, look)?;
        Ok(json!(base64::engine::general_purpose::STANDARD.encode(png)))
    });
    let h = handle.clone();
    r.register(on(write("shelf.press")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            at: usize,
            name: String,
            what: String,
        }
        let a: Args = parse_args(args)?;
        let entry = held(&h.state::<Bar>().listed).get(a.at).cloned();
        let id = entry.filter(|e| e.1 == a.name).map(|e| e.0);
        let id = id.ok_or_else(|| AppError::invalid("Dock이 바뀌었습니다. 다시 누르세요."))?;
        let state = h.state::<Arc<App>>();
        match a.what.as_str() {
            "open" => open(&h, &state, &id)?,
            "float" => crate::commands::run_in_background(&h, "over.open_app", json!({ "id": id })),
            "menu" => menu(&h, &state, &id)?,
            _ => return Err(AppError::invalid("사용할 수 없습니다.")),
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(read("shelf.hold")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        h.state::<Bar>().hold.store(parse_args::<Args>(args)?.on, Ordering::SeqCst);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(read("shelf.menu")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = choose(&h, &[line("remove", "제거"), line("settings", "Dock 설정")]);
        if picked.as_deref() == Some("settings") {
            crate::shell::show(&h, Some("dock"))?;
        }
        Ok(json!({ "remove": picked.as_deref() == Some("remove") }))
    });
    let h = handle.clone();
    r.register(on(write("tile.open")), move |_, args| {
        /// The tile, in points of the window.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            tile: String,
            x: f64,
            y: f64,
            w: f64,
            h: f64,
        }
        let a: Args = parse_args(args)?;
        let size = CARDS.iter().find(|c| c.0 == a.tile).map(|c| c.1);
        let size = size.ok_or_else(|| AppError::invalid("펼칠 수 없는 위젯입니다."))?;
        let page = format!("tile-{}", a.tile);
        if crate::slide::tile_is_open(&h) && h.state::<crate::slide::Slide>().page() == page {
            crate::slide::hide(&h)?;
            return Ok(json!({ "open": false }));
        }
        if !h.state::<Bar>().visible.load(Ordering::SeqCst) {
            return Err(AppError::invalid("Dock이 꺼져 있습니다. 설정에서 켜세요."));
        }
        let (shelf, k, _) = place(&h)?;
        let spot = Rect::new(shelf.x + a.x * k, shelf.y + a.y * k, a.w * k, a.h * k);
        if !spot.is_valid() || spot.w > shelf.w + 1.0 || spot.h > shelf.h + 1.0 {
            return Err(AppError::invalid("위젯의 위치가 올바르지 않습니다."));
        }
        // The card stands on the flat part of the Dock, over its tile as far as that goes.
        let wide = (size.0 + 2.0 * END) * k;
        let (from, to) = (shelf.x + 44.0 * k, shelf.x + shelf.w - 44.0 * k);
        let x = (spot.x + spot.w / 2.0 - wide / 2.0).min(to - wide).max(from).round();
        crate::slide::set_tile_at(spot, (wide, size.1 * k), shelf.y, x);
        crate::slide::show(&h, Some(&page), true)?;
        Ok(json!({ "open": true, "width": size.0 }))
    });
    let h = handle.clone();
    r.register(on(read("shelf.load")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Arc<App>>().platform.load()))
    });
}

// ---- files that wait in it

#[derive(Default)]
struct Tray {
    target: Option<[f64; 4]>,
    files: Vec<PathBuf>,
    shots: Vec<PathBuf>,
}
impl Tray {
    fn put(&mut self, paths: &[PathBuf], x: f64, y: f64) -> bool {
        if !self.target.is_some_and(|[l, t, w, h]| x >= l && x < l + w && y >= t && y < t + h) {
            return false;
        }
        let before = self.files.len();
        for p in paths {
            if !self.files.contains(p) {
                self.files.push(p.clone())
            }
        }
        self.files.len() != before
    }
}
/// Files let go over the Dock, at a point of its window in pixels.
pub fn drop_files(h: &AppHandle, paths: &[PathBuf], x: f64, y: f64) {
    let app = h.state::<Arc<App>>();
    if app.is_paused() || !app.is_enabled(ModuleId::Window) {
        return;
    }
    let Ok((_, k, _)) = place(h) else { return };
    let count = {
        let bar = h.state::<Bar>();
        let mut tray = held(&bar.tray);
        tray.put(paths, x / k, y / k).then_some(tray.files.len())
    };
    if let Some(n) = count {
        app.bus.publish("tray.changed", None, json!(n));
    }
}
fn screenshot(p: &Path) -> bool {
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
        && ["Screenshot", "Screen Shot", "스크린샷", "화면 캡처"].iter().any(|s| name.starts_with(s))
}
fn recent(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            if !e.file_type().ok()?.is_file() || !screenshot(&e.path()) {
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, e.path()))
        })
        .collect();
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.into_iter().take(6).map(|(_, p)| p).collect()
}
/// A demo never looks into the folders of the person.
pub(crate) fn folder(app: &App) -> Option<PathBuf> {
    if app.demo {
        return std::env::var_os("OL_FIND_HOME").map(|h| Path::new(&h).join("Pictures").join("Screenshots"));
    }
    dock::screenshots()
}
fn picture(p: &Path, small: bool) -> AppResult<Vec<u8>> {
    let bad = || AppError::invalid("사진을 읽지 못했습니다.");
    let image = image::open(p).map_err(|_| bad())?;
    let image = if small { image.thumbnail(300, 170) } else { image };
    let mut buf = std::io::Cursor::new(Vec::new());
    image.write_to(&mut buf, image::ImageFormat::Png).map_err(|_| bad())?;
    Ok(buf.into_inner())
}
/// Puts files on the tile that holds some for later.
pub fn hold_files(h: &AppHandle, paths: &[PathBuf]) {
    let bar = h.state::<Bar>();
    let count = {
        let mut tray = held(&bar.tray);
        let new: Vec<_> = paths.iter().filter(|p| !tray.files.contains(p)).cloned().collect();
        tray.files.extend(new);
        tray.files.len()
    };
    h.state::<Arc<App>>().bus.publish("tray.changed", None, json!(count));
}
fn register_tray(r: &mut Router, handle: &AppHandle, on: impl Fn(ol_core::CommandSpec) -> ol_core::CommandSpec) {
    use base64::Engine;
    let h = handle.clone();
    r.register(on(read("tray.count")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(held(&h.state::<Bar>().tray).files.len()))
    });
    let h = handle.clone();
    r.register(on(read("tray.list")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            shots: bool,
        }
        let shots = parse_args::<Args>(args)?.shots;
        let bar = h.state::<Bar>();
        let paths = if shots {
            let paths = folder(&h.state::<Arc<App>>()).map(|d| recent(&d)).unwrap_or_default();
            held(&bar.tray).shots = paths.clone();
            paths
        } else {
            held(&bar.tray).files.clone()
        };
        let show = |p: &PathBuf| {
            let png = shots.then(|| picture(p, true).ok()).flatten();
            let data = png.map(|v| base64::engine::general_purpose::STANDARD.encode(v));
            json!({ "path": p, "image": data.map(|d| format!("data:image/png;base64,{d}")) })
        };
        Ok(json!(paths.iter().map(show).collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(on(write("tray.act")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            path: PathBuf,
            shots: bool,
            what: String,
        }
        let Args { path, shots, what } = parse_args(args)?;
        if what == "reveal" && path.as_os_str().is_empty() && shots {
            let folder = crate::shot::native::folder(&h)?;
            h.state::<Arc<App>>().platform.open_path(&folder)?;
            return Ok(json!(null));
        }
        let bar = h.state::<Bar>();
        let count = {
            let mut tray = held(&bar.tray);
            let list = if shots { &tray.shots } else { &tray.files };
            if what == "reveal" && path.as_os_str().is_empty() {
                let parent = list
                    .iter()
                    .find_map(|p| p.parent())
                    .map(std::path::Path::to_owned)
                    .ok_or_else(|| AppError::invalid("목록에 파일이 없습니다."))?;
                drop(tray);
                h.state::<Arc<App>>().platform.open_path(&parent)?;
                return Ok(json!(null));
            }
            if !list.iter().any(|p| p.as_os_str() == path.as_os_str()) {
                return Err(AppError::invalid("목록에 없습니다."));
            }
            if !shots && what == "remove" {
                tray.files.retain(|p| p != &path);
            }
            tray.files.len()
        };
        let app = h.state::<Arc<App>>();
        let copied = || AppError::invalid("파일을 복사하지 못했습니다.");
        match what.as_str() {
            "remove" if !shots => {
                app.bus.publish("tray.changed", None, json!(count));
            }
            "reveal" => return crate::shot::reveal_item(&app, &path),
            "open" => app.platform.open_path(&path)?,
            "copy" if shots => clipboard::set_picture(&picture(&path, false)?).ok_or_else(copied)?,
            "copy" => clipboard::set_files(&[path]).ok_or_else(copied)?,
            "drag" => {
                let w = h.get_webview_window("slide").and_then(|w| w.hwnd().ok()).map(|w| w.0 as isize);
                let w = w.ok_or_else(|| AppError::invalid("다시 끌어 주세요."))?;
                bar.hold.store(true, Ordering::SeqCst);
                let (tx, rx) = std::sync::mpsc::channel();
                let sent = h.run_on_main_thread(move || {
                    let _ = tx.send(dock::pull_file(w, &path));
                });
                let done = sent.ok().and_then(|()| rx.recv().ok());
                bar.hold.store(false, Ordering::SeqCst);
                done.unwrap_or_else(|| Err(AppError::invalid("다시 끌어 주세요.")))?;
            }
            "convert" if !shots && app.is_enabled(ModuleId::File) => {
                h.state::<Arc<crate::file_commands::Files>>().take(&[path]);
                crate::slide::show(&h, Some("drop"), true)?;
            }
            _ => return Err(AppError::invalid("사용할 수 없습니다.")),
        }
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }
    fn w(id: &str) -> WindowInfo {
        WindowInfo {
            id: id.into(),
            app_id: "a".into(),
            app_name: "A".into(),
            title: None,
            bounds: Rect::new(0.0, 0.0, 1.0, 1.0),
            display_id: None,
            minimized: false,
            focused: false,
            movable: true,
            resizable: true,
            fullscreen: false,
        }
    }
    #[test]
    fn apps_keep_their_place() {
        let mut order = Vec::new();
        assert_eq!(arrange(&s(&["f"]), &s(&["b", "a"]), &mut order), s(&["f", "b", "a"]));
        // The one in front comes first in the list of the system, and stays where it is here.
        assert_eq!(arrange(&s(&["f"]), &s(&["a", "c", "b"]), &mut order), s(&["f", "b", "a", "c"]));
        assert_eq!(arrange(&s(&["f"]), &s(&["f", "c"]), &mut order), s(&["f", "c"]), "a favourite stands there once");
    }
    #[test]
    fn a_press_opens_changes_or_puts_away() {
        let two = [w("1"), w("2")];
        assert_eq!(step(&[], None), Step::Launch);
        assert_eq!(step(&two[..1], Some("1")), Step::Minimize("1"));
        assert_eq!(step(&two[..1], Some("other")), Step::Activate("1"));
        assert_eq!(step(&two, Some("1")), Step::Activate("2"));
        assert_eq!(step(&two, None), Step::Activate("1"));
        let away = [WindowInfo { minimized: true, ..w("1") }];
        assert_eq!(step(&away, Some("1")), Step::Activate("1"), "it comes back, though it was in front last");
    }
    #[test]
    fn the_pages_get_the_shape_of_the_mac() {
        let v = Prefs::default().value();
        for key in [
            "on", "keep", "conflict", "top", "kind", "widgets", "clock", "look", "color", "autoHide", "overFull",
            "order",
        ] {
            assert!(!v[key].is_null(), "{key}");
        }
        assert!(Prefs::default().widgets.iter().all(|w| WIDGETS.contains(&w.as_str())));
        assert!(!is_order(&s(&["a", "a"])) && !is_order(&s(&[""])) && is_order(&s(&["a", "b"])));
    }
    #[test]
    fn an_icon_takes_the_colour() {
        let mut image = image::RgbaImage::from_pixel(40, 40, image::Rgba([20, 120, 250, 255]));
        for (x, y) in (14..26).flat_map(|x| (14..26).map(move |y| (x, y))) {
            image.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let look = Look::Marks(rgb("#ff8000").unwrap());
        let out = image::load_from_memory(&tinted(&png.into_inner(), look).unwrap()).unwrap().to_rgba8();
        let (mark, tile) = (out.get_pixel(20, 20).0, out.get_pixel(3, 20).0);
        assert!(mark[0] > 240 && mark[1].abs_diff(128) < 6 && mark[2] < 6 && mark[3] == 255, "{mark:?}");
        assert!(tile[0] < 70 && tile[3] < 220, "the tile lets the wallpaper through: {tile:?}");
        assert!(rgb("ff8000").is_err() && rgb("#gg0000").is_err());
    }
    #[test]
    fn files_are_kept_once_and_only_from_the_tile() {
        let mut t = Tray { target: Some([20., 5., 60., 50.]), ..Tray::default() };
        let paths = ["/a".into(), "/a".into(), "/b".into()];
        assert!(!t.put(&paths, 80., 10.));
        assert!(t.put(&paths, 20., 5.));
        assert!(!t.put(&paths, 21., 6.));
        assert_eq!(t.files.len(), 2);
    }
    #[test]
    fn only_the_newest_screenshots() {
        use std::time::{Duration, UNIX_EPOCH};
        let dir = tempfile::tempdir().unwrap();
        for i in 1..=8 {
            let f = std::fs::File::create(dir.path().join(format!("Screenshot {i}.png"))).unwrap();
            f.set_modified(UNIX_EPOCH + Duration::from_secs(100 - i)).unwrap();
        }
        std::fs::File::create(dir.path().join("holiday.png")).unwrap();
        std::fs::File::create(dir.path().join("스크린샷 2026-12-28.png")).unwrap();
        let shots = recent(dir.path());
        assert_eq!(shots.len(), 6);
        assert_eq!(shots[0], dir.path().join("스크린샷 2026-12-28.png"));
    }
}

#[test]
fn calendar_migration() {
    for old in [vec!["week", "clock", "calendar"], vec!["calendar", "clock", "week"], vec!["week", "clock"]] {
        let mut tiles: Vec<String> = old.into_iter().map(String::from).collect();
        migrate_tiles(&mut tiles);
        migrate_tiles(&mut tiles);
        assert_eq!(tiles, ["calendar", "clock"]);
    }
}

fn migrate_tiles(tiles: &mut Vec<String>) {
    let mut seen = false;
    tiles.retain_mut(|tile| {
        if tile == "week" {
            *tile = "calendar".into();
        }
        tile != "calendar" || !std::mem::replace(&mut seen, true)
    });

    let Some(at) = tiles.iter().position(|t| t == "gauges") else { return };
    tiles.retain(|t| t != "gauges");
    for tile in ["memory", "battery"] {
        if !tiles.iter().any(|t| t == tile) {
            tiles.insert(at, tile.to_owned());
        }
    }
}

#[test]
fn combined_tile_expands_once() {
    let mut tiles = ["memo", "gauges", "clock", "memory"].map(String::from).to_vec();
    migrate_tiles(&mut tiles);
    migrate_tiles(&mut tiles);
    assert_eq!(tiles, ["memo", "battery", "clock", "memory"]);
}
