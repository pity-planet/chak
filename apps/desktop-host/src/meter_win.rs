//! The window for how much the coding assistants have used, at an edge of the screen on Windows. A page draws the shape and
//! follows the pointer in it (`Meter.svelte`); this puts the window, cuts it to the shape, and carries it in the hand.

use crate::app::App;
use crate::commands::{read, NoArgs};
use ol_core::window::{Edge, Rect};
use ol_core::{parse_args, AppError, Router};
use ol_platform_windows::meter::{self, Do, Listener, MeterEvent, Ring, Sheet};
use ol_platform_windows::overlay::{self, Spot};
use ol_platform_windows::veil::{accompany, Companion};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "meter";
/// In points: the window, half the dot with a little room, and half the drop in the hand. As in `meter.rs` on the Mac.
const SIZE: (f64, f64) = (300.0, 520.0);
const NUB: (f64, f64) = (16.0, 66.0);
const MARGIN: f64 = NUB.1 / 2.0 + 4.0;
const HAND: f64 = 24.0;

struct Up {
    screen: Rect,
    monitor: String,
    area: Rect,
    k: f64,
    edge: Edge,
    height: f64,
    reduce: bool,
    listener: Listener,
}
impl Up {
    /// Where the middle of the dot is on the screen, and the upper left corner of the window.
    fn place(&self) -> (f64, Rect) {
        let (a, k) = (&self.area, self.k);
        let room = ol_platform_windows::veil::attached(self.screen, *a);
        let a = &room;
        let y = at_height(a, k, self.height);
        let (w, h) = (SIZE.0 * k, SIZE.1 * k);
        // Beside the dot, but so that all of it is on the screen.
        let top = if a.h <= h { a.y + (a.h - h) / 2.0 } else { (y - h / 2.0).clamp(a.y, a.y + a.h - h) };
        let x = if self.edge == Edge::Left { room.x } else { room.x + room.w - w };
        (y, Rect::new(x, top, w, h))
    }
    fn dot(&self) -> f64 {
        let (y, w) = self.place();
        (y - w.y) / self.k
    }
    fn nub(&self) -> Spot {
        let (y, w) = self.place();
        let (wide, tall) = (NUB.0 * self.k, NUB.1 * self.k);
        let x = if self.edge == Edge::Left { 0.0 } else { w.w - wide };
        Spot::Box(Rect::new(x, y - w.y - tall / 2.0, wide, tall))
    }
}
fn at_height(a: &Rect, k: f64, share: f64) -> f64 {
    let room = (a.h - 2.0 * MARGIN * k).max(0.0);
    a.y + a.h / 2.0 + (share.clamp(0.0, 1.0) - 0.5) * room
}
fn height_of(a: &Rect, k: f64, y: f64) -> f64 {
    let room = a.h - 2.0 * MARGIN * k;
    if room <= 0.0 {
        return 0.5;
    }
    ((y - a.y - MARGIN * k) / room).clamp(0.0, 1.0)
}

static FOLLOW: Mutex<Option<(isize, Rect)>> = Mutex::new(None);
fn follow() {
    crate::edges::follow();
    crate::bar::follow();
    let Some(up) = UP.try_lock().ok() else { return };
    let Some(u) = up.as_ref() else { return };
    let Ok(mut last) = FOLLOW.try_lock() else { return };
    if let Some((h, old)) = last.as_mut() {
        let at = u.place().1;
        if (at.x != old.x || at.y != old.y) && overlay::put(*h, at).is_ok() {
            *old = at
        }
    }
}
static UP: Mutex<Option<Up>> = Mutex::new(None);
static WATCH: Mutex<Option<Companion>> = Mutex::new(None);
static FIGURES: Mutex<(Vec<Ring>, Option<Sheet>)> = Mutex::new((Vec::new(), None));
/// What of the window takes the pointer now, in its pixels.
static SPOTS: Mutex<Vec<Spot>> = Mutex::new(Vec::new());
static TURN: AtomicU64 = AtomicU64::new(0);
fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(LABEL)?.hwnd().ok().map(|h| h.0 as isize)
}
/// Where it stands, and what it says. Without a place there is nothing to be seen.
pub fn can_notify(app: &AppHandle) -> bool {
    !app.state::<Arc<App>>().platform.is_locked()
        && !ol_platform_windows::dock::full()
        && held(&UP).is_some()
        && app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false))
        && ol_platform_windows::meter::can_notify()
}

