//! Slide Over state and its native surface. On macOS the surface is an NSPanel that borrows the webview of a
//! hidden Tauri window; elsewhere it is the Tauri window itself.

use crate::app::App;
use ol_core::window::{display_for, edge_rect, Display, Edge, Rect};
use ol_core::{AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "slide";
const KEY: &str = "slide";
pub const WIDTH: (f64, f64) = (320.0, 640.0);
const FLOATING_MIN: (f64, f64) = (280.0, 220.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Docked,
    /// Detached from the edge, at `floating`.
    Floating,
}

/// Which screen panels open on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Monitor {
    #[default]
    Pointer,
    /// The one with the window in front.
    Window,
    Primary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub edge: Edge,
    pub width: f64,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub widths: std::collections::BTreeMap<String, f64>,
    pub mode: Mode,
    pub pinned: bool,
    pub edge_trigger: bool,
    pub over_fullscreen: bool,
    /// Lets the app press the OS shortcut for switching desktops.
    pub desktop_keys: bool,
    /// Resting in the upper corner opens the dial.
    pub corner_dial: bool,
    /// Both edges listen and open the slider instead of the whole panel.
    pub edge_opens_slider: bool,
    /// Lets the palette look at what is selected in the front app.
    pub read_selection: bool,
    pub monitor: Monitor,
    /// Edge and corner listen on every screen, not only on the main one.
    pub all_displays: bool,
    /// What the pointer has to do at an edge or a corner.
    pub edge_calls: Calls,
    pub push_effort: u8,
    /// The card is wider than the panel.
    pub over_wide: bool,
    /// An app in Slide Over goes back into the edge when something else is pressed.
    pub over_leaves: bool,
    /// Windows dragged to the edge of the screen snap there.
    pub drag_snap: bool,
    /// How far one notch turns the dial, as a share of the whole.
    pub dial_step: f64,
    pub dial_reverse: bool,
    pub dial_holds: Vec<DialJob>,
    /// How the dial and the slider look: light that moves with the value, or plain marks on a plate.
    pub dial_look: DialLook,
    /// The volume and brightness keys show this app's slider instead of the sign of the system.
    pub key_display: bool,
    /// Nothing here makes a screen darker than this. At 0 its light goes out.
    pub darkest: f64,
    pub floating: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DialLook {
    #[default]
    Light,
    Plain,
}

/// What the dial can hold. The first one the person chose is there when it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialJob {
    Volume,
    Brightness,
    Timer,
    Tracks,
    Desktops,
}

/// Coming by an edge must not open anything, so by default the pointer has to push against it once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Calls {
    Touch,
    #[default]
    Push,
    Click,
}

/// What the slider holds. As with the keys, the sound comes out at the right side of the screen, the light at the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    #[default]
    Volume,
    Brightness,
    Timer,
}

impl Subject {
    fn side(self) -> Edge {
        if self == Self::Brightness {
            Edge::Left
        } else {
            Edge::Right
        }
    }
    /// What comes out when this edge is touched.
    fn of(edge: Edge) -> Self {
        if edge == Edge::Left {
            Self::Brightness
        } else {
            Self::Volume
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            edge: Edge::Right,
            width: 384.0,
            widths: Default::default(),
            mode: Mode::Docked,
            pinned: false,
            // On Windows the edges are there from the start; the Mac asks for a permission first.
            edge_trigger: cfg!(windows),
            over_fullscreen: true,
            desktop_keys: false,
            corner_dial: cfg!(windows),
            edge_opens_slider: false,
            read_selection: false,
            monitor: Monitor::Pointer,
            all_displays: false,
            edge_calls: Calls::Push,
            push_effort: 3,
            over_wide: false,
            over_leaves: true,
            drag_snap: false,
            dial_step: 0.02,
            dial_reverse: false,
            dial_holds: vec![DialJob::Volume, DialJob::Brightness, DialJob::Timer, DialJob::Tracks],
            dial_look: DialLook::Light,
            key_display: true,
            darkest: 0.0,
            floating: None,
        }
    }
}

impl Prefs {
    fn cleaned(mut self) -> Self {
        self.push_effort = self.push_effort.clamp(1, 5);
        self.width = if self.width.is_finite() { self.width.clamp(WIDTH.0, WIDTH.1) } else { 384.0 };
        let held = |v: f64, low: f64, high: f64| if v.is_finite() { v.clamp(low, high) } else { low };
        self.dial_step = held(self.dial_step, 0.01, 0.1);
        self.darkest = held(self.darkest, 0.0, 0.5);
        // Each once, and never none.
        let mut seen = Vec::new();
        self.dial_holds.retain(|j| !seen.contains(j) && (seen.push(*j), true).1);
        if self.dial_holds.is_empty() {
            self.dial_holds = Self::default().dial_holds;
        }
        self.floating = self.floating.filter(Rect::is_valid);
        self.possible(cfg!(any(windows, target_os = "macos")))
    }
    /// What only macOS can do counts as off elsewhere, also when it was stored before.
    fn possible(mut self, mac: bool) -> Self {
        self.corner_dial &= mac;
        self.all_displays &= mac;
        self
    }
    pub fn target(&self, d: &Display) -> Rect {
        let k = density(d);
        match (self.mode, self.floating) {
            (Mode::Docked, _) => {
                let r = edge_rect(&room(d), self.edge, self.width * k);
                if HANGS {
                    // Joined to the edge, with a breath of room above and below.
                    return Rect::new(r.x, r.y + 2.0 * k, r.w, r.h - 4.0 * k);
                }
                // A small gap reads as a surface above the desktop, not as part of the screen edge.
                let gap = 8.0 * k;
                Rect::new(r.x + if self.edge == Edge::Left { gap } else { -gap }, r.y + gap, r.w, r.h - 2.0 * gap)
            }
            (Mode::Floating, Some(r)) => r,
            (Mode::Floating, None) => Rect::new(
                d.work_area.x + d.work_area.w - (self.width + 48.0) * k,
                d.work_area.y + 48.0 * k,
                self.width * k,
                (d.work_area.h * 0.6).max(FLOATING_MIN.1 * k),
            ),
        }
    }
    fn slides_from(&self) -> Option<Edge> {
        (self.mode == Mode::Docked).then_some(self.edge)
    }
}

/// How a page is put on screen. All of them share the one panel webview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Now,
    /// Docked or floating, as the user chose.
    Side,
    /// Command palette: centred in the upper part of the screen.
    Center,
    /// One question, no larger than it needs to be.
    Question,
    /// Corner dial.
    Corner,
    /// Narrow slider at the edge.
    Strip,
    /// The ring under the pointer.
    Pointer,
    /// Drop Ring. Stays while the user goes to fetch files.
    Ring,
    /// Unfolds from a tile in the Dock.
    Tile,
    /// A picture that is drawn on, as large as the picture.
    Canvas,
}

// Logical widths include the page tabs and the two content insets.
fn drawer(page: &str) -> (f64, f64, f64) {
    match page {
        "today" => (384., 432., 640.),
        "windows" => (360., 400., 560.),
        "dock" => (360., 384., 560.),
        "layouts" => (384., 448., 640.),
        "progress" => (400., 456., 640.),
        "pomodoro" => (384., 416., 520.),
        "recall" => (360., 408., 600.),
        _ => (320., 384., 512.),
    }
}

fn drawer_width(page: &str, saved: Option<f64>, available: f64) -> f64 {
    let (min, normal, max) = drawer(page);
    saved.filter(|w| w.is_finite()).unwrap_or(normal).clamp(min, max).min(available)
}

#[test]
fn drawer_bounds() {
    for page in ["today", "windows", "dock", "layouts", "progress", "pomodoro", "recall"] {
        let (min, normal, max) = drawer(page);
        assert!(min <= normal && normal <= max && max <= WIDTH.1);
        assert_eq!(drawer_width(page, Some(999.), 900.), max);
        assert_eq!(drawer_width(page, Some(1.), 900.), min);
    }
    assert_eq!(drawer_width("today", None, 800.), 432.);
    assert_eq!(drawer_width("progress", Some(320.), 800.), 400.);
    assert_eq!(drawer_width("dock", Some(502.), 800.), 502.);
    assert_eq!(drawer_width("pomodoro", None, 300.), 300.);
}

