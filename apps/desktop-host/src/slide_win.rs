//! The panel on Windows: a clear window whose page cuts itself to the form and lets it flow (`look/liquid.ts`). Here the
//! window gets its place before the form comes, and is taken away once the form is back in the edge. A form that stands
//! free falls there as a drop (`air`).

use super::*;
use crate::air;
use ol_platform_windows::overlay::{self, Spot};
use ol_platform_windows::push::{self, Owner, Place as Place_, Said, Zone};
use ol_platform_windows::shade;
use std::sync::atomic::AtomicU64;
use std::sync::Condvar;
use std::thread::sleep;
use std::time::Duration;
use tauri::WindowEvent;

/// Until the form is back in the edge, and until it has settled after it came.
const BACK: Duration = Duration::from_millis(265);
const SETTLED: Duration = Duration::from_millis(1000);
/// When the form is nearly there, its shadow comes.
const NEARLY: Duration = Duration::from_millis(380);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Card,
    Circle,
    Quarter,
    Bulge,
    Sheet,
    Hang,
    /// On the Dock, out of one of its tiles.
    Rise,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Circle => "circle",
            Self::Quarter => "quarter",
            Self::Bulge => "bulge",
            Self::Sheet => "sheet",
            Self::Hang => "hang",
            Self::Rise => "rise",
        }
    }
    fn of(place: Place, edge: Option<Edge>) -> Self {
        match (place, edge) {
            (Place::Ring, _) if !RING_OPEN.load(Ordering::Relaxed) => Self::Circle,
            (Place::Pointer, _) | (Place::Corner, None) => Self::Circle,
            (Place::Corner, Some(_)) => Self::Quarter,
            (Place::Strip, Some(_)) => Self::Bulge,
            (Place::Side, Some(_)) => Self::Sheet,
            (Place::Tile, _) => Self::Rise,
            (Place::Now | Place::Center | Place::Question | Place::Canvas, _) => Self::Hang,
            _ => Self::Card,
        }
    }
    fn free(self) -> bool {
        matches!(self, Self::Card | Self::Circle)
    }
}
#[derive(Debug, Clone, PartialEq)]
struct Up {
    kind: Kind,
    edge: Option<Edge>,
    at: Rect,
    screen: Display,
}
#[derive(Default)]
struct Talk {
    ready: bool,
    now: Value,
}

/// Raised by every show and hide, so that an older one ends.
static TURN: AtomicU64 = AtomicU64::new(0);
/// On its way back into the edge, still to be seen; and falling, not yet to be seen.
static LEAVING: AtomicBool = AtomicBool::new(false);
static COMING: AtomicBool = AtomicBool::new(false);
static UP: Mutex<Option<Up>> = Mutex::new(None);
static TALK: Mutex<Talk> = Mutex::new(Talk { ready: false, now: Value::Null });
static HEARD: Condvar = Condvar::new();

fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn window(app: &AppHandle) -> Option<(WebviewWindow, isize)> {
    let w = app.get_webview_window(LABEL)?;
    let h = w.hwnd().ok()?.0 as isize;
    Some((w, h))
}
fn next() -> u64 {
    TURN.fetch_add(1, Ordering::SeqCst) + 1
}
fn is_now(turn: u64) -> bool {
    TURN.load(Ordering::SeqCst) == turn
}

/// What the page is told to do, and when it asks for it.
fn tell(app: &AppHandle, turn: u64, way: &str, up: &Up, fresh: bool, whole: bool, reduce: bool) {
    let k = up.screen.scale;
    let from = tile().filter(|_| up.kind == Kind::Rise);
    let from = from.map(|(spot, ..)| [(spot.x - up.at.x) / k, (spot.x + spot.w - up.at.x) / k]);
    let flow = json!({
        "from": from,
        "turn": turn, "way": way, "kind": up.kind.name(), "edge": up.edge, "w": up.at.w / k, "h": up.at.h / k,
        "page": app.state::<Slide>().page(), "fresh": fresh, "whole": whole, "reduce": reduce,
    });
    held(&TALK).now = flow.clone();
    app.state::<Arc<App>>().bus.publish("slide.flow", None, flow);
}
pub fn register(r: &mut ol_core::Router) {
    r.register(crate::commands::read("slide.flow"), |_, args| {
        ol_core::parse_args::<crate::commands::NoArgs>(args)?;
        let mut t = held(&TALK);
        t.ready = true;
        let now = t.now.clone();
        drop(t);
        HEARD.notify_all();
        Ok(now)
    });
}

