//! One card of the dashboard on its own on Windows, as `pip.rs` does it on the Mac: small, on top of everything, where the
//! user put it. Close to a side of the screen it hangs on that as a drop; elsewhere it stands free.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::window::{display_for, Display, Rect};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ModuleId, Router};
use ol_platform_windows::overlay::{self, Spot};
use ol_platform_windows::shade;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "pip";
const KEY: &str = "pip";
const CARDS: &[&str] =
    &["clock", "alarm", "weather", "schedule", "timer", "checks", "habits", "days", "battery", "usage", "agent"];
/// In points, and the room above and below for the hollows of one that hangs.
const SIZES: [(f64, f64); 3] = [(132.0, 132.0), (196.0, 188.0), (300.0, 280.0)];
const END: f64 = 31.0;
/// Until a drop is back in its edge.
const BACK: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    card: Option<String>,
    size: usize,
    /// Upper left corner; `None` is the usual place.
    at: Option<(f64, f64)>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { card: None, size: 1, at: None }
    }
}
fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save(app: &App, p: &Prefs) -> AppResult<()> {
    let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
    app.store().set_setting(KEY, &text)
}

/// The card as it stands on the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Up {
    at: Rect,
    side: Option<&'static str>,
    k: f64,
}
impl Up {
    fn window(&self) -> Rect {
        let end = if self.side.is_some() { END * self.k } else { 0.0 };
        Rect::new(self.at.x, self.at.y - end, self.at.w, self.at.h + 2.0 * end)
    }
    /// On into the side it hangs on, where nothing ends.
    fn form(&self, within: Rect) -> shade::Form {
        let (r, on) = (self.at, 60.0 * self.k);
        let at = match self.side {
            None => r,
            Some("left") => Rect::new(r.x - on, r.y, r.w + on, r.h),
            Some(_) => Rect::new(r.x, r.y, r.w + on, r.h),
        };
        shade::Form { at, radius: 20.0 * self.k, within, scale: self.k }
    }
    fn spots(&self) -> Vec<Spot> {
        let (w, e) = (self.window(), END * self.k);
        match self.side {
            None => vec![Spot::Box(Rect::new(0.0, 0.0, w.w, w.h))],
            Some(side) => vec![
                Spot::Box(Rect::new(0.0, e - 1.0, w.w, w.h - 2.0 * e + 2.0)),
                Spot::Box(Rect::new(if side == "left" { 0.0 } else { w.w - e }, 0.0, e, w.h)),
            ],
        }
    }
}
#[derive(Default)]
struct Talk {
    ready: bool,
    turn: u64,
    now: Value,
    up: Option<Up>,
}
static TALK: Mutex<Talk> = Mutex::new(Talk { ready: false, turn: 0, now: Value::Null, up: None });
static HEARD: Condvar = Condvar::new();
fn talk() -> MutexGuard<'static, Talk> {
    TALK.lock().unwrap_or_else(PoisonError::into_inner)
}
fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(LABEL)?.hwnd().ok().map(|h| h.0 as isize)
}
fn tell(app: &AppHandle, way: &str, up: &Up, fresh: bool, whole: bool) -> u64 {
    let (w, k) = (up.window(), up.k);
    let mut t = talk();
    t.turn += 1;
    t.now = json!({
        "turn": t.turn, "way": way, "kind": if up.side.is_some() { "sheet" } else { "card" }, "edge": up.side,
        "w": w.w / k, "h": w.h / k, "page": LABEL, "fresh": fresh, "whole": whole,
        "reduce": crate::slide::reduce_motion(app),
    });
    let (turn, now) = (t.turn, t.now.clone());
    drop(t);
    app.state::<Arc<App>>().bus.publish("pip.flow", None, now);
    turn
}
fn build(app: &AppHandle) -> AppResult<isize> {
    let ui = |_| AppError::internal("카드를 띄우지 못했습니다.");
    if app.get_webview_window(LABEL).is_none() {
        talk().ready = false;
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#pip".into()))
            .title("Card")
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
    let waited = HEARD.wait_timeout_while(talk(), Duration::from_millis(3000), |t| !t.ready);
    drop(waited);
    handle(app).ok_or_else(|| AppError::internal("카드를 띄우지 못했습니다."))
}
fn put(h: isize, up: &Up) -> AppResult<()> {
    overlay::put(h, up.window())?;
    overlay::cut(h, &up.spots());
    overlay::show(h)
}

/// Shows or hides the card as the settings, the module and pause want it. Never on the thread of a window.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let state = app.state::<Arc<App>>().inner().clone();
    let p = load(&state);
    let enabled = state.is_enabled(ModuleId::Window) && state.is_enabled(ModuleId::Focus);
    if p.card.is_none() || !enabled || state.is_paused() {
        let up = talk().up.take();
        shade::hide(LABEL);
        if let (Some(up), Some(h)) = (up, handle(app)) {
            let turn = tell(app, "go", &up, false, false);
            std::thread::sleep(BACK);
            if talk().turn == turn {
                overlay::hide(h);
            }
        }
        if let Some(w) = app.get_webview_window(LABEL).filter(|_| !enabled) {
            let _ = w.destroy();
        }
        state.bus.publish("pip.changed", None, json!({ "card": null, "size": p.size }));
        return Ok(());
    }
    let h = build(app)?;
    let displays: Vec<_> =
        state.platform.list_displays()?.into_iter().map(ol_platform_windows::attachment::attached).collect();
    let main =
        displays.iter().find(|d| d.primary).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
    let size = SIZES[p.size.min(SIZES.len() - 1)];
    // The place may be on a screen with another scale, or on one that is gone.
    let spot =
        p.at.unwrap_or((main.frame.x + main.frame.w - size.0 * main.scale, main.work_area.y + 56.0 * main.scale));
    let near = display_for(&Rect::new(spot.0, spot.1, size.0, size.1), &displays).unwrap_or(main);
    // A stored point can be an entire taskbar width away after auto-hide.
    let side = talk().up.and_then(|u| u.side);
    let up = settled(spot, size, near, side);
    // The page has to know the card and its side before it is seen.
    state.bus.publish("pip.changed", None, json!({ "card": p.card, "size": p.size, "side": up.side }));
    let old = talk().up.replace(up);
    put(h, &up)?;
    let same = old.is_some_and(|o| o.side == up.side && o.at.w == up.at.w);
    let turn = tell(app, "come", &up, old.is_none() || !same, old.is_some());
    let frame = near.frame;
    std::thread::spawn(move || {
        // The form is nearly there.
        std::thread::sleep(Duration::from_millis(380));
        if talk().turn == turn {
            shade::show(LABEL, h, up.form(frame));
        }
    });
    Ok(())
}
/// Close to a side of the screen the card hangs on it, without a gap. Elsewhere it stays where it was put.
fn settled((x, y): (f64, f64), (w, h): (f64, f64), d: &Display, side: Option<&str>) -> Up {
    let (k, a, f) = (d.scale, &d.work_area, &d.work_area);
    let (w, h, near, room) = (w * k, h * k, 30.0 * k, 34.0 * k);
    // Up and down it leaves room for its hollows.
    let y = y.clamp(a.y + room, (a.y + a.h - h - room).max(a.y + room));
    let x = if side == Some("left") || (side.is_none() && x <= d.frame.x + near) {
        f.x
    } else if side == Some("right") || x + w >= d.frame.x + d.frame.w - near {
        f.x + f.w - w
    } else {
        x
    };
    let x = x.clamp(f.x, (f.x + f.w - w).max(f.x));
    let (x, side) = if x - f.x < near {
        (f.x, Some("left"))
    } else if f.x + f.w - x - w < near {
        (f.x + f.w - w, Some("right"))
    } else {
        (x, None)
    };
    Up { at: Rect::new(x, y, w, h), side, k }
}