fn place_of(page: &str) -> Place {
    match page {
        "now" => Place::Now,
        "palette" => Place::Center,
        "shot" => Place::Canvas,
        "challenge" | "confirm" => Place::Question,
        "dial" => Place::Corner,
        "slider" => Place::Strip,
        "ring" => Place::Pointer,
        "drop" => Place::Ring,
        p if p.starts_with("tile-") => Place::Tile,
        _ => Place::Side,
    }
}

/// Windows works in physical pixels, macOS in points.
fn density(d: &Display) -> f64 {
    if cfg!(target_os = "macos") {
        1.0
    } else {
        d.scale
    }
}

fn room(d: &Display) -> Rect {
    #[cfg(windows)]
    {
        ol_platform_windows::veil::attached(d.frame, Rect::new(d.frame.x, d.work_area.y, d.frame.w, d.work_area.h))
    }
    #[cfg(not(windows))]
    if HANGS {
        Rect::new(d.frame.x, d.work_area.y, d.frame.w, d.work_area.h)
    } else {
        d.work_area
    }
}
fn outer(a: Rect, e: Edge, b: Rect) -> bool {
    let beside = match e {
        Edge::Left => b.x + b.w == a.x,
        Edge::Right => a.x + a.w == b.x,
    };
    !(beside && a.y < b.y + b.h && b.y < a.y + a.h)
}
impl Place {
    fn target(self, p: &Prefs, d: &Display) -> Rect {
        let a = &d.work_area;
        let k = density(d);
        match self {
            Self::Side => p.target(d),
            Self::Tile => {
                let (_, (w, h), dock, x) = tile().unwrap_or((
                    Rect::new(d.frame.x, d.frame.y + d.frame.h, 0.0, 0.0),
                    (280.0, 330.0),
                    d.frame.y + d.frame.h,
                    d.frame.x + 8.0,
                ));
                // It ends at the upper edge of the Dock, so that nothing in the Dock is covered. One point goes under
                // that edge: both are black there, and no line shows between them.
                Rect::new(x, dock + 1.0 - h, w, h)
            }
            Self::Now | Self::Center | Self::Question | Self::Canvas => {
                let size: (f64, f64) = match self {
                    Self::Now => (470., 214.),
                    Self::Center => (640.0, 540.0),
                    Self::Canvas => *CANVAS.lock().unwrap_or_else(PoisonError::into_inner),
                    _ => (460.0, 360.0),
                };
                if HANGS {
                    // From the upper edge of the screen, over the menu bar.
                    let (w, h) = (((size.0 + 2.0 * END_ROOM) * k).min(d.frame.w), ((size.1 + 30.0) * k).min(d.frame.h));
                    return Rect::new(d.frame.x + (d.frame.w - w) / 2.0, d.frame.y, w, h);
                }
                let (w, h) = ((size.0 * k).min(a.w - 32.0), (size.1 * k).min(a.h - 32.0));
                Rect::new(a.x + (a.w - w) / 2.0, a.y + (a.h - h) * 0.3, w, h)
            }
            Self::Ring => {
                // Round while files are dropped and a tool is chosen, a card while something is set up or runs.
                let size = if RING_OPEN.load(Ordering::Relaxed) { (420.0, 620.0) } else { (RING, RING) };
                let (w, h) = ((size.0 * k).min(a.w - 32.0), (size.1 * k).min(a.h - 32.0));
                let x = if p.edge == Edge::Left { a.x + 40.0 } else { a.x + a.w - w - 40.0 };
                Rect::new(x, a.y + (a.h - h) / 2.0, w, h)
            }
            Self::Pointer => *POINTER.lock().unwrap_or_else(PoisonError::into_inner),
            Self::Corner if free().is_some() => {
                let s = (FREE_DIAL * k).min(a.h);
                let (x, y) = free().unwrap_or_default();
                Rect::new(x - s / 2.0, y - s / 2.0, s, s)
            }
            Self::Corner => {
                let a = room(d);
                let s = (132.0 + CORNER_ROOM) * k;
                let x = if p.edge == Edge::Left { a.x } else { a.x + a.w - s };
                Rect::new(x, a.y, s, s)
            }
            Self::Strip => {
                let a = room(d);
                let (w, h) = ((22.0 + EDGE_ROOM) * k, (172.0 + 2.0 * END_ROOM.max(18.0)) * k);
                let x = if p.edge == Edge::Left { a.x } else { a.x + a.w - w };
                Rect::new(x, a.y + (a.h - h) / 2.0, w, h)
            }
        }
    }
}

/// The dial pulled out of its corner: a whole circle around this point. Forgotten when it closes.
static FREE: Mutex<Option<(f64, f64)>> = Mutex::new(None);
const FREE_DIAL: f64 = 188.0;
/// Room the shapes need to flow out of the edge and swing a little over their size.
#[cfg(target_os = "macos")]
const CORNER_ROOM: f64 = ol_platform_macos::flow::ROOM;
/// Panels are joined to the frame of the screen, and need room at both ends for the hollows there.
const HANGS: bool = cfg!(any(target_os = "macos", windows));
#[cfg(target_os = "macos")]
const END_ROOM: f64 = ol_platform_macos::flow::END;
/// As in `look/drop.ts`, where the forms are drawn.
#[cfg(not(target_os = "macos"))]
const END_ROOM: f64 = 31.0;
#[cfg(target_os = "macos")]
const EDGE_ROOM: f64 = ol_platform_macos::flow::BULGE_ROOM;
#[cfg(not(target_os = "macos"))]
const CORNER_ROOM: f64 = 32.0;
#[cfg(not(target_os = "macos"))]
const EDGE_ROOM: f64 = 10.0;
/// A dial let go this near to its corner goes back into it.
const HOME: f64 = 120.0;

/// The tile a card unfolds from, and how large the card is.
static CANVAS: Mutex<(f64, f64)> = Mutex::new((720.0, 480.0));
/// How large the page for drawing on a picture is.
pub fn set_canvas(size: (f64, f64)) {
    *CANVAS.lock().unwrap_or_else(PoisonError::into_inner) = size;
}
/// Where the ring under the pointer stands.
static POINTER: Mutex<Rect> = Mutex::new(Rect::new(0.0, 0.0, RING, RING));
/// Puts it around a point, as far as the screen allows. Answers its middle, and how many of these units one point is.
#[cfg(any(windows, target_os = "macos"))]
pub fn set_pointer(app: &AppHandle, x: f64, y: f64) -> AppResult<((f64, f64), f64)> {
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    let d = display_for(&Rect::new(x, y, 1.0, 1.0), &displays);
    let k = if cfg!(target_os = "macos") { 1.0 } else { d.map_or(1.0, |d| d.scale) };
    let size = RING * k;
    let at = Rect::new(x - size / 2.0, y - size / 2.0, size, size);
    let r = at.clamped_to(&d.map_or(at, |d| d.work_area));
    *POINTER.lock().unwrap_or_else(PoisonError::into_inner) = r;
    Ok(((r.x + size / 2.0, r.y + size / 2.0), k))
}
static TILE: Mutex<Option<Tile>> = Mutex::new(None);
/// Its place, the size of the card, the upper edge of the Dock, and where the card begins.
type Tile = (Rect, (f64, f64), f64, f64);
fn tile() -> Option<Tile> {
    *TILE.lock().unwrap_or_else(PoisonError::into_inner)
}
#[cfg(target_os = "macos")]
pub fn set_tile(spot: Rect, size: (f64, f64), dock: f64, x: f64) {
    *TILE.lock().unwrap_or_else(PoisonError::into_inner) = Some((spot, (size.0 + 2.0 * END_ROOM, size.1), dock, x));
}
/// The same in the pixels of the screen, with the room for the hollows already in the width of the card.
#[cfg(windows)]
pub fn set_tile_at(spot: Rect, size: (f64, f64), dock: f64, x: f64) {
    *TILE.lock().unwrap_or_else(PoisonError::into_inner) = Some((spot, size, dock, x));
}
/// Whether a tile of the Dock is unfolded.
#[cfg(any(windows, target_os = "macos"))]
pub fn tile_is_open(app: &AppHandle) -> bool {
    is_visible(app) && place_of(&app.state::<Slide>().page()) == Place::Tile
}