pub fn install(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
    *held(&TALK) = Talk::default();
    let h = w.hwnd().map_err(ui)?.0 as isize;
    app.run_on_main_thread(move || overlay::bare(h)).map_err(ui)?;
    let app = app.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::Resized(size) => {
            let mut current = held(&UP);
            if let Some(up) = current.as_mut().filter(|u| matches!(u.kind, Kind::Card | Kind::Sheet)) {
                let (width, height) = (size.width as f64, size.height as f64);
                if width > 0. && height > 0. && (up.at.w != width || up.at.h != height) {
                    up.at.w = width;
                    up.at.h = height;
                    overlay::cut(h, &spots(up));
                }
            }
            drop(current);
            moved(&app);
        }
        WindowEvent::Moved(_) => moved(&app),
        WindowEvent::Focused(false) if !LEAVING.load(Ordering::SeqCst) => {
            let slide = app.state::<Slide>();
            let stays = match place_of(&slide.page()) {
                // The ring has to survive the trip to the Explorer, and a drawing is not thrown away because of a click.
                Place::Ring | Place::Canvas => true,
                Place::Side => slide.prefs().pinned,
                _ => free().is_some(),
            };
            if !stays {
                let app = app.clone();
                std::thread::spawn(move || super::hide(&app));
            }
        }
        _ => {}
    });
    Ok(())
}
/// Where a pull or a resize by hand ends counts, not every step of it.
fn moved(app: &AppHandle) {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    let floats = free().is_some()
        || app.state::<Slide>().prefs().mode == Mode::Floating
            && held(&UP).as_ref().is_some_and(|u| u.kind == Kind::Card)
            && place_of(&app.state::<Slide>().page()) == Place::Side;
    if !floats {
        return;
    }
    let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    // It does not run after a form that is pulled.
    shade::hide(LABEL);
    let app = app.clone();
    std::thread::spawn(move || {
        // Still held as long as the button is down, however long it rests.
        loop {
            sleep(Duration::from_millis(250));
            if LATEST.load(Ordering::SeqCst) != turn {
                return;
            }
            if !overlay::pressed() {
                break;
            }
        }
        let Some((_, h)) = window(&app).filter(|_| is_visible(&app)) else { return };
        let Some(r) = overlay::place(h) else { return };
        let up = held(&UP).as_ref().map(|u| Up {
            at: r,
            screen: air::screen_of(&app, &r).unwrap_or(u.screen.clone()),
            ..u.clone()
        });
        if let Some(f) = up.as_ref().and_then(form) {
            shade::show(LABEL, h, f);
        }
        if free().is_some() {
            super::let_go(&app, r);
        } else {
            if let Some(u) = held(&UP).as_mut() {
                u.at = r;
            }
            let slide = app.state::<Slide>();
            let page = slide.page();
            let k = up.as_ref().map_or(1., |u| u.screen.scale);
            let _ = slide.change(&app, |p| {
                if place_of(&page) == Place::Side && p.floating.is_none_or(|old| old.w != r.w) {
                    p.widths.insert(page.clone(), drawer_width(&page, Some(r.w / k), WIDTH.1));
                }
                p.floating = Some(r);
            });
        }
    });
}

pub fn is_visible(app: &AppHandle) -> bool {
    COMING.load(Ordering::SeqCst)
        || !LEAVING.load(Ordering::SeqCst) && window(app).is_some_and(|(w, _)| w.is_visible().unwrap_or(false))
}

