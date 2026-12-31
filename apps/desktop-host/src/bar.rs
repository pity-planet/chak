//! The Dock without a background or with widgets: its settings, and keeping the system Dock away only while ours is there.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::window::Rect;
use ol_core::{parse_args, AppError, AppResult, ModuleId, Router};
use ol_platform_macos::dock::{self, Style};
use ol_platform_macos::dock_system::{self, Original};
use ol_platform_macos::shelf::Glass;
use ol_platform_macos::tint::Look;
use ol_platform_macos::{on_main, panel, shelf};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const KEY: &str = "bar";
/// The user's own Dock settings, kept until they have been given back.
const ORIGINAL: &str = "bar_original";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookName {
    Original,
    Shades,
    Marks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Only the icons, in one colour.
    #[default]
    Plain,
    /// A shelf of glass with the icons and small live tiles.
    Widgets,
}

/// Every tile there is. The page draws them; the host only keeps which and in what order.
const WIDGETS: &[&str] = &[
    "over", "calendar", "battery", "clock", "weather", "photo", "today", "focus", "pomodoro", "sound", "media", "cpu",
    "memory", "network", "heat", "busy", "dock", "line", "memo", "calc", "files", "shots", "projects", "runs",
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
const SHELF: &str = "shelf";
const HEIGHT: f64 = 66.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    on: bool,
    keep: bool,
    other: Vec<String>,
    other_kind: Kind,
    pub top: Top,
    kind: Kind,
    widgets: Vec<String>,
    clock: String,
    look: LookName,
    /// `#rrggbb`
    color: String,
    auto_hide: bool,
    /// Comes over an app that fills the whole screen, too.
    pub over_full: bool,
    /// The user's own order of what the system Dock holds. What is not in it stands behind.
    order: Vec<String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            on: false,
            keep: false,
            other: ["files", "shots", "projects", "line", "media", "memo", "calc", "clock", "calendar"]
                .map(String::from)
                .into(),
            other_kind: Kind::Widgets,
            top: Top::Search,
            kind: Kind::Plain,
            widgets: ["media", "line", "dock", "line", "memo", "calc", "clock", "calendar"].map(Into::into).into(),
            clock: "led".into(),
            look: LookName::Marks,
            color: "#f2f2f5".into(),
            auto_hide: true,
            over_full: true,
            order: Vec::new(),
        }
    }
}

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
impl Prefs {
    fn select(&mut self, keep: bool) {
        if keep != self.keep {
            std::mem::swap(&mut self.widgets, &mut self.other);
            std::mem::swap(&mut self.kind, &mut self.other_kind);
            self.keep = keep;
        }
    }
    fn value(&self) -> serde_json::Value {
        let mut v = json!(self);
        v["conflict"] = json!(conflict(self.keep, dock_system::place().0));
        v
    }
}
fn conflict(keep: bool, side: dock::Side) -> bool {
    keep && side == dock::Side::Bottom
}
fn load_prefs(raw: Option<String>) -> Prefs {
    let value = raw.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let legacy = value.as_ref().is_none_or(|v| v.get("keep").is_none());
    let mut p: Prefs = value.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    migrate_tiles(&mut p.widgets);
    migrate_tiles(&mut p.other);
    if legacy && !p.on {
        p.select(true);
    }
    p
}
/// Names of apps and folders, each once.
fn is_order(list: &[String]) -> bool {
    let mut once = std::collections::HashSet::new();
    list.len() <= 200 && list.iter().all(|k| !k.is_empty() && k.len() <= 600 && once.insert(k))
}
fn rgb(s: &str) -> AppResult<[u8; 3]> {
    let bad = || AppError::invalid("색은 #rrggbb 형식이어야 합니다.");
    let hex =
        s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub struct Bar {
    tray: Mutex<Tray>,
    visible: AtomicBool,
    turn: AtomicU64,
    prefs: Mutex<Prefs>,
    /// One change at a time: each restarts or replaces what the other one touches.
    changing: Mutex<()>,
    /// Width and height the page asked for, once it has measured its tiles.
    size: Mutex<(f64, f64)>,
}

impl Bar {
    pub fn load(app: &App) -> AppResult<Self> {
        let prefs: Prefs = load_prefs(app.store().setting(KEY)?);
        Ok(Self {
            visible: AtomicBool::new(false),
            turn: AtomicU64::new(0),
            prefs: Mutex::new(prefs),
            changing: Mutex::new(()),
            tray: Mutex::default(),
            size: Mutex::new((700.0, HEIGHT)),
        })
    }
    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn original(app: &App) -> AppResult<Original> {
    let now = dock_system::current();
    if !dock_system::is_ours(&now) {
        let text = serde_json::to_string(&now).map_err(|_| AppError::internal("Dock 설정을 저장하지 못했습니다."))?;
        app.store().set_setting(ORIGINAL, &text)?;
        return Ok(now);
    }
    // Left over from a run that ended badly: the stored values are the user's.
    let saved = app.store().setting(ORIGINAL)?.and_then(|s| serde_json::from_str(&s).ok());
    Ok(saved.unwrap_or(Original { hides: None, delay: None }))
}

fn floater(app: &AppHandle) -> dock::FloatListener {
    let h = app.clone();
    Arc::new(move |id| crate::commands::run_in_background(&h, "over.open_app", json!({ "id": id })))
}

/// Room on the main screen, and where the shelf stands in it.
fn place(app: &AppHandle) -> AppResult<(Rect, f64)> {
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    let d = displays.iter().find(|d| d.primary).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
    let room = d.frame.w - 16.0;
    let (w, h) = *app.state::<Bar>().size.lock().unwrap_or_else(PoisonError::into_inner);
    // The page fills what is between the hollows at both ends.
    let end = ol_platform_macos::flow::END;
    let w = w.clamp(120.0, room - 2.0 * end) + 2.0 * end;
    Ok((Rect::new(d.frame.x + (d.frame.w - w) / 2.0, d.frame.y + d.frame.h - h, w, h), room - 2.0 * end))
}

pub fn replaces(app: &AppHandle) -> bool {
    let p = app.state::<Bar>().prefs();
    p.on && !p.keep && app.state::<Arc<App>>().is_enabled(ModuleId::Window)
}
fn seen(app: &AppHandle, visible: bool) {
    if app.state::<Bar>().visible.swap(visible, Ordering::SeqCst) == visible {
        return;
    }
    if visible {
        let h = app.clone();
        dock::on_change(Arc::new(move || {
            if !h.state::<Bar>().visible.load(Ordering::SeqCst) {
                return;
            }
            h.state::<Arc<App>>().bus.publish("shelf.items", None, json!(null));
        }));
    } else {
        dock::off_change();
    }
    app.state::<Arc<App>>().bus.publish("shelf.visibility", None, json!({ "visible": visible }));
}

/// It hides by itself where the person wants that, and always over an app that fills the screen.
fn hides(auto: bool) -> bool {
    auto || ol_platform_macos::spaces::is_full()
}
/// Another desktop is there. Over a full screen the Dock is not seen until the pointer pushes for it.
pub fn desktop_changed(app: &AppHandle) {
    let p = app.state::<Bar>().prefs();
    if !replaces_or_stands(app, &p) || p.auto_hide {
        return;
    }
    let full = ol_platform_macos::spaces::is_full();
    if !full {
        let _ = rise(app);
        return;
    }
    let _ = on_main(|m| shelf::hide(m, Glass::Shelf, true, true));
    seen(app, false);
}
fn replaces_or_stands(app: &AppHandle, p: &Prefs) -> bool {
    let state = app.state::<Arc<App>>();
    p.on && p.kind == Kind::Widgets && !state.is_paused() && state.is_enabled(ModuleId::Window)
}
fn watching(turn: u64, current: u64, visible: bool, auto: bool) -> bool {
    turn == current && visible && auto
}
fn near(menu: bool, pointer: bool, tile: bool) -> bool {
    menu || pointer || tile
}
fn show_shelf(app: &AppHandle, auto_hide: bool) -> AppResult<()> {
    if app.get_webview_window(SHELF).is_none() {
        let ui = |_| AppError::internal("Dock을 만들지 못했습니다. 다시 시도하세요.");
        let w = WebviewWindowBuilder::new(app, SHELF, WebviewUrl::App("index.html#shelf".into()))
            .title("Shelf")
            .decorations(false)
            .skip_taskbar(true)
            .accept_first_mouse(true)
            .visible(false)
            .on_navigation(crate::shell::own_page)
            .build()
            .map_err(ui)?;
        w.with_webview(|view| {
            if let Some(m) = panel::main_thread() {
                // SAFETY: Tauri hands out its live WKWebView for the duration of this call.
                unsafe { shelf::install(m, view.inner(), Glass::Shelf) };
            }
        })
        .map_err(ui)?;
    }
    let h = app.clone();
    let call: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let h = h.clone();
        std::thread::spawn(move || {
            let bar = h.state::<Bar>();
            let p = bar.prefs();
            if !p.on || p.kind != Kind::Widgets || !hides(p.auto_hide) {
                return;
            }
            let turn = bar.turn.fetch_add(1, Ordering::SeqCst) + 1;
            if rise(&h).is_err() {
                return;
            }
            // Goes again once the pointer has been away for a moment.
            let mut away = 0;
            let reduce = crate::slide::reduce_motion(&h);
            loop {
                std::thread::sleep(std::time::Duration::from_millis(200));
                let tile = crate::slide::tile_is_open(&h);
                let watching = on_main(|m| {
                    let auto = bar.prefs.lock().unwrap_or_else(PoisonError::into_inner).auto_hide;
                    let auto = hides(auto);
                    if !watching(turn, bar.turn.load(Ordering::SeqCst), bar.visible.load(Ordering::SeqCst), auto) {
                        return false;
                    }
                    away = if near(dock::menu_open(), shelf::near_pointer(m), tile) { 0 } else { away + 1 };
                    if away < 3 {
                        return true;
                    }
                    shelf::hide(m, Glass::Shelf, reduce, false);
                    seen(&h, false);
                    false
                });
                if !watching.unwrap_or(false) {
                    break;
                }
            }
        });
    });
    let in_full = app.state::<Bar>().prefs().over_full;
    on_main(|m| shelf::edge(m, in_full, Some(call.clone())))?;
    if !hides(auto_hide) {
        rise(app)?;
    } else if auto_hide && app.state::<Bar>().visible.load(Ordering::SeqCst) {
        call();
    }
    Ok(())
}

