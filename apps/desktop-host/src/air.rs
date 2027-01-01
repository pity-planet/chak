//! Windows: what the Mac's window server draws there is drawn here by two small pages in clear windows. `air` lets a drop
//! fall off the side of the screen and become a window; `note` is the drop in which the app says something. Both are made
//! when they are first needed, let clicks through beside their form and are given up again after a while.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use crate::slide;
use ol_core::window::{display_for, Display, Rect};
use ol_core::{parse_args, AppResult, Router};
use ol_platform_windows::overlay::{self, Spot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const AIR: &str = "air";
const NOTE: &str = "note";
/// A page that has nothing to do is kept so long, since it answers at once then.
const KEPT: Duration = Duration::from_secs(120);

/// One page: what it was last told, and what it told back.
#[derive(Default)]
struct Page {
    turn: u64,
    now: Value,
    ready: bool,
    told: (u64, String),
}
type Answer = Box<dyn Fn(Option<usize>) + Send + Sync>;
#[derive(Default)]
pub struct Air {
    air: Mutex<Page>,
    note: Mutex<Page>,
    heard: Condvar,
    answer: Mutex<Option<(u64, Answer)>>,
}
fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Air {
    fn page(&self, label: &str) -> &Mutex<Page> {
        if label == AIR {
            &self.air
        } else {
            &self.note
        }
    }
    fn wait(&self, label: &str, most: Duration, until: impl Fn(&Page) -> bool) -> bool {
        let page = held(self.page(label));
        let r = self.heard.wait_timeout_while(page, most, |p| !until(p)).unwrap_or_else(PoisonError::into_inner);
        until(&r.0)
    }
}

/// The clear window of a page. Answers nothing when its page does not come up in time.
fn window(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    let me = app.state::<Arc<Air>>().inner().clone();
    if let Some(w) = app.get_webview_window(label) {
        return me.wait(label, Duration::from_millis(1500), |p| p.ready).then_some(w);
    }
    held(me.page(label)).ready = false;
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html#{label}").into()))
        .title(crate::NAME)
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
        .inspect_err(|e| eprintln!("drop: {e}"))
        .ok()?;
    let h = handle(&w)?;
    app.run_on_main_thread(move || overlay::bare(h)).ok()?;
    if label == AIR {
        w.set_ignore_cursor_events(true).ok()?;
    }
    me.wait(label, Duration::from_millis(2500), |p| p.ready).then_some(w)
}
/// Makes both ahead of time.
pub fn prepare(app: &AppHandle) {
    for label in [AIR, NOTE] {
        let _ = window(app, label);
    }
}
fn handle(w: &WebviewWindow) -> Option<isize> {
    w.hwnd().ok().map(|h| h.0 as isize)
}
/// Takes the window away when nothing newer is in it, and after a while its page too.
fn done(app: &AppHandle, label: &'static str, turn: u64) {
    let me = app.state::<Arc<Air>>().inner().clone();
    let current = move || held(me.page(label)).turn == turn;
    if !current() {
        return;
    }
    if let Some(h) = app.get_webview_window(label).as_ref().and_then(handle) {
        overlay::hide(h);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(KEPT);
        // Made anew it comes a third of a second late, which is felt. Its page takes about 20 MB.
        if current() && !ol_platform_windows::roomy() {
            if let Some(w) = app.get_webview_window(label) {
                held(app.state::<Arc<Air>>().page(label)).ready = false;
                let _ = w.destroy();
            }
        }
    });
}