/// The way of a form that stands free, from the edge it is nearest to.
fn way(app: &AppHandle, up: &Up) -> air::Way {
    let page = app.state::<Slide>().page();
    let ring = up.kind == Kind::Circle;
    let glow = match place_of(&page) {
        Place::Corner => None,
        Place::Pointer => Some(("sky", (0.5, 0.21), (0.78, 0.78), 0.5)),
        Place::Ring if ring => Some(("teal", (0.5, 0.21), (0.78, 0.78), 0.5)),
        Place::Ring => Some(("teal", (0.24, 0.05), (1.25, 0.5), 0.42)),
        _ => Some((hue_of(&page), (0.22, 0.03), (1.25, 0.5), if page == "today" { 0.3 } else { 0.42 })),
    };
    let (side, at) = air::nearest(&up.screen.frame, &up.at);
    let radius = if ring { up.at.w / up.screen.scale / 2.0 } else { 20.0 };
    air::Way { screen: up.screen.clone(), side, at, window: up.at, radius, glow }
}

/// What of the window is there for the pointer once the form has settled: the form, and nothing of the room beside it.
fn spots(up: &Up) -> Vec<Spot> {
    let (w, h, k) = (up.at.w, up.at.h, up.screen.scale);
    let (e, left) = (END_ROOM * k, up.edge == Some(Edge::Left));
    // A little more than the form, so that its soft rim is not cut.
    let at_side = |depth: f64, y: f64, tall: f64| {
        Spot::Box(Rect::new(if left { 0.0 } else { w - depth }, y - k, depth, tall + 2.0 * k))
    };
    match up.kind {
        Kind::Sheet => vec![at_side(w, e, h - 2.0 * e), at_side(e, 0.0, h)],
        Kind::Hang => {
            vec![Spot::Box(Rect::new(e - k, 0.0, w - 2.0 * (e - k), h)), Spot::Box(Rect::new(0.0, 0.0, w, e))]
        }
        Kind::Rise => {
            vec![Spot::Box(Rect::new(e - k, 0.0, w - 2.0 * (e - k), h)), Spot::Box(Rect::new(0.0, h - e, w, e))]
        }
        Kind::Bulge => vec![at_side(w - (EDGE_ROOM - 2.0) * k, e, h - 2.0 * e), at_side(14.0 * k, 0.0, h)],
        Kind::Quarter => vec![at_side(w - (CORNER_ROOM - 18.0) * k, 0.0, h - (CORNER_ROOM - 18.0) * k)],
        Kind::Circle => vec![Spot::Round(Rect::new(-k, -k, w + 2.0 * k, h + 2.0 * k))],
        Kind::Card => vec![Spot::Box(Rect::new(0.0, 0.0, w, h))],
    }
}

/// The form as its shadow follows it. Those that are only a bulge of the edge have none.
fn form(up: &Up) -> Option<shade::Form> {
    let (r, k) = (up.at, up.screen.scale);
    let (e, on) = (END_ROOM * k, 60.0 * k);
    let (at, radius) = match up.kind {
        // On into the edge it hangs on, where nothing ends.
        Kind::Sheet => {
            let x = if up.edge == Some(Edge::Left) { r.x - on } else { r.x };
            (Rect::new(x, r.y + e, r.w + on, r.h - 2.0 * e), 20.0)
        }
        Kind::Hang => (Rect::new(r.x + e, r.y - on, r.w - 2.0 * e, r.h + on), 20.0),
        Kind::Rise => (Rect::new(r.x + e, r.y, r.w - 2.0 * e, r.h), 20.0),
        Kind::Card => (r, 20.0),
        Kind::Circle => (r, r.w / 2.0 / k),
        Kind::Bulge | Kind::Quarter => return None,
    };
    Some(shade::Form { at, radius: radius * k, within: up.screen.frame, scale: k })
}