fn free() -> Option<(f64, f64)> {
    *FREE.lock().unwrap_or_else(PoisonError::into_inner)
}
fn set_free(at: Option<(f64, f64)>) {
    *FREE.lock().unwrap_or_else(PoisonError::into_inner) = at;
}

/// Pulls the dial out of its corner, or moves the one that is out. It hangs on the pointer until the button is let go.
pub fn tear(app: &AppHandle) -> AppResult<()> {
    let slide = app.state::<Slide>();
    if place_of(&slide.page()) != Place::Corner || !is_visible(app) {
        return Err(AppError::new(ErrorCode::NotFound, "다이얼이 열려 있지 않습니다."));
    }
    if free().is_none() {
        let p = app.cursor_position().map_err(ui)?;
        let displays = app.state::<Arc<App>>().platform.list_displays()?;
        let k =
            if cfg!(target_os = "macos") { displays.iter().find(|d| d.primary).map_or(1.0, |d| d.scale) } else { 1.0 };
        set_free(Some((p.x / k, p.y / k)));
        announce(app, true);
    }
    let target = Place::Corner.target(&slide.prefs(), &display_in_use(app)?);
    surface::carry(app, target)
}

/// Where a pull ended: near its corner the dial goes home, anywhere else it stays.
fn let_go(app: &AppHandle, r: Rect) {
    let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let slide = app.state::<Slide>();
    let prefs = slide.prefs();
    let near = app.state::<Arc<App>>().platform.list_displays().is_ok_and(|l| {
        display_for(&r, &l).is_some_and(|d| {
            let a = &d.work_area;
            let x = if prefs.edge == Edge::Left { a.x } else { a.x + a.w };
            (at.0 - x).hypot(at.1 - a.y) < HOME
        })
    });
    set_free((!near).then_some(at));
    if near {
        let typing = !*slide.passive();
        let _ = show(app, Some("dial"), typing);
    }
}

/// Room for every tool at a glance and for a picture in the middle.
const RING: f64 = 300.0;
static RING_OPEN: AtomicBool = AtomicBool::new(false);

/// The Drop Ring turns into a card for work that does not fit into a circle, and back.
pub fn open_ring(app: &AppHandle, open: bool) -> AppResult<()> {
    if RING_OPEN.swap(open, Ordering::Relaxed) != open
        && is_visible(app)
        && place_of(&app.state::<Slide>().page()) == Place::Ring
    {
        show(app, Some("drop"), true)?;
    }
    Ok(())
}

pub struct Slide {
    /// Page last put on screen.
    page: Mutex<String>,
    prefs: Mutex<Prefs>,
    subject: Mutex<Subject>,
    /// The edge the pointer has not left since the badge was pressed there.
    held: Mutex<Option<Edge>>,
    /// Shown by the edge strip and not yet clicked: leaves again with the pointer.
    passive: Mutex<bool>,
}

fn ui(e: tauri::Error) -> AppError {
    eprintln!("slide error: {e}");
    AppError::internal("옆 패널을 열지 못했습니다. 다시 시도하세요.")
}

impl Slide {
    fn stored_prefs(saved: Option<&str>) -> Prefs {
        let mut prefs: Prefs = saved.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        if let Some(legacy) = saved
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .filter(|v| v.get("widths").is_none())
            .and_then(|v| v["width"].as_f64())
        {
            for page in crate::window_commands::PAGES {
                prefs.widths.insert((*page).into(), legacy);
            }
        }
        prefs.cleaned()
    }
    pub fn load(app: &App) -> AppResult<Self> {
        let saved = app.store().setting(KEY)?;
        Ok(Self {
            page: Mutex::new("windows".into()),
            prefs: Mutex::new(Self::stored_prefs(saved.as_deref())),
            subject: Mutex::default(),
            held: Mutex::default(),
            passive: Mutex::new(false),
        })
    }
    fn lock(&self) -> MutexGuard<'_, Prefs> {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn prefs(&self) -> Prefs {
        self.lock().clone()
    }
    /// As they count for a place: the slider is at the side of what it holds, wherever the panel is.
    fn prefs_at(&self, place: Place) -> Prefs {
        let mut p = self.prefs();
        if place == Place::Side {
            let page = self.page();
            let saved = p.widths.get(&page).copied();
            p.width = drawer_width(&page, saved, WIDTH.1);
            if let Some(r) = &mut p.floating {
                r.w = p.width;
            }
        }
        if place == Place::Strip {
            p.edge = self.subject().side();
        }
        p
    }
    fn subject(&self) -> MutexGuard<'_, Subject> {
        self.subject.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn held(&self) -> MutexGuard<'_, Option<Edge>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// What the page of the slider has to know.
    pub fn slider(&self) -> Value {
        let s = *self.subject();
        json!({ "edge": s.side(), "target": s })
    }
    fn passive(&self) -> MutexGuard<'_, bool> {
        self.passive.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn page(&self) -> String {
        self.page.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn change(&self, app: &AppHandle, f: impl FnOnce(&mut Prefs)) -> AppResult<Prefs> {
        let state = app.state::<Arc<App>>();
        let next = {
            let mut p = self.lock();
            let mut next = p.clone();
            f(&mut next);
            next = next.cleaned();
            if *p == next {
                return Ok(next);
            }
            *p = next.clone();
            next
        };
        let text = serde_json::to_string(&next).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        state.store().set_setting(KEY, &text)?;
        state.bus.publish("slide.changed", None, json!(next));
        Ok(next)
    }
}

pub fn reduce_motion(app: &AppHandle) -> bool {
    app.state::<Arc<App>>().store().setting("motion").ok().flatten().as_deref() == Some("reduced")
}

/// Where the pointer is. Tauri reports physical pixels; the adapter's space on macOS is points.
pub fn pointer_at(app: &AppHandle, displays: &[Display]) -> Option<(f64, f64)> {
    let k = if cfg!(target_os = "macos") { displays.iter().find(|d| d.primary).map_or(1.0, |d| d.scale) } else { 1.0 };
    app.cursor_position().ok().map(|p| (p.x / k, p.y / k))
}

/// The display to open on, as the user chose: that of the pointer, which needs no permission, of the window in front,
/// or always the main one.
pub fn display_in_use(app: &AppHandle) -> AppResult<Display> {
    let os = app.state::<Arc<App>>().platform.clone();
    let displays = os.list_displays()?;
    let monitor = app.try_state::<Slide>().map(|s| s.prefs().monitor).unwrap_or_default();
    let window = || os.foreground_window().ok().flatten().map(|w| w.bounds);
    let pointer = || pointer_at(app, &displays).map(|(x, y)| Rect::new(x, y, 1.0, 1.0));
    let at = match monitor {
        Monitor::Primary => displays.iter().find(|d| d.primary).map(|d| d.frame),
        Monitor::Window => window().or_else(pointer),
        Monitor::Pointer => pointer(),
    };
    display_for(&at.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0)), &displays)
        .cloned()
        .ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))
}

fn announce(app: &AppHandle, visible: bool) {
    let slide = app.state::<Slide>();
    app.state::<Arc<App>>().bus.publish(
        "slide.visibility",
        None,
        json!({ "visible": visible, "free": free().is_some(), "page": slide.page(), "slider": slide.slider() }),
    );
}

