//! What a Slide Over card hangs in on Windows: a black form that swells out of the side of the screen as a drop, opens in
//! the middle for the real window behind it, and has a handle with a few buttons at its free side. As `card.rs` and
//! `tab.rs` on the Mac, where the form carries a picture of the window; here the window itself lies in it.

use crate::app::App;
use crate::commands::{read, NoArgs};
use ol_core::window::{Edge, Rect};
use ol_core::{parse_args, Router};
use ol_platform_windows::overlay::{self, Spot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "rim";
/// All in points: how much of the form is seen around the window, room for its hollows, and room for the handle.
const RIM: f64 = 6.0;
const END: f64 = 31.0;
const HANDLE: f64 = 150.0;
/// The handle at rest: half its height and how far it reaches. And how far it does with its buttons.
const REST: (f64, f64) = (26.0, 16.0);
const OPEN: f64 = 148.0;
/// How far a handle that opens may go over, and how long one that closes is still to be seen.
const OVER: f64 = 34.0;
const SHUTS: Duration = Duration::from_millis(520);
/// The drop says itself when it covers the place. A page that sleeps must not keep the window away for good.
const COVERS: Duration = Duration::from_millis(1100);
/// Until the way through it is clear, and until it is back in the edge.
const CLEAR: Duration = Duration::from_millis(230);
const SHUT: Duration = Duration::from_millis(90);
const BACK: Duration = Duration::from_millis(280);

#[derive(Clone, Copy, PartialEq)]
struct Up {
    /// The window that lies in it, in pixels.
    card: Rect,
    edge: Edge,
    k: f64,
    how: How,
}
/// Whether others wait behind it, whether it is the wide one, and whether it is a phone, whose corners are rounder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct How {
    pub many: bool,
    pub wide: bool,
    pub phone: bool,
    pub resize: bool,
}
impl Up {
    fn radius(&self) -> f64 {
        if self.how.phone {
            ol_platform_windows::mirror::radius(self.card.w, self.card.h)
        } else {
            (8.0 * self.k).min(self.card.w.min(self.card.h) / 2.)
        }
    }
    fn window(&self) -> Rect {
        let (rim, end, handle) = (RIM * self.k, END * self.k, HANDLE * self.k);
        let c = &self.card;
        let x = if self.edge == Edge::Right { c.x - rim - handle } else { c.x };
        Rect::new(x, c.y - rim - end, c.w + rim + handle, c.h + 2.0 * (rim + end))
    }
    /// What of it takes the pointer: the form without its middle, and the handle.
    fn spots(&self, open: Option<f64>) -> Vec<Spot> {
        let (w, k) = (self.window(), self.k);
        let c = Rect::new(self.card.x - w.x, self.card.y - w.y, self.card.w, self.card.h);
        let rim = RIM * k;
        let (from, wide) = if self.edge == Edge::Right { (c.x - rim, c.w + rim) } else { (c.x, c.w + rim) };
        let side = if self.edge == Edge::Right { from } else { c.x + c.w };
        // A corner of the window is round, and what shows there is ours.
        let corner = self.radius();
        // As high as its buttons need, but never beyond the form.
        let most = w.h / k / 2.0 - 14.0;
        let (half, reach) = open.map_or(REST, |half| ((half + OVER).clamp(REST.0, most.max(REST.0)), OPEN));
        let (half, reach) = (((half + 14.0) * k).min(w.h / 2.), reach * k);
        let handle = if self.edge == Edge::Right { from - reach } else { c.x + c.w + rim };
        let mut all = vec![
            Spot::Box(Rect::new(from, 0.0, wide, c.y + 1.0)),
            Spot::Box(Rect::new(from, c.y + c.h - 1.0, wide, w.h - c.y - c.h + 1.0)),
            Spot::Box(Rect::new(side, 0.0, rim + 1.0, w.h)),
            Spot::Box(Rect::new(c.x, c.y, corner / 3.0, corner)),
            Spot::Box(Rect::new(handle, w.h / 2.0 - half, reach + 1.0, 2.0 * half)),
        ];
        if self.how.resize {
            // Only the centre grip owns input. The unseen sizing band belongs to the app.
            all.drain(..4);
            return all;
        }
        if self.how.phone {
            // What of its corners is ours, in steps.
            for i in 0..16 {
                let (y, deep) = (corner * f64::from(i) / 16.0, corner / 16.0 + 1.0);
                let away = corner - y;
                let wide = corner - (corner * corner - away * away).max(0.0).sqrt() + 2.0;
                for x in [c.x, c.x + c.w - wide] {
                    all.push(Spot::Box(Rect::new(x, c.y + y, wide, deep)));
                    all.push(Spot::Box(Rect::new(x, c.y + c.h - y - deep, wide, deep)));
                }
            }
        }
        all
    }
    fn value(&self, turn: u64, way: &str, reduce: bool) -> Value {
        let (w, k) = (self.window(), self.k);
        json!({
            "turn": turn, "way": way, "edge": self.edge, "w": w.w / k, "h": w.h / k, "many": self.how.many, "wide": self.how.wide,
            "phone": self.how.phone, "radius": self.radius() / k,
            "card": [(self.card.x - w.x) / k, (self.card.y - w.y) / k, self.card.w / k, self.card.h / k], "reduce": reduce,
        })
    }
}
#[derive(Default)]
struct Talk {
    ready: bool,
    /// The last turn whose drop covered its place.
    covered: u64,
    now: Value,
}
static WATCH: Mutex<Option<ol_platform_windows::veil::Companion>> = Mutex::new(None);
static TURN: AtomicU64 = AtomicU64::new(0);
static UP: Mutex<Option<Up>> = Mutex::new(None);
static TALK: Mutex<Talk> = Mutex::new(Talk { ready: false, covered: 0, now: Value::Null });
static HEARD: Condvar = Condvar::new();

fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(LABEL)?.hwnd().ok().map(|h| h.0 as isize)
}
/// The window of the form. Without its page there is none, and the card comes as it is.
fn window(app: &AppHandle) -> Option<isize> {
    if app.get_webview_window(LABEL).is_none() {
        *held(&TALK) = Talk::default();
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#rim".into()))
            .title("Slide Over")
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
            .inspect_err(|e| eprintln!("rim: {e}"))
            .ok()?;
        let h = handle(app)?;
        app.run_on_main_thread(move || overlay::bare(h)).ok()?;
    }
    let t = held(&TALK);
    let wait = HEARD.wait_timeout_while(t, Duration::from_millis(2500), |t| !t.ready);
    wait.unwrap_or_else(PoisonError::into_inner).0.ready.then(|| handle(app))?
}
fn tell(app: &AppHandle, up: &Up, way: &str, reduce: bool) -> u64 {
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let v = up.value(turn, way, reduce);
    held(&TALK).now = v.clone();
    app.state::<Arc<App>>().bus.publish("rim.flow", None, v);
    turn
}

/// Lets the form come and shows the window in it. `seat` puts that window at its place, which nobody sees.
pub fn come(app: &AppHandle, card: Rect, edge: Edge, k: f64, how: How, reduce: bool, seat: impl FnOnce(Option<isize>)) {
    let up = Up { card, edge, k, how };
    let Some(h) = window(app) else { return seat(None) };
    let there = held(&UP).replace(up).is_some();
    if overlay::put(h, up.window()).is_err() {
        held(&UP).take();
        return seat(None);
    }
    overlay::whole(h);
    if there {
        // Only another size, or other buttons.
        seat(Some(h));
        tell(app, &up, "stay", reduce);
        overlay::cut(h, &up.spots(None));
        return;
    }
    let _ = overlay::show(h);
    *held(&WATCH) = ol_platform_windows::veil::accompany(h, || {});
    let mut turn = tell(app, &up, "come", reduce);
    if !reduce {
        let _ =
            HEARD.wait_timeout_while(held(&TALK), COVERS, |t| t.covered < turn && TURN.load(Ordering::SeqCst) == turn);
    }
    seat(Some(h));
    if !reduce && TURN.load(Ordering::SeqCst) == turn {
        // The window is there now, unseen: the drop opens for it.
        turn = tell(app, &up, "open", false);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if !reduce {
            sleep(CLEAR);
        }
        if TURN.load(Ordering::SeqCst) == turn && handle(&app).is_some() {
            overlay::cut(h, &up.spots(None));
        }
    });
}
/// Closes the form over the window, takes that away behind it, and goes back into the edge.
pub fn go(app: &AppHandle, reduce: bool, leave: impl FnOnce()) {
    held(&WATCH).take();
    let up = held(&UP).take();
    let (Some(up), Some(h)) = (up, handle(app)) else { return leave() };
    overlay::whole(h);
    if reduce {
        leave();
        tell(app, &up, "none", true);
        return overlay::hide(h);
    }
    tell(app, &up, "shut", false);
    sleep(SHUT);
    leave();
    let turn = tell(app, &up, "go", false);
    sleep(BACK);
    if TURN.load(Ordering::SeqCst) == turn {
        overlay::hide(h);
        tell(app, &up, "none", false);
    }
}
/// The window was moved away by hand: the form does not stay behind.
pub fn drop_it(app: &AppHandle) {
    go(app, true, || {});
}
pub fn contains(app: &AppHandle, x: i32, y: i32) -> bool {
    handle(app).is_some_and(|h| overlay::at_point(h, x, y))
}