pub fn show(
    app: &AppHandle,
    to: Rect,
    edge: Option<Edge>,
    keyboard: bool,
    reduce: bool,
    place: Place,
) -> AppResult<()> {
    #[cfg(feature = "selftest")]
    let keyboard = keyboard && !looks_only();
    let Some((w, h)) = window(app) else { return Ok(()) };
    let screen = match air::screen_of(app, &to) {
        Some(d) => d,
        None => display_in_use(app)?,
    };
    w.set_min_size(None::<tauri::LogicalSize<f64>>).map_err(ui)?;
    w.set_max_size(None::<tauri::LogicalSize<f64>>).map_err(ui)?;
    if place == Place::Side {
        let (min, _, max) = drawer(&app.state::<Slide>().page());
        let available = room(&screen).w / screen.scale;
        w.set_max_size(Some(tauri::LogicalSize::new(max.min(available), screen.frame.h / screen.scale))).map_err(ui)?;
        w.set_min_size(Some(tauri::LogicalSize::new(min.min(available), 1.))).map_err(ui)?;
    }
    let up = Up { kind: Kind::of(place, edge), edge, at: to, screen };
    // Nothing is shown before its page is there: a clear window without one would only swallow clicks.
    {
        let t = held(&TALK);
        let _ = HEARD.wait_timeout_while(t, Duration::from_millis(3000), |t| !t.ready);
    }
    shade::hide(LABEL);
    let turn = next();
    let seen = w.is_visible().unwrap_or(false);
    // One that is just going turns around.
    LEAVING.store(false, Ordering::SeqCst);
    let mut whole = false;
    // What is under a held button has to be there at once, and spreads from its own middle.
    if up.kind.free() && place != Place::Pointer && !seen && !reduce {
        COMING.store(true, Ordering::SeqCst);
        *held(&UP) = Some(up.clone());
        whole = air::come(app, &way(app, &up));
        if !is_now(turn) {
            return Ok(());
        }
        COMING.store(false, Ordering::SeqCst);
    }
    overlay::put(h, to)?;
    overlay::whole(h);
    let old = held(&UP).replace(up.clone());
    let fresh = !seen || old.is_none_or(|old| old.kind != up.kind || old.edge != up.edge);
    if whole {
        // Drawn before anybody sees it, or the last form would be there for a moment.
        tell(app, turn, "come", &up, fresh, whole, reduce);
        sleep(Duration::from_millis(30));
    }
    if keyboard {
        w.show().map_err(ui)?;
        w.set_focus().map_err(ui)?;
    } else {
        overlay::show(h)?;
    }
    if !whole {
        tell(app, turn, "come", &up, fresh, whole, reduce);
    }
    if !keyboard && !NOTICE.load(Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || leave_with_pointer(&app));
    }
    std::thread::spawn(move || {
        sleep(NEARLY);
        if let Some(f) = form(&up).filter(|_| is_now(turn)) {
            shade::show(LABEL, h, f);
        }
        sleep(SETTLED - NEARLY);
        if is_now(turn) {
            if let Some(current) = held(&UP).as_ref() {
                overlay::cut(h, &spots(current));
            }
        }
    });
    Ok(())
}

/// A panel that an edge opened, and that nobody has begun to use, leaves again with the pointer. As on the Mac.
fn leave_with_pointer(app: &AppHandle) {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    let mut away = None;
    while away != Some(3) {
        sleep(Duration::from_millis(250));
        // Called to another place since then, where this begins anew.
        if LATEST.load(Ordering::SeqCst) != turn {
            return;
        }
        let slide = app.state::<Slide>();
        let now = slide.page() == "now";
        let typing = !now && window(app).is_some_and(|(w, _)| w.is_focused().unwrap_or(false));
        if typing
            || NOTICE.load(Ordering::SeqCst)
            || !is_visible(app)
            || !*slide.passive()
            || (!now && (slide.prefs().pinned || free().is_some()))
        {
            return;
        }
        if now && away.is_none() {
            away = Some(0);
        }
        // The margin spans the gap between the edge of the screen and the panel.
        let margin = if away.is_some() { 20.0 } else { 0.0 };
        away = left(away, near_pointer(app, margin));
    }
    let _ = super::hide(app);
}
/// Whether the pointer is on the panel or within so many points of it.
fn near_pointer(app: &AppHandle, margin: f64) -> bool {
    let up = held(&UP).as_ref().map(|u| (u.at, margin * u.screen.scale));
    let (Some((r, m)), Ok(p)) = (up, app.cursor_position()) else { return false };
    (r.x - m..=r.x + r.w + m).contains(&p.x) && (r.y - m..=r.y + r.h + m).contains(&p.y)
}