fn webview(app: &AppHandle, page: &str) -> AppResult<(WebviewWindow, bool)> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok((w, false));
    }
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(format!("index.html#slide/{page}").into()))
        .title("Slide Over")
        .inner_size(384.0, 600.0)
        .decorations(false)
        .skip_taskbar(true)
        // The panel never activates our app, so without this every first click would only be swallowed.
        .accept_first_mouse(true)
        .visible(false)
        .on_navigation(crate::shell::own_page);
    // Only its form is seen, which the page cuts out of it.
    #[cfg(windows)]
    // Made ahead of time and unseen: it must not take the keyboard from whoever has it.
    let builder = builder.always_on_top(true).transparent(true).shadow(false).focused(false);
    let w = builder.build().map_err(ui)?;
    #[cfg(not(windows))]
    w.set_background_color(Some(crate::shell::background(app, &w)?)).map_err(ui)?;
    #[cfg(not(windows))]
    let handle = app.clone();
    #[cfg(not(windows))]
    // A window with a single webview gets its drags as window events, even though the panel now shows that webview.
    w.on_window_event(move |e| {
        if let tauri::WindowEvent::DragDrop(d) = e {
            crate::file_commands::on_drag(&handle, d);
        }
    });
    surface::install(app, &w)?;
    Ok((w, true))
}

/// Makes the panel ahead of time, unseen.
#[cfg(windows)]
pub fn prepare(app: &AppHandle) {
    if app.state::<Arc<App>>().is_enabled(ol_core::ModuleId::Window) {
        let page = app.state::<Slide>().page();
        let _ = webview(app, &page);
    }
}

pub fn is_visible(app: &AppHandle) -> bool {
    surface::is_visible(app)
}

/// Whether the panel at the side is out, not the palette, a dial or the ring.
#[cfg(any(windows, target_os = "macos"))]
pub fn side_is_out(app: &AppHandle) -> bool {
    is_visible(app) && place_of(&app.state::<Slide>().page()) == Place::Side
}

/// Whether surfaces have a light in them: not in the plain looks.
#[cfg(any(windows, target_os = "macos"))]
pub fn coloured(app: &AppHandle) -> bool {
    let state = app.state::<Arc<App>>();
    let is =
        |key: &str, wanted: &str| state.store().setting(key).ok().flatten().is_none_or(|v| v.is_empty() || v == wanted);
    is("palette", "neutral") && is("contrast", "system")
}
/// Whether whole windows have one: on paper they have not.
#[cfg(target_os = "macos")]
pub fn lit(app: &AppHandle) -> bool {
    let theme = app.state::<Arc<App>>().store().setting("theme").ok().flatten().unwrap_or_default();
    let dark = match theme.as_str() {
        "light" => false,
        "system" => ol_platform_macos::on_main(ol_platform_macos::panel::is_dark).unwrap_or(true),
        _ => true,
    };
    dark && coloured(app)
}
/// The hue of a page, as `PAGE` in hues.ts has it.
#[cfg(any(windows, target_os = "macos"))]
fn hue_of(page: &str) -> &'static str {
    match page {
        "today" => "ink",
        "dock" => "violet",
        "layouts" | "drop" => "teal",
        "progress" => "ember",
        "recall" => "dusk",
        "pomodoro" => "lime",
        "confirm" => "steel",
        "challenge" => "clay",
        _ => "sky",
    }
}

/// Set by the tests that only take pictures: nothing takes the keyboard from the person at this computer.
#[cfg(feature = "selftest")]
pub static LOOK_ONLY: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "selftest")]
pub fn looks_only() -> bool {
    LOOK_ONLY.load(Ordering::SeqCst)
}

static NOTICE: AtomicBool = AtomicBool::new(false);
#[cfg(any(windows, unix))]
pub fn notice(app: &AppHandle) -> AppResult<()> {
    if is_visible(app) {
        return Ok(());
    }
    NOTICE.store(true, Ordering::SeqCst);
    let result = show(app, Some("progress"), false);
    if result.is_err() {
        NOTICE.store(false, Ordering::SeqCst);
    }
    result
}
#[cfg(any(windows, unix))]
pub fn answered(app: &AppHandle) {
    if NOTICE.swap(false, Ordering::SeqCst) && shows(app, "progress") {
        #[cfg(target_os = "macos")]
        if ol_platform_macos::on_main(ol_platform_macos::panel::has_keyboard).unwrap_or(true) {
            return;
        }
        // The person has begun to do something in it.
        #[cfg(windows)]
        if app.get_webview_window(LABEL).is_some_and(|w| w.is_focused().unwrap_or(true)) {
            return;
        }
        let _ = hide(app);
    }
}
pub fn show(app: &AppHandle, page: Option<&str>, take_keyboard: bool) -> AppResult<()> {
    if app.state::<Arc<App>>().platform.is_locked() {
        return Err(AppError::new(ErrorCode::PermissionDenied, "화면이 잠겨 있습니다."));
    }
    let slide = app.state::<Slide>();
    #[cfg(any(windows, target_os = "macos"))]
    if take_keyboard
        && !slide.prefs().over_fullscreen
        && app.state::<Arc<App>>().platform.foreground_window().ok().flatten().is_some_and(|w| w.fullscreen)
    {
        return Err(AppError::new(
            ErrorCode::PermissionDenied,
            "설정의 ‘옆 패널’에서 ‘전체 화면 앱 위에도 표시’가 꺼져 있습니다.",
        ));
    }
    let current = slide.page();
    // Without a wish, the side panel comes back with its last page, never with the palette or a dial.
    let page = page.unwrap_or(if place_of(&current) == Place::Side { &current } else { "windows" }).to_owned();
    if take_keyboard || page != "progress" {
        NOTICE.store(false, Ordering::SeqCst);
    }
    let place = place_of(&page);
    let moved = place_of(&current) != place;
    if moved && is_visible(app) {
        surface::vanish(app)?;
    }
    let (_w, created) = webview(app, &page)?;
    if !created && page != current {
        app.state::<Arc<App>>().bus.publish("slide.navigate", None, json!({ "page": page }));
    }
    *slide.page.lock().unwrap_or_else(PoisonError::into_inner) = page;
    let prefs = slide.prefs_at(place);
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    let display = display_in_use(app)?;
    let mut target = place.target(&prefs, &display);
    if place == Place::Side {
        target.w = target.w.min(room(&display).w);
    }
    // A floating place on a display that is gone comes back to one that exists.
    if let Some(d) = display_for(&target, &displays).filter(|_| {
        !(HANGS
            && matches!(
                place,
                Place::Pointer | Place::Now | Place::Center | Place::Question | Place::Canvas | Place::Tile
            ))
    }) {
        target = target.clamped_to(&if edge_for(place, &prefs).is_some() { room(d) } else { d.work_area });
    }
    *slide.passive() = !take_keyboard;
    surface::over_fullscreen(app, prefs.over_fullscreen)?;
    surface::show(app, target, edge_for(place, &prefs), take_keyboard, reduce_motion(app), place)?;
    announce(app, true);
    Ok(())
}

fn edge_for(place: Place, prefs: &Prefs) -> Option<Edge> {
    match place {
        Place::Side => prefs.slides_from(),
        Place::Now | Place::Center | Place::Question | Place::Canvas | Place::Ring | Place::Pointer | Place::Tile => {
            None
        }
        Place::Corner if free().is_some() => None,
        Place::Corner | Place::Strip => Some(prefs.edge),
    }
}

pub fn hide(app: &AppHandle) -> AppResult<()> {
    NOTICE.store(false, Ordering::SeqCst);
    let slide = app.state::<Slide>();
    let place = place_of(&slide.page());
    let edge = edge_for(place, &slide.prefs_at(place));
    set_free(None);
    surface::hide(app, edge, reduce_motion(app))
}

/// Exactly this page is up.
pub fn shows(app: &AppHandle, page: &str) -> bool {
    is_visible(app) && app.state::<Slide>().page() == page
}