fn view() -> Value {
    let f = held(&FIGURES).clone();
    let place = held(&UP).as_ref().map(|u| json!({ "side": u.edge, "dot": u.dot(), "scale":u.k, "reduce": u.reduce }));
    json!({ "turn": TURN.load(Ordering::SeqCst), "place": place, "rings": f.0, "sheet": f.1 })
}
fn tell(app: &AppHandle) {
    TURN.fetch_add(1, Ordering::SeqCst);
    app.state::<Arc<App>>().bus.publish("meter.changed", None, view());
}
fn build(app: &AppHandle) -> Option<isize> {
    if app.get_webview_window(LABEL).is_none() {
        let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#meter".into()))
            .title("Meter")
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
        if let Err(e) = w {
            eprintln!("meter: {e}");
        }
        let h = handle(app)?;
        app.run_on_main_thread(move || overlay::bare(h)).ok()?;
    }
    handle(app)
}
/// Puts the window to its place with only the dot of it there for the pointer.
fn stand(app: &AppHandle) {
    let Some(h) = build(app) else { return };
    let Some((at, nub)) = held(&UP).as_ref().map(|u| (u.place().1, u.nub())) else { return };
    let _ = overlay::put(h, at);
    *held(&FOLLOW) = Some((h, at));
    overlay::cut(h, &[nub]);
    *held(&SPOTS) = vec![nub];
    held(&WATCH).take();
    let _ = overlay::show(h);
    let owner = app.clone();
    *held(&WATCH) = accompany(h, move || {
        owner.state::<Arc<App>>().bus.publish("meter.fold", None, Value::Null);
    });
    tell(app);
}
pub fn reanchor(app: &AppHandle, screens: &[ol_core::window::Display]) {
    let Some(h) = handle(app) else { return };
    let (place, nub, redraw) = {
        let mut state = held(&UP);
        let Some(u) = state.as_mut() else { return };
        let Some(d) = screens.iter().find(|d| d.id == u.monitor).or_else(|| screens.iter().find(|d| d.primary)) else {
            return;
        };
        if d.frame == u.screen && d.work_area == u.area && d.scale == u.k {
            return;
        }
        // The page rebuilds its shape only when the local dot or scale changes.
        // An inset at the top can move the whole window without moving the dot inside it.
        let old = (u.dot(), u.k);
        u.screen = d.frame;
        u.area = d.work_area;
        u.k = d.scale;
        (u.place().1, u.nub(), old != (u.dot(), u.k))
    };
    let _ = overlay::put(h, place);
    *held(&FOLLOW) = Some((h, place));
    if redraw {
        overlay::cut(h, &[nub]);
        *held(&SPOTS) = vec![nub];
    }
    tell(app);
}
fn act(app: &AppHandle, what: Do) {
    match what {
        Do::Show { area, at: (edge, height), reduce, listener } => {
            let displays = app.state::<Arc<App>>().platform.list_displays().unwrap_or_default();
            let Some(d) = displays.iter().find(|d| d.work_area == area).or_else(|| displays.iter().find(|d| d.primary))
            else {
                return;
            };
            let d = ol_platform_windows::attachment::attached(d.clone());
            *held(&UP) = Some(Up {
                monitor: d.id,
                screen: d.frame,
                area: d.work_area,
                k: d.scale,
                edge,
                height,
                reduce,
                listener,
            });
            stand(app);
        }
        Do::Style { reduce } => {
            if let Some(u) = held(&UP).as_mut() {
                u.reduce = reduce;
            }
            tell(app);
        }
        Do::Hide => {
            held(&FOLLOW).take();
            held(&WATCH).take();
            if held(&UP).take().is_some() {
                tell(app);
            }
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
        }
        Do::Update(rings, sheet) => {
            *held(&FIGURES) = (rings, Some(sheet));
            tell(app);
        }
    }
}
pub fn listen(app: &AppHandle) {
    ol_platform_windows::veil::follow_edge(follow);
    let h = app.clone();
    meter::draw_with(Box::new(move |what| act(&h, what)));
}