fn away(w: &WebviewWindow, h: isize) {
    // Tauri only takes away what it has shown itself.
    let _ = w.hide();
    overlay::hide(h);
}
pub fn hide(app: &AppHandle, _: Option<Edge>, reduce: bool) -> AppResult<()> {
    let Some((w, h)) = window(app).filter(|_| is_visible(app)) else { return Ok(()) };
    let Some(up) = held(&UP).clone() else { return Ok(()) };
    let turn = next();
    if COMING.swap(false, Ordering::SeqCst) {
        // Called back before it arrived.
        air::go(app, &way(app, &up));
        announce(app, false);
        return Ok(());
    }
    shade::hide(LABEL);
    LEAVING.store(true, Ordering::SeqCst);
    // At once, so that no key pressed meanwhile ends up in a panel that is just going.
    overlay::give_back_from_panel();
    if up.kind.free() && !reduce {
        air::go(app, &way(app, &up));
    } else {
        overlay::whole(h);
        tell(app, turn, "go", &up, false, false, reduce);
        sleep(if reduce { Duration::from_millis(70) } else { BACK });
    }
    if is_now(turn) {
        away(&w, h);
        tell(app, next(), "none", &up, false, false, false);
        LEAVING.store(false, Ordering::SeqCst);
        announce(app, false);
    }
    Ok(())
}
/// The slider goes back into its edge and comes out of the other one. It stays there unseen in between, so that no key
/// pressed meanwhile ends up in another app.
pub fn cross(app: &AppHandle, to: Rect, edge: Edge, keyboard: bool, reduce: bool) -> AppResult<()> {
    shade::hide(LABEL);
    let (turn, up) = (next(), held(&UP).clone());
    if let (Some(up), Some((_, h))) = (up, window(app)) {
        overlay::whole(h);
        tell(app, turn, "go", &up, false, false, reduce);
        sleep(if reduce { Duration::from_millis(70) } else { BACK });
        if !is_now(turn) {
            return Ok(());
        }
    }
    held(&UP).take();
    announce(app, true);
    show(app, to, Some(edge), keyboard, reduce, Place::Strip)
}
pub fn carry(app: &AppHandle, to: Rect) -> AppResult<()> {
    let Some((w, h)) = window(app) else { return Ok(()) };
    let screen = match air::screen_of(app, &to) {
        Some(d) => d,
        None => display_in_use(app)?,
    };
    let up = Up { kind: Kind::Circle, edge: None, at: to, screen };
    overlay::put(h, to)?;
    overlay::whole(h);
    tell(app, next(), "come", &up, true, true, false);
    *held(&UP) = Some(up);
    w.start_dragging().map_err(ui)
}
/// Exclusive full screen always wins on Windows; there is nothing to set.
pub fn over_fullscreen(_: &AppHandle, _on: bool) -> AppResult<()> {
    Ok(())
}
pub fn vanish(app: &AppHandle) -> AppResult<()> {
    shade::hide(LABEL);
    let turn = next();
    if let (Some((w, h)), Some(up)) = (window(app), held(&UP).take()) {
        LEAVING.store(true, Ordering::SeqCst);
        tell(app, turn, "none", &up, false, false, false);
        away(&w, h);
        LEAVING.store(false, Ordering::SeqCst);
        COMING.store(false, Ordering::SeqCst);
    }
    Ok(())
}
pub fn resize(app: &AppHandle, width: f64) -> AppResult<()> {
    let Some((_, h)) = window(app) else { return Ok(()) };
    let Some(mut up) = held(&UP).clone() else { return Ok(()) };
    let area = room(&up.screen);
    let w = (width * up.screen.scale).round().min(area.w);
    if up.edge == Some(Edge::Right) {
        up.at.x = area.x + area.w - w;
    } else {
        up.at.x = up.at.x.min(area.x + area.w - w).max(area.x);
    }
    up.at.w = w;
    overlay::put(h, up.at)?;
    overlay::cut(h, &spots(&up));
    if let Some(f) = form(&up) {
        shade::show(LABEL, h, f);
    }
    *held(&UP) = Some(up);
    Ok(())
}