/// Hue, place, reach and rest of the light, in parts of the window.
pub type Glow = (&'static str, (f64, f64), (f64, f64), f64);

/// Everything about one way, in the pixels of the screens.
#[derive(Debug, Clone)]
pub struct Way {
    pub screen: Display,
    pub side: Side,
    /// Where along the side.
    pub at: f64,
    pub window: Rect,
    /// In points.
    pub radius: f64,
    pub glow: Option<Glow>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}
/// The side a window is nearest to, and the place across from its middle.
pub fn nearest(screen: &Rect, w: &Rect) -> (Side, f64) {
    let (x, y) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
    let all = [
        (w.x - screen.x, Side::Left, y),
        (screen.x + screen.w - w.x - w.w, Side::Right, y),
        (w.y - screen.y, Side::Top, x),
        (screen.y + screen.h - w.y - w.h, Side::Bottom, x),
    ];
    all.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or((Side::Right, y), |b| (b.1, b.2))
}
impl Way {
    /// Large enough for the window, the side and everything the drop does between them.
    fn room(&self) -> Rect {
        let (s, r, k) = (&self.screen.frame, &self.window, self.screen.scale);
        let (gap, wide) = (40.0 * k, 100.0 * k);
        let (mut x0, mut y0, mut x1, mut y1) = (r.x - gap, r.y - gap, r.x + r.w + gap, r.y + r.h + gap);
        match self.side {
            Side::Top | Side::Bottom => (x0, x1) = (x0.min(self.at - wide), x1.max(self.at + wide)),
            Side::Left | Side::Right => (y0, y1) = (y0.min(self.at - wide), y1.max(self.at + wide)),
        }
        match self.side {
            Side::Top => y0 = s.y,
            Side::Bottom => y1 = s.y + s.h,
            Side::Left => x0 = s.x,
            Side::Right => x1 = s.x + s.w,
        }
        let (x, y) = (x0.floor(), y0.floor());
        Rect::new(x, y, x1.ceil() - x, y1.ceil() - y)
    }
    fn told(&self, turn: u64, coming: bool) -> Value {
        let (all, k, r) = (self.room(), self.screen.scale, &self.window);
        let line = match self.side {
            Side::Top | Side::Left => 0.0,
            Side::Bottom => all.h / k,
            Side::Right => all.w / k,
        };
        let at = match self.side {
            Side::Top | Side::Bottom => self.at - all.x,
            Side::Left | Side::Right => self.at - all.y,
        };
        json!({
            "turn": turn, "way": if coming { "come" } else { "go" }, "side": self.side.name(), "at": at / k, "line": line,
            "frame": [(r.x - all.x) / k, (r.y - all.y) / k, r.w / k, r.h / k], "radius": self.radius,
            "glow": self.glow.map(|(hue, at, reach, rest)| {
                json!({ "hue": hue, "x": at.0, "y": at.1, "rx": reach.0, "ry": reach.1, "rest": rest })
            }),
        })
    }
}

fn send(app: &AppHandle, way: &Way, coming: bool, until: &str, most: Duration) -> bool {
    let Some(w) = window(app, AIR) else { return false };
    let Some(h) = handle(&w) else { return false };
    let me = app.state::<Arc<Air>>().inner().clone();
    let turn = {
        let mut p = held(&me.air);
        p.turn += 1;
        p.now = way.told(p.turn, coming);
        p.turn
    };
    if overlay::put(h, way.room()).is_err() || overlay::show(h).is_err() {
        return false;
    }
    let now = held(&me.air).now.clone();
    app.state::<Arc<App>>().bus.publish("air.drop", None, now);
    // A page that sleeps must not keep the window away for good.
    let app = app.clone();
    let watch = me.clone();
    std::thread::spawn(move || {
        watch.wait(AIR, Duration::from_millis(2500), |p| p.turn != turn || p.told == (turn, "done".into()));
        done(&app, AIR, turn);
    });
    me.wait(AIR, most, |p| p.turn != turn || p.told.0 == turn && (p.told.1 == until || p.told.1 == "done"));
    let same = held(&me.air).turn == turn;
    same
}
/// Lets a drop fall to where the window will be, and answers when it is there. The window is shown in its place then.
/// False when something else was asked for meanwhile, or when there is no drop.
pub fn come(app: &AppHandle, way: &Way) -> bool {
    send(app, way, true, "arrived", Duration::from_millis(900))
}
/// Covers the window with a drop, which goes back into the side once the window was taken away. Answers when it covers it.
pub fn go(app: &AppHandle, way: &Way) -> bool {
    send(app, way, false, "covered", Duration::from_millis(300))
}

// ---- notes

pub struct Said {
    pub icon: &'static str,
    pub hue: &'static str,
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
    /// Seconds until it goes by itself; without them it rings until it is answered.
    pub hold: Option<f64>,
    /// Whether a press on it does something as well.
    pub opens: bool,
    /// What comes often is small.
    pub small: bool,
}
/// The number of that press, beside those of the buttons.
pub const WHOLE: usize = 99;
const SIZE: (f64, f64) = (520.0, 150.0);

/// Says it on a thread of its own. `failed` is called when the page does not come up.
pub fn say(app: &AppHandle, said: Said, answer: Answer, failed: impl FnOnce() + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        let me = app.state::<Arc<Air>>().inner().clone();
        let turn = {
            let mut p = held(&me.note);
            p.turn += 1;
            p.now = json!({ "turn": p.turn, "icon": said.icon, "title": said.title, "text": said.text,
                            "buttons": said.buttons, "hue": said.hue, "hold": said.hold, "opens": said.opens, "small": said.small });
            p.turn
        };
        *held(&me.answer) = Some((turn, answer));
        let shown = window(&app, NOTE).and_then(|w| handle(&w)).and_then(|h| {
            let d = slide::display_in_use(&app).ok()?;
            let (k, f) = (d.scale, d.frame);
            let (w, tall) = (SIZE.0 * k, SIZE.1 * k);
            overlay::put(h, Rect::new(f.x + (f.w - w) / 2.0, f.y, w, tall)).ok()?;
            // Only the form itself takes clicks; the rest of the window is clear.
            let (wide, deep) = if said.small { (330.0, 58.0) } else { (468.0, 92.0) };
            overlay::cut(h, &[Spot::Box(Rect::new((SIZE.0 - wide) / 2.0 * k, 0.0, wide * k, deep * k))]);
            overlay::show(h).ok()
        });
        if held(&me.note).turn != turn {
            return;
        }
        if shown.is_none() {
            failed();
            return;
        }
        let now = held(&me.note).now.clone();
        app.state::<Arc<App>>().bus.publish("note.said", None, now);
    });
}
/// Takes away what is said, because it was answered somewhere else.
pub fn quiet(app: &AppHandle) {
    let me = app.state::<Arc<Air>>().inner().clone();
    held(&me.answer).take();
    let now = {
        let mut p = held(&me.note);
        if p.told == (p.turn, "done".into()) || p.now.is_null() {
            return;
        }
        p.turn += 1;
        p.now = json!({ "turn": p.turn, "icon": "", "title": "", "text": "", "buttons": [], "hue": "sky", "hold": 0, "opens": false });
        p.now.clone()
    };
    app.state::<Arc<App>>().bus.publish("note.said", None, now);
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    fn ask(app: &AppHandle, label: &str) -> Value {
        let me = app.state::<Arc<Air>>().inner().clone();
        let mut p = held(me.page(label));
        p.ready = true;
        // What is over is not told again.
        let now = if p.told == (p.turn, "done".into()) { Value::Null } else { p.now.clone() };
        drop(p);
        me.heard.notify_all();
        now
    }
    let h = handle.clone();
    r.register(read("air.ask"), move |_, args| parse_args::<NoArgs>(args).map(|_| ask(&h, AIR)));
    let h = handle.clone();
    r.register(read("note.ask"), move |_, args| parse_args::<NoArgs>(args).map(|_| ask(&h, NOTE)));
    let h = handle.clone();
    r.register(read("air.tell"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u64,
            what: String,
        }
        let Args { turn, what } = parse_args(args)?;
        let me = h.state::<Arc<Air>>().inner().clone();
        held(&me.air).told = (turn, what);
        me.heard.notify_all();
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("note.tell"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u64,
            button: Option<usize>,
            #[serde(default)]
            over: bool,
        }
        let Args { turn, button, over } = parse_args(args)?;
        let me = h.state::<Arc<Air>>().inner().clone();
        if over {
            let current = {
                let mut p = held(&me.note);
                p.told = (turn, "done".into());
                p.turn
            };
            // One that was called off is over under its old number.
            done(&h, NOTE, current);
            return Ok(Value::Null);
        }
        let answer = held(&me.answer).take_if(|a| a.0 == turn);
        if let Some((_, answer)) = answer {
            answer(button);
        }
        Ok(Value::Null)
    });
}