/// The dot was taken hold of: a drop of it goes with the pointer until the button comes up, and flies to the nearer edge.
/// `(x, y)` is where the drop is in the window, in points.
fn carry(app: &AppHandle, x: f64, y: f64) {
    let Some(h) = handle(app) else { return };
    let Some((area, k, reduce)) = held(&UP).as_ref().map(|u| (u.area, u.k, u.reduce)) else { return };
    let pointer = |app: &AppHandle| app.cursor_position().ok().map(|p| (p.x, p.y));
    let (w, tall) = (SIZE.0 * k, SIZE.1 * k);
    let hold = |p: (f64, f64)| {
        let _ = overlay::put(h, Rect::new(p.0 - x * k, p.1 - y * k, w, tall));
    };
    let r = HAND * k;
    overlay::cut(h, &[Spot::Round(Rect::new(x * k - r, y * k - r, 2.0 * r, 2.0 * r))]);
    let mut at = pointer(app).unwrap_or((area.x, area.y));
    while overlay::pressed() {
        if let Some(p) = pointer(app) {
            let room = MARGIN * k;
            let low = (area.y + area.h - room).max(area.y + room);
            at = (p.0.clamp(area.x + r, area.x + area.w - r), p.1.clamp(area.y + room, low));
            hold(at);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let edge = if at.0 < area.x + area.w / 2.0 { Edge::Left } else { Edge::Right };
    let height = height_of(&area, k, at.1);
    let to = (if edge == Edge::Left { area.x } else { area.x + area.w }, at_height(&area, k, height));
    let way = (to.0 - at.0).hypot(to.1 - at.1) / k;
    let (start, whole) = (Instant::now(), 0.12 + way / 4000.0);
    loop {
        let t = start.elapsed().as_secs_f64() / whole;
        if reduce || t >= 1.0 {
            break;
        }
        let t = 1.0 - (1.0 - t).powi(3);
        hold((at.0 + (to.0 - at.0) * t, at.1 + (to.1 - at.1) * t));
        std::thread::sleep(Duration::from_millis(8));
    }
    let listener = held(&UP).as_mut().map(|u| {
        (u.edge, u.height) = (edge, height);
        u.listener.clone()
    });
    stand(app);
    if let Some(l) = listener {
        l(MeterEvent::Placed(edge, height));
    }
}

pub fn register(r: &mut Router, handle_: &AppHandle) {
    r.register(read("meter.now"), |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view())
    });
    // What of the window the shape covers from now on, in points; nothing is only the dot.
    let h = handle_.clone();
    r.register(read("meter.covers"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            boxes: Vec<[f64; 4]>,
            #[serde(default)]
            pinned: bool,
        }
        let Args { boxes, pinned } = parse_args(args)?;
        if boxes.len() > 8 || !boxes.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1000.0) {
            return Err(AppError::invalid("표시의 크기가 올바르지 않습니다."));
        }
        let spots = held(&UP).as_ref().map(|u| {
            let of =
                |b: &[f64; 4]| Spot::Box(Rect::new(b[0] * u.k, b[1] * u.k, b[2].max(0.0) * u.k, b[3].max(0.0) * u.k));
            if boxes.is_empty() {
                vec![u.nub()]
            } else {
                boxes.iter().map(of).collect()
            }
        });
        if let (Some(spots), Some(w)) = (spots, handle(&h)) {
            if let Some(watch) = held(&WATCH).as_ref() {
                watch.pin(pinned);
            }
            overlay::cut(w, &spots);
            *held(&SPOTS) = spots;
        }
        Ok(Value::Null)
    });
    // A page is told that the pointer left as soon as its window is cut anew, also when it did not. So it asks.
    let h = handle_.clone();
    r.register(read("meter.under"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let at = h.cursor_position().ok().zip(handle(&h).and_then(overlay::place));
        let under = at.is_some_and(|(p, w)| {
            let (x, y) = (p.x - w.x, p.y - w.y);
            let on = |s: &Spot| {
                let (Spot::Box(r) | Spot::Round(r)) = s;
                (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
            };
            held(&SPOTS).iter().any(on)
        });
        Ok(json!(under))
    });
    r.register(read("meter.tell"), |_, args| {
        #[derive(Deserialize)]
        #[serde(tag = "what", content = "value", rename_all = "snake_case")]
        enum Args {
            Opened,
            Period(usize),
            Show(usize),
            Budget(i32),
            Moved(Edge),
        }
        let e = match parse_args::<Args>(args)? {
            Args::Opened => MeterEvent::Opened,
            Args::Period(n) => MeterEvent::Period(n),
            Args::Show(n) => MeterEvent::Show(n),
            Args::Budget(by) => MeterEvent::Budget(by.signum()),
            Args::Moved(e) => MeterEvent::Moved(e),
        };
        let listener = held(&UP).as_ref().map(|u| u.listener.clone());
        if let Some(l) = listener {
            l(e);
        }
        Ok(Value::Null)
    });
    let h = handle_.clone();
    r.register(read("meter.grab"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            x: f64,
            y: f64,
        }
        let Args { x, y } = parse_args(args)?;
        if !(0.0..=SIZE.0).contains(&x) || !(0.0..=SIZE.1).contains(&y) {
            return Err(AppError::invalid("잡은 자리가 올바르지 않습니다."));
        }
        let h = h.clone();
        std::thread::spawn(move || carry(&h, x, y));
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_dot_stays_on_the_usable_screen() {
        let area = Rect::new(0.0, 0.0, 2880.0, 1700.0);
        for edge in [Edge::Left, Edge::Right] {
            for height in [0.0, 0.3, 0.5, 1.0] {
                let u = Up {
                    screen: area,
                    monitor: String::new(),
                    area,
                    k: 2.0,
                    edge,
                    height,
                    reduce: false,
                    listener: Arc::new(|_| {}),
                };
                let (y, w) = u.place();
                assert!(w.y >= 0.0 && w.y + w.h <= 1700.0 && (74.0..=1626.0).contains(&y), "{height}");
                assert!((height_of(&area, 2.0, y) - height).abs() < 1e-9);
                assert_eq!(
                    if edge == Edge::Left { w.x } else { w.x + w.w },
                    if edge == Edge::Left { 0.0 } else { 2880.0 }
                );
                assert!((y - w.y) / 2.0 - u.dot() < 1e-9);
            }
        }
    }
}