pub fn is_up() -> bool {
    held(&UP).is_some()
}

pub fn register(r: &mut Router, handle_: &AppHandle) {
    r.register(read("rim.flow"), |_, args| {
        parse_args::<NoArgs>(args)?;
        let mut t = held(&TALK);
        t.ready = true;
        let now = t.now.clone();
        drop(t);
        HEARD.notify_all();
        Ok(now)
    });
    r.register(read("rim.covers"), |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u64,
        }
        let turn = parse_args::<Args>(args)?.turn;
        held(&TALK).covered = turn;
        HEARD.notify_all();
        Ok(Value::Null)
    });
    // The handle has opened or closed, and takes the pointer there from now on.
    let h = handle_.clone();
    r.register(read("rim.open"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
            /// Half its height, by how many buttons there are.
            half: Option<f64>,
        }
        let Args { on, half } = parse_args(args)?;
        static LATEST: AtomicU64 = AtomicU64::new(0);
        let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        let cut = move |h: &AppHandle| {
            if let (Some(up), Some(w)) = (*held(&UP), handle(h)) {
                overlay::cut(w, &up.spots(on.then_some(half.unwrap_or(110.0))));
            }
        };
        if on {
            cut(&h);
        } else {
            // What is cut off is not drawn either, so it waits until the handle is back.
            let h = h.clone();
            std::thread::spawn(move || {
                sleep(SHUTS);
                if LATEST.load(Ordering::SeqCst) == turn {
                    cut(&h);
                }
            });
        }
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_window_lies_free_in_the_form() {
        for edge in [Edge::Left, Edge::Right] {
            let card = Rect::new(if edge == Edge::Left { 0.0 } else { 2112.0 }, 56.0, 768.0, 1688.0);
            let up = Up {
                card,
                edge,
                k: 2.0,
                how: How { many: true, wide: false, phone: edge == Edge::Left, resize: edge == Edge::Right },
            };
            let w = up.window();
            if up.how.resize {
                assert_eq!(up.spots(None).len(), 1);
                let spots = up.spots(None);
                let (Spot::Box(grip) | Spot::Round(grip)) = &spots[0];
                assert!(grip.x + grip.w < card.x - w.x - 8.);
            }
            // Flush with the side of the screen, with room for the handle at the other.
            assert_eq!(if edge == Edge::Left { w.x } else { w.x + w.w }, if edge == Edge::Left { 0.0 } else { 2880.0 });
            let (x, y) = (card.x + card.w / 2.0 - w.x, card.y + card.h / 2.0 - w.y);
            for s in up.spots(Some(110.0)).into_iter().chain(up.spots(None)) {
                let (Spot::Box(r) | Spot::Round(r)) = s;
                assert!(!(x > r.x && x < r.x + r.w && y > r.y && y < r.y + r.h), "{edge:?} {r:?} lies on the window");
                assert!(r.x >= -0.1 && r.x + r.w <= w.w + 1.1, "{edge:?} {r:?} leaves the form");
            }
        }
    }
}