fn rise(app: &AppHandle) -> AppResult<()> {
    let (at, _) = place(app)?;
    let reduce = crate::slide::reduce_motion(app);
    on_main(|m| {
        shelf::show(m, Glass::Shelf, at, reduce);
        seen(app, shelf::is_visible(m, Glass::Shelf));
    })?;
    Ok(())
}

fn stop_shelf(app: Option<&AppHandle>) {
    dock::off_change();
    let _ = on_main(|m| {
        shelf::edge(m, false, None);
        shelf::remove(m, Glass::Shelf);
    });
    if let Some(app) = app {
        if crate::slide::tile_is_open(app) {
            let _ = crate::slide::hide(app);
        }
        app.state::<Bar>().turn.fetch_add(1, Ordering::SeqCst);
        seen(app, false);
        if let Some(w) = app.get_webview_window(SHELF) {
            let _ = w.destroy();
        }
    }
}

/// Brings what is on screen in line with the settings, the module switch and pause.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<Arc<App>>();
    let bar = app.state::<Bar>();
    let _one = bar.changing.lock().unwrap_or_else(PoisonError::into_inner);
    let p = bar.prefs();
    if p.keep {
        dock_system::bring_back();
    }
    if !p.on || state.is_paused() || !state.is_enabled(ModuleId::Window) {
        dock::stop()?;
        stop_shelf(Some(app));
        if p.keep {
            return Ok(());
        }
        dock_system::bring_back();
        if let Some(o) = state.store().setting(ORIGINAL)?.and_then(|s| serde_json::from_str(&s).ok()) {
            dock_system::repair(o)?;
        }
        return Ok(());
    }
    let color = rgb(&p.color)?;
    let look = match p.look {
        LookName::Original => Look::Original,
        LookName::Shades => Look::Shades(color),
        LookName::Marks => Look::Marks(color),
    };
    let style = Style { bottom: p.keep, look, auto_hide: p.auto_hide, reduce_motion: crate::slide::reduce_motion(app) };
    if p.kind == Kind::Widgets {
        dock::stop()?;
        show_shelf(app, p.auto_hide)?;
    } else {
        stop_shelf(Some(app));
        dock::start(style, floater(app))?;
    }
    // A demo or test run shows its own Dock beside the real one and leaves the user's setting alone.
    let real = cfg!(feature = "selftest") && std::env::args().any(|a| a == "--real-dock");
    if !p.keep && (!state.demo || real) {
        let keeper = app.path().app_data_dir().map_err(|_| AppError::internal("데이터 폴더를 찾지 못했습니다."))?;
        let restarted = dock_system::put_away(original(&state)?, &keeper.join("dock-keeper"))?;
        if restarted {
            // The items came from the Dock that is just coming back.
            std::thread::sleep(std::time::Duration::from_millis(1200));
            dock::reload()?;
        }
    }
    Ok(())
}