/// Shows the page, or hides the panel when exactly that page is already up.
pub fn toggle(app: &AppHandle, page: Option<&str>) -> AppResult<bool> {
    let slide = app.state::<Slide>();
    let up = is_visible(app) && page.map_or(place_of(&slide.page()) == Place::Side, |p| p == slide.page());
    if up {
        hide(app)?;
    } else {
        // Without an edge that says otherwise the slider begins with the sound.
        *slide.subject() = Subject::Volume;
        show(app, page, true)?;
    }
    Ok(!up)
}

/// The slider turns to something else. What belongs to the other side of the screen goes back into its edge and comes
/// out there.
pub fn switch(app: &AppHandle, to: Subject, take_keyboard: bool) -> AppResult<()> {
    let slide = app.state::<Slide>();
    if place_of(&slide.page()) != Place::Strip || !is_visible(app) {
        return Err(AppError::new(ErrorCode::NotFound, "슬라이더가 열려 있지 않습니다."));
    }
    let display = display_in_use(app)?;
    let from = std::mem::replace(&mut *slide.subject(), to);
    // Asked for once more while it is on its way there.
    if from == to {
        return Ok(());
    }
    if from.side() == to.side() {
        announce(app, true);
        return Ok(());
    }
    *slide.passive() = !take_keyboard;
    let target = Place::Strip.target(&slide.prefs_at(Place::Strip), &display);
    if take_keyboard {
        hold_edge(app, display);
    }
    surface::cross(app, target, to.side(), take_keyboard, reduce_motion(app))
}

/// The edge of a screen within reach of this place. The slider is not as deep as that.
fn edge_at(x: f64, d: &Display) -> Option<Edge> {
    let reach = 40.0 * if cfg!(target_os = "macos") { 1.0 } else { d.scale };
    let a = &d.work_area;
    if (x - a.x).abs() < reach {
        Some(Edge::Left)
    } else if (a.x + a.w - x).abs() < reach {
        Some(Edge::Right)
    } else {
        None
    }
}