pub fn drag(app: &AppHandle) -> AppResult<()> {
    window(app).map_or(Ok(()), |(w, _)| w.start_dragging().map_err(ui))
}
/// Stretches of the edges as `push` watches them, out of a screen, the place and the room at it.
fn zones(app: &AppHandle, p: &Prefs, all: Vec<(Rect, Place_, Rect)>) -> Vec<Zone> {
    let displays = app.state::<Arc<App>>().platform.list_displays().unwrap_or_default();
    let scale = |f: &Rect| displays.iter().find(|d| d.frame == *f).map_or(1.0, |d| d.scale);
    all.into_iter()
        .map(|(screen, place, area)| {
            let k = scale(&screen);
            let area = match place {
                Place_::Side(e) => {
                    let x = if e == Edge::Left { screen.x } else { screen.x + screen.w - 2.0 };
                    Rect::new(x, area.y + 60.0 * k, 2.0, (area.h - 120.0 * k).max(1.0))
                }
                // The middle of it, where no window has its buttons.
                Place_::Top => Rect::new(screen.x + screen.w / 3.0, screen.y, screen.w / 3.0, 2.0),
                Place_::Corner(e) => {
                    let x = if e == Edge::Left { screen.x } else { screen.x + screen.w - 4.0 * k };
                    Rect::new(x, screen.y, 4.0 * k, 4.0 * k)
                }
            };
            let (second, click) = (p.edge_calls == Calls::Push, p.edge_calls == Calls::Click);
            Zone { screen, area, place, scale: k, second, click, in_full: p.over_fullscreen }
        })
        .collect()
}
/// Shows the bulge, and does what waits behind the edge once it was pushed.
fn listener(app: &AppHandle, open: fn(&AppHandle, Place_)) -> push::Listener {
    let app = app.clone();
    Arc::new(move |z, said| {
        crate::edges::show(&app, &z, said);
        if said == Said::Open {
            let app = app.clone();
            std::thread::spawn(move || {
                let state = app.state::<Arc<App>>();
                if !state.is_paused() && !state.platform.is_locked() {
                    open(&app, z.place);
                    if is_visible(&app) {
                        state.bus.publish("tour.edge", None, json!({}));
                    }
                }
            });
        }
    })
}
pub fn corner(app: &AppHandle, areas: Vec<(Rect, Rect, Edge)>, p: &Prefs) -> AppResult<()> {
    let all = zones(app, p, areas.into_iter().map(|(s, r, e)| (s, Place_::Corner(e), r)).collect());
    let open = |app: &AppHandle, _| {
        if !is_visible(app) {
            let _ = super::show(app, Some("dial"), false);
        }
    };
    push::set(Owner::Corner, all, listener(app, open));
    Ok(())
}
pub fn edge_strip(app: &AppHandle, top: Vec<Rect>, areas: Vec<(Rect, Rect, Edge)>, p: &Prefs) -> AppResult<()> {
    crate::edges::prepare(app);
    let handle = app.clone();
    ol_platform_windows::veil::configure(
        p.edge_calls == Calls::Push,
        p.edge_calls == Calls::Click,
        Arc::new(move |z, said| crate::edges::show(&handle, &z, said)),
    );
    let sides = zones(app, p, areas.into_iter().map(|(s, r, e)| (s, Place_::Side(e), r)).collect());
    let open = |app: &AppHandle, place| {
        let Place_::Side(edge) = place else { return };
        if let Err(e) = touched(app, edge) {
            crate::alarm::trouble(app, "Slide Over", &e.message);
        }
    };
    push::set(Owner::Sides, sides, listener(app, open));
    let above = zones(app, p, top.into_iter().map(|s| (s, Place_::Top, s)).collect());
    let open = |app: &AppHandle, _| {
        use crate::bar::{Bar, Top};
        let top = app.state::<Bar>().prefs().top;
        // The search takes the place of whatever is open.
        if is_visible(app) && (top != Top::Search || super::shows(app, "palette")) {
            return;
        }
        let _ = match top {
            Top::Now => super::show(app, Some("now"), false),
            Top::Search => super::show(app, Some("palette"), true),
            Top::Notices => ol_platform_windows::actions::notices(),
            Top::Off => Ok(()),
        };
    };
    push::set(Owner::Top, above, listener(app, open));
    Ok(())
}