pub fn reanchor(app: &AppHandle) {
    if talk().up.is_some_and(|u| u.side.is_some()) {
        let _ = refresh(app);
    }
}

pub fn register(r: &mut Router, handle_: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Focus), ..s };
    r.register(read("pip.flow"), |_, args| {
        parse_args::<NoArgs>(args)?;
        let mut t = talk();
        t.ready = true;
        let now = t.now.clone();
        drop(t);
        HEARD.notify_all();
        Ok(now)
    });
    let h = handle_.clone();
    r.register(on(read("pip.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let p = load(&h.state::<Arc<App>>());
        Ok(json!({ "card": p.card, "size": p.size, "side": talk().up.and_then(|u| u.side) }))
    });
    let h = handle_.clone();
    r.register(on(write("pip.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// An empty name puts the card away.
            card: Option<String>,
            size: Option<usize>,
        }
        let a: Args = parse_args(args)?;
        if a.card.as_deref().is_some_and(|c| !c.is_empty() && !CARDS.contains(&c)) {
            return Err(AppError::invalid("이 카드는 화면에 띄울 수 없습니다."));
        }
        if a.size.is_some_and(|s| s >= SIZES.len()) {
            return Err(AppError::invalid("사용할 수 없는 크기입니다."));
        }
        let state = h.state::<Arc<App>>();
        let mut p = load(&state);
        if let Some(c) = a.card {
            p.card = Some(c).filter(|c| !c.is_empty());
        }
        p.size = a.size.unwrap_or(p.size);
        save(&state, &p)?;
        refresh(&h)?;
        Ok(json!({ "card": p.card, "size": p.size, "side": talk().up.and_then(|u| u.side) }))
    });
    let h = handle_.clone();
    r.register(on(write("pip.drag")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let Some(id) = handle(&h) else { return Ok(Value::Null) };
        let Some(up) = talk().up else { return Ok(Value::Null) };
        shade::hide(LABEL);
        // It comes off the side as a card of its own, at the very same place.
        if up.side.is_some() {
            let free = Up { side: None, ..up };
            talk().up = Some(free);
            let p = load(&h.state::<Arc<App>>());
            h.state::<Arc<App>>().bus.publish(
                "pip.changed",
                None,
                json!({ "card": p.card, "size": p.size, "side": null }),
            );
            put(id, &free)?;
            tell(&h, "come", &free, true, true);
        }
        // It goes with the pointer itself: where Windows moves it, some people only see an empty frame meanwhile.
        let here = |h: &AppHandle| h.cursor_position().ok().map(|p| (p.x, p.y));
        let (Some(from), Some(start)) = (here(&h), overlay::place(id)) else { return Ok(Value::Null) };
        let h = h.clone();
        std::thread::spawn(move || {
            while overlay::pressed() {
                if let Some(p) = here(&h) {
                    let _ =
                        overlay::put(id, Rect::new(start.x + p.0 - from.0, start.y + p.1 - from.1, start.w, start.h));
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            std::thread::sleep(Duration::from_millis(60));
            if let Some(at) = overlay::place(id) {
                let state = h.state::<Arc<App>>();
                let _ = save(&state, &Prefs { at: Some((at.x, at.y)), ..load(&state) });
                // Let go near the side it hangs on it again.
                let _ = refresh(&h);
            }
        });
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_hangs_on_a_side_that_is_near_and_stands_free_elsewhere() {
        let frame = Rect::new(0.0, 0.0, 2880.0, 1800.0);
        let d = Display { id: "d".into(), name: "d".into(), frame, work_area: frame, scale: 2.0, primary: true };
        let size = SIZES[1];
        for (x, side, left) in [
            (-40.0, Some("left"), 0.0),
            (50.0, Some("left"), 0.0),
            (900.0, None, 900.0),
            (2470.0, Some("right"), 2488.0),
        ] {
            let up = settled((x, 300.0), size, &d, None);
            assert_eq!((up.side, up.at.x, up.at.w), (side, left, 392.0), "{x}");
            let w = up.window();
            assert!(w.y >= 0.0 && w.y + w.h <= 1800.0);
        }
        for (side, x, expected) in [("left", 120., 0.), ("right", 2368., 2488.)] {
            let up = settled((x, 300.), size, &d, Some(side));
            assert_eq!((up.side, up.at.x), (Some(side), expected));
        }
        // Never so high or low that a hollow would be cut.
        for y in [-500.0, 5000.0] {
            let w = settled((0.0, y), size, &d, None).window();
            assert!(w.y >= 0.0 && w.y + w.h <= 1800.0, "{y}: {w:?}");
        }
    }
    #[test]
    fn the_page_offers_these_cards() {
        let page = include_str!("../../desktop-ui/src/settings/Today.svelte");
        let line = page.lines().find(|l| l.contains("const FLOATS")).unwrap();
        for c in CARDS {
            assert!(line.contains(&format!("\"{c}\"")), "{c}");
        }
    }
}