/// The screen a window is on.
pub fn screen_of(app: &AppHandle, w: &Rect) -> Option<Display> {
    let all = app.state::<Arc<App>>().platform.list_displays().ok()?;
    display_for(w, &all).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn way(side: Side, at: f64) -> Way {
        let frame = Rect::new(0.0, 0.0, 2880.0, 1800.0);
        let screen = Display { id: "d".into(), name: "d".into(), frame, work_area: frame, scale: 2.0, primary: true };
        Way { screen, side, at, window: Rect::new(600.0, 250.0, 1700.0, 1300.0), radius: 8.0, glow: None }
    }
    #[test]
    fn a_drop_has_room_from_its_side_to_the_window() {
        let w = way(Side::Bottom, 2500.0);
        assert_eq!(w.room(), Rect::new(520.0, 170.0, 2180.0, 1630.0));
        let t = w.told(3, true);
        assert_eq!((&t["line"], &t["at"]), (&json!(815.0), &json!(990.0)));
        assert_eq!(t["frame"], json!([40.0, 40.0, 850.0, 650.0]));
        let t = way(Side::Right, 900.0).told(3, false);
        assert_eq!((&t["way"], &t["line"], &t["at"]), (&json!("go"), &json!(1180.0), &json!(365.0)));
    }
    #[test]
    fn a_window_falls_from_the_side_it_is_nearest_to() {
        let s = Rect::new(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(nearest(&s, &Rect::new(1060.0, 50.0, 200.0, 188.0)), (Side::Right, 144.0));
        assert_eq!(nearest(&s, &Rect::new(500.0, 600.0, 200.0, 188.0)), (Side::Bottom, 600.0));
    }
}