pub fn stop() {
    let _ = dock::stop();
    stop_shelf(None);
    dock_system::bring_back();
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("bar.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(h.state::<Bar>().prefs().value())
    });
    let h = handle.clone();
    let spec = ol_core::CommandSpec { module: Some(ModuleId::Window), allowed_when_paused: false, ..write("bar.set") };
    r.register(spec, move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            keep: Option<bool>,
            top: Option<Top>,
            on: Option<bool>,
            kind: Option<Kind>,
            widgets: Option<Vec<String>>,
            clock: Option<String>,
            look: Option<LookName>,
            color: Option<String>,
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
        let bar = h.state::<Bar>();
        let state = h.state::<Arc<App>>();
        let before = bar.prefs();
        let mut base = before.clone();
        base.select(a.keep.unwrap_or(before.keep));
        let next = Prefs {
            keep: base.keep,
            other: base.other,
            other_kind: base.other_kind,
            top: a.top.unwrap_or(base.top),
            on: a.on.unwrap_or(before.on),
            kind: a.kind.unwrap_or(base.kind),
            widgets: a.widgets.unwrap_or(base.widgets),
            clock: a.clock.unwrap_or_else(|| before.clock.clone()),
            look: a.look.unwrap_or(before.look),
            color: a.color.unwrap_or_else(|| before.color.clone()),
            auto_hide: a.auto_hide.unwrap_or(before.auto_hide),
            over_full: a.over_full.unwrap_or(before.over_full),
            order: a.order.unwrap_or_else(|| before.order.clone()),
        };
        *bar.prefs.lock().unwrap_or_else(PoisonError::into_inner) = next.clone();
        if let Err(e) = refresh(&h) {
            *bar.prefs.lock().unwrap_or_else(PoisonError::into_inner) = before;
            let _ = refresh(&h);
            return Err(e);
        }
        let text = serde_json::to_string(&next).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        state.store().set_setting(KEY, &text)?;
        let _ = crate::slide::refresh_edges(&h);
        // It keeps out of the way of a Dock that stays.
        let _ = crate::spend::refresh(&h);
        let value = next.value();
        state.bus.publish("bar.changed", Some(ctx.request_id), value.clone());
        Ok(value)
    });

    let on = |s: ol_core::CommandSpec| ol_core::CommandSpec {
        module: Some(ModuleId::Window),
        allowed_when_paused: false,
        ..s
    };
    register_tray(r, handle, on);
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
        let changed = {
            let bar = h.state::<Bar>();
            bar.tray.lock().unwrap_or_else(PoisonError::into_inner).target = target;
            let mut size = bar.size.lock().unwrap_or_else(PoisonError::into_inner);
            let changed = (size.0 - width).abs() > 0.5 || (size.1 - height).abs() > 0.5;
            *size = (width, height);
            changed
        };
        let (at, room) = place(&h)?;
        let bar = h.state::<Bar>();
        if changed && bar.visible.load(Ordering::SeqCst) {
            let reduce = crate::slide::reduce_motion(&h);
            on_main(|m| {
                if bar.visible.load(Ordering::SeqCst) {
                    shelf::show(m, Glass::Shelf, at, reduce)
                }
            })?;
        }
        Ok(json!({ "visible": bar.visible.load(Ordering::SeqCst), "room": room }))
    });
    let h = handle.clone();
    r.register(on(read("shelf.items")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if !h.state::<Bar>().visible.load(Ordering::SeqCst) {
            return Ok(json!([]));
        }
        let list: Vec<_> = dock::list()?
            .into_iter()
            .map(|e| json!({ "kind": e.kind, "name": e.name, "appId": e.app_id, "running": e.running, "badge": e.badge }))
            .collect();
        Ok(json!(list))
    });
    let h = handle.clone();
    r.register(on(read("shelf.icon")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            at: usize,
        }
        use base64::Engine;
        let at = parse_args::<Args>(args)?.at;
        if !h.state::<Bar>().visible.load(Ordering::SeqCst) {
            return Ok(serde_json::Value::Null);
        }
        let png = dock::picture_of(at, 104);
        Ok(json!(png.map(|b| base64::engine::general_purpose::STANDARD.encode(b))))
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
        // No test of ours opens or quits an app of the person at this computer.
        #[cfg(feature = "selftest")]
        if a.name != "없는 앱" {
            return Err(AppError::invalid("시험 중에는 다른 앱을 누르지 않습니다."));
        }
        if a.what == "menu" {
            let (at, listener) = (a.at, floater(&h));
            on_main(move |m| dock::menu(m, at, listener))?;
        } else if a.what == "open" && dock::app_at(a.at).is_some_and(|id| crate::focus::asks_first(&h, &id)) {
            // The question is on screen now; its answer opens the app.
        } else {
            dock::press(a.at, &a.name, &a.what, &floater(&h))?;
        }
        Ok(json!(null))
    });
    r.register(on(read("shelf.hold")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        dock::hold(parse_args::<Args>(args)?.on);
        Ok(json!(null))
    });
    let h = handle.clone();
    r.register(on(read("shelf.menu")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = on_main(|m| dock::choice(m, &["제거", "Dock 설정"]))?;
        if picked == Some(1) {
            crate::shell::show(&h, Some("dock"))?;
        }
        Ok(json!({ "remove": picked == Some(0) }))
    });
    let h = handle.clone();
    r.register(on(write("tile.open")), move |_, args| {
        /// The tile, in points of the shelf.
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
        let shelf = on_main(|m| shelf::frame(m, Glass::Shelf))?
            .ok_or_else(|| AppError::invalid("Dock이 꺼져 있습니다. 설정에서 켜세요."))?;
        let spot = Rect::new(shelf.x + ol_platform_macos::flow::END + a.x, shelf.y + a.y, a.w, a.h);
        if !spot.is_valid() || a.w > shelf.w + 1.0 || a.h > shelf.h + 1.0 {
            return Err(AppError::invalid("위젯의 위치가 올바르지 않습니다."));
        }
        // The card stands on the flat part of the Dock, over its tile as far as that goes.
        let wide = size.0 + 2.0 * ol_platform_macos::flow::END;
        let (from, to) = (shelf.x + 44.0, shelf.x + shelf.w - 44.0);
        let x = (spot.x + spot.w / 2.0 - wide / 2.0).min(to - wide).max(from);
        crate::slide::set_tile(spot, size, shelf.y, x);
        crate::slide::show(&h, Some(&page), true)?;
        Ok(json!({ "open": true, "width": size.0 }))
    });
    let h = handle.clone();
    r.register(on(read("shelf.load")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Arc<App>>().platform.load()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_turns_cannot_hide_the_shelf() {
        assert!(watching(1, 1, true, true));
        assert!(!watching(1, 2, true, true));
        assert!(!watching(1, 1, true, false));
        assert!(!watching(1, 1, false, true));
    }
    #[test]
    fn the_menu_and_tiles_keep_the_shelf_up() {
        assert!(near(true, false, false));
        assert!(near(false, false, true));
        assert!(near(false, true, false));
        assert!(!near(false, false, false));
    }
    #[test]
    fn earlier_settings_stay_plain() {
        let p: Prefs =
            serde_json::from_str(r##"{"on":true,"look":"marks","color":"#ffffff","autoHide":false}"##).unwrap();
        assert!(p.on && p.kind == Kind::Plain && !p.auto_hide && !p.widgets.is_empty());
        assert!(p.widgets.iter().all(|w| WIDGETS.contains(&w.as_str())) && CLOCKS.contains(&p.clock.as_str()));
    }

    #[test]
    fn both_saved_layouts_keep_their_order_after_migration() {
        let old = r#"{"keep":false,"widgets":["week","memo","gauges"],"other":["clock","gauges","week"]}"#;
        let mut p = load_prefs(Some(old.into()));
        assert_eq!(p.widgets, ["calendar", "memo", "battery", "memory"]);
        p.select(true);
        assert_eq!(p.widgets, ["clock", "battery", "memory", "calendar"]);
        assert_eq!(load_prefs(Some(serde_json::to_string(&p).unwrap())), p);
    }

    #[test]
    fn sets_and_sides() {
        let mut p = load_prefs(None);
        assert!(p.keep && !p.widgets.iter().any(|w| w == "dock"));
        p.widgets = vec!["clock".into()];
        p.select(false);
        let mut p = load_prefs(Some(serde_json::to_string(&p).unwrap()));
        assert!(p.widgets.iter().any(|w| w == "dock"));
        p.select(true);
        assert_eq!(p.widgets, ["clock"]);
        assert!(!load_prefs(Some(r#"{"on":true}"#.into())).keep);
        assert!(conflict(true, dock::Side::Bottom));
        assert!(!conflict(true, dock::Side::Left));
        assert!(!conflict(false, dock::Side::Bottom));
    }
    #[test]
    fn the_own_order_is_kept_and_checked() {
        let p = load_prefs(Some(r#"{"on":true,"keep":true}"#.into()));
        assert!(p.over_full && p.order.is_empty(), "settings from before know neither");
        let p = Prefs { order: vec!["app:a".into(), "place:자료".into()], over_full: false, ..p };
        assert_eq!(p.value()["overFull"], false);
        assert_eq!(load_prefs(Some(serde_json::to_string(&p).unwrap())), p);
        assert!(is_order(&p.order) && is_order(&[]));
        assert!(!is_order(&["a".into(), "a".into()]) && !is_order(&[String::new()]));
        assert!(!is_order(&(0..201).map(|i| i.to_string()).collect::<Vec<_>>()));
    }
    #[test]
    fn colours_are_checked() {
        assert_eq!(rgb("#ff8000").unwrap(), [255, 128, 0]);
        for bad in ["ff8000", "#ff80", "#gg0000", "#ff80000", "#é0000"] {
            assert!(rgb(bad).is_err(), "{bad}");
        }
    }
}

#[derive(Default)]
struct Tray {
    target: Option<[f64; 4]>,
    files: Vec<std::path::PathBuf>,
    shots: Vec<std::path::PathBuf>,
}
impl Tray {
    fn put(&mut self, paths: &[std::path::PathBuf], x: f64, y: f64) -> bool {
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
pub fn drop_files(h: &AppHandle, paths: &[std::path::PathBuf]) {
    let app = h.state::<Arc<App>>();
    if app.is_paused() || !app.is_enabled(ModuleId::Window) {
        return;
    }
    let Ok(Some((x, y))) = on_main(shelf::shelf_pointer) else { return };
    let bar = h.state::<Bar>();
    let mut tray = bar.tray.lock().unwrap_or_else(PoisonError::into_inner);
    if tray.put(paths, x, y) {
        let count = tray.files.len();
        drop(tray);
        h.state::<Arc<App>>().bus.publish("tray.changed", None, json!(count));
    }
}
/// Puts files on the tile that holds some for later.
pub fn hold_files(h: &AppHandle, paths: &[std::path::PathBuf]) {
    let bar = h.state::<Bar>();
    let mut tray = bar.tray.lock().unwrap_or_else(PoisonError::into_inner);
    let new: Vec<_> = paths.iter().filter(|p| !tray.files.contains(p)).cloned().collect();
    tray.files.extend(new);
    let count = tray.files.len();
    drop(tray);
    h.state::<Arc<App>>().bus.publish("tray.changed", None, json!(count));
}
fn screenshot(p: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(name) = p.file_name().and_then(|n| n.to_str()) else { return false };
    if !matches!(
        p.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "tiff" | "webp"
    ) {
        return false;
    }
    if ["Screenshot ", "Screen Shot ", "스크린샷 ", "스크린 캡처 "].iter().any(|prefix| name.starts_with(prefix))
    {
        return true;
    }
    let Ok(path) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return false };
    // SAFETY: both names are terminated, null with length zero queries only the attribute size.
    unsafe {
        libc::getxattr(
            path.as_ptr(),
            c"com.apple.metadata:kMDItemIsScreenCapture".as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            libc::XATTR_NOFOLLOW,
        ) > 0
    }
}
fn recent(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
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
fn picture(p: &std::path::Path, small: bool) -> AppResult<Vec<u8>> {
    let bad = || AppError::invalid("사진을 읽지 못했습니다.");
    let image = image::open(p).map_err(|_| bad())?;
    let image = if small { image.thumbnail(300, 170) } else { image };
    let mut buf = std::io::Cursor::new(Vec::new());
    image.write_to(&mut buf, image::ImageFormat::Png).map_err(|_| bad())?;
    Ok(buf.into_inner())
}
fn register_tray(r: &mut Router, handle: &AppHandle, on: impl Fn(ol_core::CommandSpec) -> ol_core::CommandSpec) {
    use base64::Engine;
    let h = handle.clone();
    r.register(on(read("tray.count")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let n = h.state::<Bar>().tray.lock().unwrap_or_else(PoisonError::into_inner).files.len();
        Ok(json!(n))
    });
    let h = handle.clone();
    r.register(on(read("tray.list")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            shots: bool,
        }
        let a: Args = parse_args(args)?;
        let bar = h.state::<Bar>();
        let paths = if a.shots {
            let paths = ol_platform_macos::shot::folder().map(|d| recent(&d)).unwrap_or_default();
            bar.tray.lock().unwrap_or_else(PoisonError::into_inner).shots = paths.clone();
            paths
        } else {
            bar.tray.lock().unwrap_or_else(PoisonError::into_inner).files.clone()
        };
        Ok(json!(paths
            .iter()
            .map(|p| {
                let image = if a.shots {
                    picture(p, true).ok().map(|v| {
                        format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(v))
                    })
                } else {
                    None
                };
                json!({"path":p,"image":image})
            })
            .collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(on(write("tray.act")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            path: std::path::PathBuf,
            shots: bool,
            what: String,
        }
        let Args { path, shots, what } = parse_args(args)?;
        if what == "reveal" && path.as_os_str().is_empty() && shots {
            let folder = ol_platform_macos::shot::folder()
                .ok_or_else(|| AppError::invalid("스크린샷 폴더를 찾지 못했습니다."))?;
            std::fs::create_dir_all(&folder).map_err(|_| AppError::invalid("스크린샷 폴더를 만들지 못했습니다."))?;
            h.state::<Arc<App>>().platform.open_path(&folder)?;
            return Ok(json!(null));
        }
        let bar = h.state::<Bar>();
        let mut tray = bar.tray.lock().unwrap_or_else(PoisonError::into_inner);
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
        let count = tray.files.len();
        drop(tray);
        let app = h.state::<Arc<App>>();
        match what.as_str() {
            "remove" if !shots => {
                app.bus.publish("tray.changed", None, json!(count));
            }
            "reveal" => return crate::shot::reveal_item(&app, &path),
            "open" => app.platform.open_path(&path)?,
            "copy" if shots => ol_platform_macos::shot::copy(&picture(&path, false)?)?,
            "copy" => {
                if !shelf::copy_file(&path.to_string_lossy()) {
                    return Err(AppError::invalid("파일을 복사하지 못했습니다."));
                }
            }
            "drag" => {
                on_main(|m| shelf::pull_file(m, &path.to_string_lossy()))?
                    .ok_or_else(|| AppError::invalid("다시 끌어 주세요."))?;
            }
            "convert" if !shots && app.is_enabled(ModuleId::File) => {
                h.state::<Arc<crate::file_commands::Files>>().take(&[path]);
                crate::slide::show(&h, Some("drop"), true)?;
            }
            _ => return Err(AppError::invalid("사용할 수 없습니다.")),
        }
        Ok(json!(null))
    });
}
#[test]
fn tray_only_keeps_unique_paths_inside_tile() {
    let mut t = Tray { target: Some([20., 5., 60., 50.]), ..Tray::default() };
    let paths = ["/a".into(), "/a".into(), "/b".into()];
    assert!(!t.put(&paths, 80., 10.));
    assert!(t.put(&paths, 20., 5.));
    assert!(!t.put(&paths, 21., 6.));
    assert_eq!(t.files.len(), 2);
    assert_eq!(
        load_prefs(None).widgets,
        ["files", "shots", "projects", "line", "media", "memo", "calc", "clock", "calendar"]
    );
}

#[test]
fn only_six_newest_captures_in_the_folder() {
    use std::time::{Duration, UNIX_EPOCH};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    for i in 1..=8 {
        let f = std::fs::File::create(path.join(format!("Screenshot {i}.png"))).unwrap();
        f.set_modified(UNIX_EPOCH + Duration::from_secs(100 - i)).unwrap();
    }
    for name in ["holiday.png", "Screenshot 9.txt", "스크린샷 10.PNG"] {
        std::fs::File::create(path.join(name)).unwrap();
    }
    std::fs::create_dir(path.join("Screenshot directory.png")).unwrap();
    let shots = recent(path);
    assert_eq!(shots.len(), 6);
    assert_eq!(shots[0], path.join("스크린샷 10.PNG"));
    assert_eq!(shots[5], path.join("Screenshot 5.png"));
    for tile in ["files", "shots", "runs", "projects"] {
        assert!(WIDGETS.contains(&tile));
        assert!(CARDS.iter().any(|c| c.0 == tile));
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