/// The badge was pressed with the pointer at an edge, and the slider goes away from under it. That edge counts as touched
/// again once the pointer has been somewhere else, or the slider would come straight back.
fn hold_edge(app: &AppHandle, display: Display) {
    let still = move |app: &AppHandle| {
        let displays = app.state::<Arc<App>>().platform.list_displays().unwrap_or_default();
        let at = pointer_at(app, &displays).and_then(|(x, _)| edge_at(x, &display)).filter(|_| is_visible(app));
        *app.state::<Slide>().held() = at;
        at.is_some()
    };
    let app = app.clone();
    std::thread::spawn(move || {
        while still(&app) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

/// The pointer touched an edge of the screen. Apps in Slide Over come first, then the slider if the user wants it there,
/// also when it is still out at the other side; otherwise the panel.
#[cfg(any(windows, target_os = "macos"))]
pub fn touched(app: &AppHandle, edge: Edge) -> AppResult<()> {
    if has_apps(app) {
        return crate::over::edge_touched(app);
    }
    let slide = app.state::<Slide>();
    let slider = slide.prefs().edge_opens_slider;
    if !is_visible(app) {
        *slide.subject() = Subject::of(edge);
        return show(app, slider.then_some("slider"), false);
    }
    let elsewhere = place_of(&slide.page()) == Place::Strip && slide.subject().side() != edge;
    if slider && elsewhere && *slide.held() != Some(edge) {
        let typing = !*slide.passive();
        return switch(app, Subject::of(edge), typing);
    }
    Ok(())
}

/// Applies changed preferences to a visible surface and to the edge strip.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    #[cfg(target_os = "macos")]
    if ol_platform_macos::on_main(ol_platform_macos::panel::closing)? {
        return refresh_edges(app);
    }
    if is_visible(app) {
        let page = app.state::<Slide>().page();
        #[cfg(target_os = "macos")]
        let keyboard = ol_platform_macos::on_main(ol_platform_macos::panel::has_keyboard)?;
        #[cfg(not(target_os = "macos"))]
        let keyboard = app.get_webview_window(LABEL).is_some_and(|w| w.is_focused().unwrap_or(false));
        show(app, Some(&page), keyboard)?;
    }
    refresh_edges(app)
}

/// The edges that wait for the pointer. The slider has one at each side; apps in Slide Over and the panel come from the
/// one the user chose. A side where the system keeps its Dock is left to the Dock, unless it was chosen here.
fn listening(p: &Prefs, apps: bool, dock: Option<Edge>) -> Vec<Edge> {
    match (apps, p.edge_trigger, p.edge_opens_slider) {
        (false, false, _) => Vec::new(),
        (false, true, true) => {
            [Edge::Left, Edge::Right].into_iter().filter(|e| *e == p.edge || Some(*e) != dock).collect()
        }
        _ => vec![p.edge],
    }
}

#[cfg(target_os = "macos")]
fn dock_side() -> Option<Edge> {
    use ol_platform_macos::{dock::Side, dock_system};
    match dock_system::place().0 {
        Side::Left => Some(Edge::Left),
        Side::Right => Some(Edge::Right),
        _ => None,
    }
}
#[cfg(not(target_os = "macos"))]
fn dock_side() -> Option<Edge> {
    None
}

/// The strips and corners that listen for the pointer.
pub fn refresh_edges(app: &AppHandle) -> AppResult<()> {
    let p = app.state::<Slide>().prefs();
    #[cfg(windows)]
    ol_platform_windows::push::set_effort(p.push_effort);
    #[cfg(target_os = "macos")]
    ol_platform_macos::push::set_effort(p.push_effort);
    let state = app.state::<Arc<App>>();
    let live = !state.is_paused();
    #[cfg(feature = "selftest")]
    let live = live && !crate::selftest::hands_off();
    let on = live && state.is_enabled(ol_core::ModuleId::Window);
    let displays = state.platform.list_displays()?;
    let at = |edges: &[Edge]| {
        let mut areas = Vec::new();
        for d in displays.iter().filter(|d| d.primary || p.all_displays) {
            for &e in edges {
                if displays.iter().all(|b| outer(d.frame, e, b.frame)) {
                    areas.push((d.frame, room(d), e));
                }
            }
        }
        areas
    };
    #[cfg(target_os = "macos")]
    let dock = if crate::bar::replaces(app) { None } else { dock_side() };
    #[cfg(not(target_os = "macos"))]
    let dock = dock_side();
    #[cfg(any(windows, target_os = "macos"))]
    let top = if on && app.state::<crate::bar::Bar>().prefs().top != crate::bar::Top::Off {
        displays.iter().filter(|d| d.primary || p.all_displays).map(|d| d.frame).collect()
    } else {
        Vec::new()
    };
    surface::edge_strip(
        app,
        #[cfg(any(windows, target_os = "macos"))]
        top,
        if on { at(&listening(&p, has_apps(app), dock)) } else { Vec::new() },
        &p,
    )?;
    let dial = live && p.corner_dial && state.is_enabled(ol_core::ModuleId::System);
    surface::corner(app, if dial { at(&[p.edge]) } else { Vec::new() }, &p)?;
    #[cfg(any(windows, target_os = "macos"))]
    crate::drag_snap::refresh(app, p.drag_snap && state.is_enabled(ol_core::ModuleId::Window) && !state.is_paused())?;
    Ok(())
}

/// Screens came, went or changed: whatever is up moves to a place that exists, and the strips to the new edges.
pub fn displays_changed(app: &AppHandle) {
    let _ = refresh(app);
}

#[cfg(target_os = "macos")]
pub fn select_page(app: &AppHandle, page: &str) -> AppResult<()> {
    let slide = app.state::<Slide>();
    if !crate::window_commands::PAGES.contains(&page) || place_of(&slide.page()) != Place::Side {
        return Err(AppError::invalid("열 수 없는 화면입니다."));
    }
    *slide.page.lock().unwrap_or_else(PoisonError::into_inner) = page.to_owned();
    resize(app, page.to_owned(), slide.prefs_at(Place::Side).width, false)
}

#[cfg(any(windows, target_os = "macos"))]
pub fn resize(app: &AppHandle, page: String, width: f64, save: bool) -> AppResult<()> {
    let slide = app.state::<Slide>();
    if slide.page() != page || place_of(&page) != Place::Side || !width.is_finite() {
        return Ok(());
    }
    let width = drawer_width(&page, (width > 0.).then_some(width), WIDTH.1);
    #[cfg(windows)]
    surface::resize(app, width)?;
    #[cfg(target_os = "macos")]
    {
        let p = slide.prefs();
        let edge = p.slides_from();
        let available = display_in_use(app)?.work_area;
        let (min, _, max) = drawer(&page);
        ol_platform_macos::on_main(move |m| {
            use ol_platform_macos::panel;
            panel::width_range(m, Some((min.min(available.w), max.min(available.w))));
            panel::resize(m, edge, width, available);
        })?;
    }
    if save {
        slide.change(app, |p| {
            p.widths.insert(page, width);
        })?;
    }
    Ok(())
}

pub fn drag(app: &AppHandle) -> AppResult<()> {
    surface::drag(app)
}

#[cfg(any(windows, target_os = "macos"))]
fn has_apps(app: &AppHandle) -> bool {
    app.try_state::<Arc<crate::over::Over>>().is_some_and(|o| o.has_apps())
}
#[cfg(not(any(windows, target_os = "macos")))]
fn has_apps(_: &AppHandle) -> bool {
    false
}

/// Anything that must go when the module stops: the surface and the edge strip.
pub fn stop(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if !app.state::<Arc<App>>().is_enabled(ol_core::ModuleId::Window) {
        set_free(None);
        let _ = ol_platform_macos::on_main(ol_platform_macos::panel::remove);
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.destroy();
        }
        announce(app, false);
    } else {
        let _ = hide(app);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = hide(app);
    let _ = surface::edge_strip(
        app,
        #[cfg(any(windows, target_os = "macos"))]
        Vec::new(),
        Vec::new(),
        &Prefs::default(),
    );
    let _ = surface::corner(app, Vec::new(), &Prefs::default());
    #[cfg(any(windows, target_os = "macos"))]
    let _ = crate::drag_snap::refresh(app, false);
}

/// How long the pointer has been away from the panel, counted only once it has been there.
#[cfg(any(windows, target_os = "macos"))]
fn left(away: Option<u8>, near: bool) -> Option<u8> {
    if near {
        Some(0)
    } else {
        away.map(|n| n + 1)
    }
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn only_after_a_visit() {
    let mut away = None;
    for near in [false, false, false, true, false, true, false, false, false] {
        away = left(away, near);
    }
    assert_eq!(away, Some(3));
    assert_eq!(left(None, false), None);
}

#[cfg(target_os = "macos")]
mod surface {
    use super::*;
    use ol_platform_macos::drip::Glow;
    use ol_platform_macos::light::Hue;
    use ol_platform_macos::{on_main, panel};
    use panel::{PanelEvent, Shape};
    use std::sync::atomic::AtomicU64;

    fn on_event(app: &AppHandle, e: PanelEvent) {
        let slide = app.state::<Slide>();
        // Called on the main thread, so everything that waits or stores goes to another one.
        let later = |f: fn(&AppHandle)| {
            let app = app.clone();
            std::thread::spawn(move || f(&app));
        };
        match e {
            // The ring has to survive the trip to the file manager.
            PanelEvent::LostFocus if place_of(&slide.page()) == Place::Ring => {}
            // Nor is a drawing thrown away because of a click beside it.
            PanelEvent::LostFocus if place_of(&slide.page()) == Place::Canvas => {}
            // Somebody who put the dial on the desktop wants it there.
            PanelEvent::LostFocus if free().is_some() => {}
            PanelEvent::LostFocus if !(slide.prefs().pinned && place_of(&slide.page()) == Place::Side) => {
                later(|app| {
                    let _ = super::hide(app);
                })
            }
            PanelEvent::TopTouched => later(|app| {
                use crate::bar::{Bar, Top};
                let state = app.state::<Arc<App>>();
                if is_visible(app)
                    || state.is_paused()
                    || state.platform.is_locked()
                    || !state.is_enabled(ol_core::ModuleId::Window)
                {
                    return;
                }
                if panel::menu_open() {
                    return;
                }
                match app.state::<Bar>().prefs().top {
                    Top::Now => {
                        let _ = super::show(app, Some("now"), false);
                    }
                    Top::Search => {
                        let _ = super::show(app, Some("palette"), true);
                    }
                    Top::Notices => {
                        if !ol_platform_macos::notices::is_open() {
                            let _ = ol_platform_macos::notices::toggle();
                        }
                    }
                    Top::Off => {}
                }
            }),
            PanelEvent::EdgeTouched(edge) => {
                let app = app.clone();
                std::thread::spawn(move || touched(&app, edge));
            }
            PanelEvent::CornerTouched => later(|app| {
                if !is_visible(app) {
                    let _ = super::show(app, Some("dial"), false);
                }
            }),
            PanelEvent::Moved(r) if place_of(&slide.page()) == Place::Side => {
                static LATEST: AtomicU64 = AtomicU64::new(0);
                let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
                let page = slide.page();
                let app = app.clone();
                std::thread::spawn(move || {
                    // Store the place where a drag ends, not every step of it.
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if LATEST.load(Ordering::SeqCst) != turn {
                        return;
                    }
                    let _ = app.state::<Slide>().change(&app, |p| {
                        p.widths.insert(page.clone(), drawer_width(&page, Some(r.w), WIDTH.1));
                        if p.mode == Mode::Floating {
                            p.floating = Some(r);
                        }
                    });
                });
            }
            PanelEvent::Moved(r) if free().is_some() => {
                static LATEST: AtomicU64 = AtomicU64::new(0);
                let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
                let app = app.clone();
                std::thread::spawn(move || {
                    // Still held as long as the button is down, however long it rests.
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(120));
                        if LATEST.load(Ordering::SeqCst) != turn {
                            return;
                        }
                        if !panel::button_down() {
                            break;
                        }
                    }
                    super::let_go(&app, r);
                });
            }
            _ => {}
        }
    }

    /// A panel opened by the pointer goes when the pointer does. Looks only while such a panel is up, because
    /// "mouse left" events do not arrive reliably for the tiny window in the corner.
    fn leave_with_pointer(app: &AppHandle) {
        static LATEST: AtomicU64 = AtomicU64::new(0);
        let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        let mut away = None;
        while away != Some(3) {
            std::thread::sleep(std::time::Duration::from_millis(250));
            // Called to another place since then, where this begins anew.
            if LATEST.load(Ordering::SeqCst) != turn {
                return;
            }
            let slide = app.state::<Slide>();
            let now = slide.page() == "now";
            let typing = !now && on_main(panel::has_keyboard).unwrap_or(true);
            if typing
                || NOTICE.load(Ordering::SeqCst)
                || !is_visible(app)
                || !*slide.passive()
                || (slide.page() != "now" && (slide.prefs().pinned || free().is_some()))
            {
                return;
            }
            // The margin spans the gap between the screen edge and the panel.
            let margin = if away.is_some() { 20.0 } else { 0.0 };
            if now && away.is_none() {
                away = Some(0);
            }
            away = left(away, on_main(|m| panel::near_pointer(m, margin)).unwrap_or(false));
        }
        let _ = super::hide(app);
    }

    pub fn install(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
        let app = app.clone();
        w.with_webview(move |view| {
            if let Some(m) = panel::main_thread() {
                // SAFETY: Tauri hands out its live WKWebView, which is an NSView, for the duration of this call.
                unsafe { panel::install(m, view.inner(), FLOATING_MIN, std::rc::Rc::new(move |e| on_event(&app, e))) };
            }
        })
        .map_err(ui)
    }
    pub fn is_visible(_: &AppHandle) -> bool {
        on_main(panel::is_visible).unwrap_or(false)
    }
    /// The colour behind a page, for the moment before the page can be seen on it. The same as in app.css.
    fn ground(app: &AppHandle, place: Place) -> [f64; 3] {
        let state = app.state::<Arc<App>>();
        let setting = |key: &str| state.store().setting(key).ok().flatten().unwrap_or_default();
        let look = app.state::<Slide>().prefs().dial_look;
        let dark = match setting("theme").as_str() {
            "light" => false,
            "system" => on_main(panel::is_dark).unwrap_or(true),
            _ => true,
        };
        let rgb: u32 = match (place, look, setting("palette").as_str()) {
            (Place::Corner, DialLook::Light, _) | (Place::Strip | Place::Tile, ..) => 0,
            // The ring is a dark disc in every look with colours.
            (Place::Ring, _, "" | "neutral") if !RING_OPEN.load(Ordering::Relaxed) => 0,
            (_, _, "lcd") => 0x00a9_b68d,
            (_, _, "amber") => 0x0017_0b02,
            (_, _, "blue") => 0x00a9_aec4,
            (_, _, "pixel") => 0x00df_e2e8,
            (Place::Corner, ..) => [0x00f9_f9f8, 0x0010_1319][usize::from(dark)],
            _ => [0x00ef_efee, 0][usize::from(dark)],
        };
        [16, 8, 0].map(|by| f64::from(rgb >> by & 255) / 255.0)
    }
    /// The light in the drop, where the page has its own: see Ground in the pages themselves.
    fn glow(app: &AppHandle, place: Place) -> Option<Glow> {
        let page = app.state::<Slide>().page();
        let ring = place == Place::Pointer || place == Place::Ring && !RING_OPEN.load(Ordering::Relaxed);
        if !(if ring { coloured(app) } else { lit(app) }) {
            return None;
        }
        let (hue, at, reach, rest) = match place {
            // They are small and bring their own light at once.
            Place::Corner | Place::Strip | Place::Tile => return None,
            Place::Pointer => ("sky", (0.5, 0.21), (0.78, 0.78), 0.5),
            Place::Ring if ring => ("teal", (0.5, 0.21), (0.78, 0.78), 0.5),
            Place::Now | Place::Center | Place::Canvas => ("sky", (0.5, 0.14), (0.72, 0.7), 0.42),
            Place::Question if page == "confirm" => ("steel", (0.8, 0.9), (1.25, 0.9), 0.42),
            Place::Question => ("clay", (0.24, 0.2), (1.25, 0.9), 0.42),
            _ => (super::hue_of(&page), (0.22, 0.03), (1.25, 0.5), if page == "today" { 0.3 } else { 0.42 }),
        };
        Some(Glow { hue: Hue::named(hue)?, at, reach, rest })
    }
    pub fn show(
        app: &AppHandle,
        to: Rect,
        edge: Option<Edge>,
        keyboard: bool,
        reduce: bool,
        place: Place,
    ) -> AppResult<()> {
        let shape = match (place, edge) {
            (Place::Ring, _) if !RING_OPEN.load(Ordering::Relaxed) => Shape::Circle,
            (Place::Pointer, _) => Shape::Circle,
            (Place::Corner, Some(e)) => Shape::Quarter(e),
            (Place::Corner, None) => Shape::Circle,
            (Place::Strip, Some(e)) => Shape::Bulge(e),
            (Place::Side, Some(e)) => Shape::Sheet(e),
            (Place::Now | Place::Center | Place::Question | Place::Canvas, _) => Shape::Hang,
            (Place::Tile, _) => Shape::Rise,
            _ => Shape::Card,
        };
        let look = panel::Look { ground: ground(app, place), glow: glow(app, place) };
        let from = match (place, tile(), edge) {
            (Place::Tile, Some((spot, _, dock, _)), _) => panel::From::Tile(spot, dock),
            (_, _, Some(e)) => panel::From::Edge(e),
            _ => panel::From::Air,
        };
        #[cfg(feature = "selftest")]
        if looks_only() {
            return on_main(move |m| panel::show(m, to, from, false, reduce, shape, look));
        }
        let range = (place == Place::Side).then(|| {
            let (min, _, max) = drawer(&app.state::<Slide>().page());
            (min.min(to.w), max)
        });
        on_main(move |m| {
            panel::width_range(m, range);
            panel::show(m, to, from, keyboard, reduce, shape, look);
        })?;
        if !keyboard && !NOTICE.load(Ordering::SeqCst) {
            let app = app.clone();
            std::thread::spawn(move || leave_with_pointer(&app));
        }
        Ok(())
    }
    /// The slider, from one edge to the other. The page hears of it while nothing of it can be seen.
    pub fn cross(app: &AppHandle, to: Rect, edge: Edge, keyboard: bool, reduce: bool) -> AppResult<()> {
        let look = panel::Look { ground: ground(app, Place::Strip), glow: None };
        let h = app.clone();
        let tell = move || {
            let app = h.clone();
            std::thread::spawn(move || announce(&app, true));
        };
        #[cfg(feature = "selftest")]
        if looks_only() {
            return on_main(move |m| panel::cross(m, to, edge, false, reduce, look, tell));
        }
        on_main(move |m| panel::cross(m, to, edge, keyboard, reduce, look, tell))?;
        if !keyboard {
            let app = app.clone();
            std::thread::spawn(move || leave_with_pointer(&app));
        }
        Ok(())
    }
    pub fn carry(_: &AppHandle, to: Rect) -> AppResult<()> {
        on_main(move |_| panel::carry(to.w, Shape::Circle))
    }
    pub fn hide(app: &AppHandle, _: Option<Edge>, reduce: bool) -> AppResult<()> {
        let app = app.clone();
        on_main(move |m| {
            panel::hide(m, reduce, move || {
                let app = app.clone();
                std::thread::spawn(move || announce(&app, false));
            });
        })
    }
    pub fn over_fullscreen(_: &AppHandle, on: bool) -> AppResult<()> {
        on_main(move |m| panel::set_over_fullscreen(m, on))
    }
    pub fn vanish(_: &AppHandle) -> AppResult<()> {
        on_main(panel::vanish)
    }
    fn how(p: &Prefs) -> panel::Calls {
        match p.edge_calls {
            Calls::Touch => panel::Calls::Touch,
            Calls::Push => panel::Calls::Push,
            Calls::Click => panel::Calls::Click,
        }
    }
    pub fn corner(app: &AppHandle, areas: Vec<(Rect, Rect, Edge)>, p: &Prefs) -> AppResult<()> {
        let (app, how, full) = (app.clone(), how(p), p.over_fullscreen);
        on_main(move |m| panel::set_corner(m, &areas, how, full, std::rc::Rc::new(move |e| on_event(&app, e))))
    }
    pub fn drag(_: &AppHandle) -> AppResult<()> {
        on_main(panel::drag)
    }
    pub fn edge_strip(app: &AppHandle, top: Vec<Rect>, areas: Vec<(Rect, Rect, Edge)>, p: &Prefs) -> AppResult<()> {
        let (app, how, full, reduce) = (app.clone(), how(p), p.over_fullscreen, reduce_motion(app));
        on_main(move |m| {
            ol_platform_macos::push::set_reduce(m, reduce);
            panel::set_edges(m, &top, &areas, how, full, std::rc::Rc::new(move |e| on_event(&app, e)));
        })
    }
}

#[cfg(windows)]
#[path = "slide_win.rs"]
mod surface;
#[cfg(windows)]
pub use surface::register as register_surface;

#[cfg(test)]
mod tests {
    use super::*;

    /// A drop has the colour of the page it becomes.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn hues_are_those_of_the_pages() {
        let text = include_str!("../../desktop-ui/src/look/hues.ts");
        let line = text.lines().find(|l| l.contains("today: \"ink\"")).unwrap();
        for (page, hue) in line.split(',').filter_map(|p| p.trim().split_once(": ")) {
            assert_eq!(hue_of(page), hue.trim_matches('"'), "{page}");
        }
    }

    #[test]
    fn stored_preferences_are_made_safe() {
        let p: Prefs = serde_json::from_str(r#"{"width": 9000, "edge": "left"}"#).unwrap();
        let p = p.cleaned();
        assert_eq!((p.width, p.edge, p.pinned, p.edge_trigger), (640.0, Edge::Left, false, cfg!(windows)));
        let held = |text: &str| serde_json::from_str::<Prefs>(text).unwrap().cleaned().dial_holds;
        assert_eq!(held(r#"{"dialHolds":["timer","volume","timer"]}"#), [DialJob::Timer, DialJob::Volume]);
        assert_eq!(held(r#"{"dialHolds":[]}"#), Prefs::default().dial_holds);
    }

    #[test]
    fn the_edges_listen_from_the_start_on_windows_unless_turned_off() {
        let on = |text: &str| {
            let p = serde_json::from_str::<Prefs>(text).unwrap();
            (p.edge_trigger, p.corner_dial, p.edge_opens_slider)
        };
        assert_eq!(on("{}"), (cfg!(windows), cfg!(windows), false));
        assert_eq!(on(r#"{"edgeTrigger": false, "cornerDial": false}"#), (false, false, false));
    }

    #[test]
    fn what_this_system_cannot_do_counts_as_off() {
        let p: Prefs =
            serde_json::from_str(r#"{"cornerDial": true, "allDisplays": true, "edgeTrigger": true}"#).unwrap();
        let on = |p: Prefs| (p.corner_dial, p.all_displays, p.edge_trigger);
        assert_eq!(on(p.clone().possible(true)), (true, true, true));
        assert_eq!(on(p.possible(false)), (false, false, true));
    }

    const AREA: Rect = Rect::new(-1280.0, 25.0, 1280.0, 775.0);
    fn display() -> Display {
        Display { id: "d".into(), name: "d".into(), frame: AREA, work_area: AREA, scale: 2.0, primary: false }
    }

    #[test]
    fn shared_edges_are_quiet() {
        let b = Rect::new(0., 0., 100., 100.);
        assert!(!outer(AREA, Edge::Right, b));
        assert!(!outer(b, Edge::Left, AREA));
        assert!(outer(b, Edge::Right, AREA));
        assert!(outer(AREA, Edge::Right, Rect::new(0., 800., 100., 100.)));
    }
    #[test]
    fn the_side_uses_the_screen_edge_and_keeps_the_menu_clear() {
        let mut d = display();
        d.frame = Rect::new(-1280., 0., 1280., 800.);
        d.work_area = Rect::new(-1220., 25., 1160., 775.);
        for edge in [Edge::Left, Edge::Right] {
            let r = Prefs { edge, ..Prefs::default() }.target(&d);
            assert!(r.y >= d.work_area.y);
            if HANGS {
                assert_eq!(
                    if edge == Edge::Left { r.x } else { r.x + r.w },
                    if edge == Edge::Left { -1280. } else { 0. }
                );
            }
        }
    }
    #[test]
    fn docked_panel_stays_inside_the_work_area_on_both_sides() {
        for edge in [Edge::Left, Edge::Right] {
            let r = Prefs { edge, ..Prefs::default() }.target(&display());
            assert_eq!(r.clamped_to(&AREA), r);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_narrow_legacy_panel_leaves_room_for_the_timer_without_changing_the_setting() {
        let slide = Slide {
            page: Mutex::new("progress".into()),
            prefs: Mutex::new(Slide::stored_prefs(Some(r#"{"width":320}"#))),
            subject: Mutex::default(),
            held: Mutex::default(),
            passive: Mutex::new(false),
        };
        assert_eq!(slide.prefs_at(Place::Side).width, 400.);
        assert_eq!(slide.prefs().width, 320.);
        assert_eq!(slide.prefs_at(Place::Strip).width, 320.);
        let mut prefs = Slide::stored_prefs(Some(r#"{"width":490}"#));
        assert!(crate::window_commands::PAGES.iter().all(|page| prefs.widths[*page] == 490.));
        prefs.widths.insert("today".into(), 432.);
        let restored = Slide::stored_prefs(Some(&serde_json::to_string(&prefs).unwrap()));
        assert_eq!(restored.widths["today"], 432.);
        assert_eq!(restored.widths["windows"], 490.);
    }

    #[test]
    fn sound_and_timer_are_at_the_right_and_light_at_the_left() {
        let all = [Subject::Volume, Subject::Brightness, Subject::Timer];
        assert_eq!(all.map(Subject::side), [Edge::Right, Edge::Left, Edge::Right]);
        assert_eq!([Edge::Left, Edge::Right].map(Subject::of), [Subject::Brightness, Subject::Volume]);
    }

    #[test]
    fn the_slider_is_at_its_own_side_wherever_the_panel_is() {
        for edge in [Edge::Left, Edge::Right] {
            for subject in [Subject::Volume, Subject::Brightness, Subject::Timer] {
                let s = Slide {
                    page: Mutex::new("slider".into()),
                    prefs: Mutex::new(Prefs { edge, ..Prefs::default() }),
                    subject: Mutex::new(subject),
                    held: Mutex::default(),
                    passive: Mutex::new(false),
                };
                let (p, side) = (s.prefs_at(Place::Strip), subject.side());
                let r = Place::Strip.target(&p, &display());
                let gap = if side == Edge::Left { r.x - AREA.x } else { AREA.x + AREA.w - r.x - r.w };
                assert!(gap.abs() < 1e-9 && r.clamped_to(&AREA) == r, "{subject:?} {r:?}");
                assert_eq!(edge_for(Place::Strip, &p), Some(side));
                assert_eq!(s.slider(), json!({ "edge": side, "target": subject }));
                // The dial and the panel stay where the user has them.
                assert!([Place::Corner, Place::Side].into_iter().all(|place| s.prefs_at(place).edge == edge));
            }
        }
    }

    #[test]
    fn a_pointer_on_the_slider_is_at_its_edge() {
        let at = |x| edge_at(x, &display());
        assert_eq!([AREA.x, AREA.x + 22.0].map(at), [Some(Edge::Left); 2]);
        assert_eq!([AREA.x + AREA.w - 1.0, AREA.x + AREA.w - 22.0].map(at), [Some(Edge::Right); 2]);
        // Somewhere else, or on the next screen.
        assert_eq!([AREA.x + 200.0, AREA.x + AREA.w / 2.0, AREA.x + AREA.w + 200.0].map(at), [None; 3]);
    }

    #[test]
    fn both_edges_listen_for_the_slider_and_for_nothing_else() {
        for edge in [Edge::Left, Edge::Right] {
            let p =
                |edge_trigger, edge_opens_slider| Prefs { edge, edge_trigger, edge_opens_slider, ..Prefs::default() };
            assert_eq!(listening(&p(true, true), false, None), [Edge::Left, Edge::Right]);
            // The Dock keeps its side, but not against the person's own choice.
            let other = if edge == Edge::Left { Edge::Right } else { Edge::Left };
            assert_eq!(listening(&p(true, true), false, Some(other)), [edge]);
            assert_eq!(listening(&p(true, true), false, Some(edge)), [Edge::Left, Edge::Right]);
            assert_eq!(listening(&p(true, false), false, None), [edge]);
            // Apps in Slide Over come from one side, whether or not the edge is wanted for anything else.
            for (trigger, slider) in [(true, true), (true, false), (false, true), (false, false)] {
                assert_eq!(listening(&p(trigger, slider), true, None), [edge]);
            }
            assert!(
                listening(&p(false, true), false, None).is_empty()
                    && listening(&p(false, false), false, None).is_empty()
            );
        }
    }
}
