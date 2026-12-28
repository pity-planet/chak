//! The menus of the app on Windows, in the form they have on the Mac: at the pointer, round, light or dark as the system is,
//! with the chosen line on a blue pill. A clear page draws them. It lays the lines out first and says how large they are;
//! then the window comes to the pointer. Should the page fail, the menu of Windows takes its place.

use crate::app::App;
use crate::commands::{read, NoArgs};
use ol_core::window::Rect;
use ol_core::{parse_args, AppError, Router};
use ol_platform_windows::{dock, overlay};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const LABEL: &str = "menu";
/// Room for the shadow, in points.
const ROOM: f64 = 30.0;
/// Between a menu and the edge of the screen.
const GAP: f64 = 4.0;
const FADE: Duration = Duration::from_millis(170);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    /// Empty for a rule between two groups.
    pub id: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub off: bool,
    pub sub: Vec<Line>,
}
pub fn line(id: &'static str, text: &str) -> Line {
    Line { id, text: text.into(), checked: None, off: false, sub: vec![] }
}
pub fn rule() -> Line {
    line("", "")
}
impl Line {
    pub fn checked(self, on: bool) -> Self {
        Self { checked: Some(on), ..self }
    }
    pub fn off(self, off: bool) -> Self {
        Self { off, ..self }
    }
    pub fn with(self, sub: Vec<Line>) -> Self {
        Self { sub, ..self }
    }
}
/// What can be chosen, also in the menus behind a line.
fn flat(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .flat_map(|l| if l.sub.is_empty() { vec![l] } else { flat(&l.sub) })
        .filter(|l| !l.id.is_empty())
        .collect()
}

/// How large the menu came out, in points, and the one behind a line of it: how far down that begins, its width and height.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
struct Size {
    w: f64,
    h: f64,
    #[serde(default)]
    sub: Option<(f64, f64, f64)>,
}
#[derive(Debug, PartialEq)]
struct Seat {
    /// In pixels of the screen.
    window: Rect,
    /// Both in points of the window.
    main: (f64, f64),
    sub: Option<(f64, f64)>,
}
/// The corner of the menu is at the pointer. Where there is no room below, it stands on the pointer.
fn seat((px, py): (f64, f64), screen: Rect, k: f64, s: Size) -> Seat {
    let g = GAP * k;
    let (left, top, right, bottom) = (screen.x + g, screen.y + g, screen.x + screen.w - g, screen.y + screen.h - g);
    let (w, h) = (s.w * k, s.h * k);
    let x = px.min(right - w).max(left);
    let y = (if py + h <= bottom { py } else { py - h }).min(bottom - h).max(top);
    let mut all = Rect::new(x, y, w, h);
    let sub = s.sub.map(|(down, sw, sh)| {
        let (sw, sh, lap) = (sw * k, sh * k, 3.0 * k);
        let sx = if x + w - lap + sw <= right { x + w - lap } else { (x - sw + lap).max(left) };
        let sy = (y + down * k).min(bottom - sh).max(top);
        let (r, b) = ((all.x + all.w).max(sx + sw), (all.y + all.h).max(sy + sh));
        (all.x, all.y) = (all.x.min(sx), all.y.min(sy));
        (all.w, all.h) = (r - all.x, b - all.y);
        (sx, sy)
    });
    let room = ROOM * k;
    let window = Rect::new(all.x - room, all.y - room, all.w + 2.0 * room, all.h + 2.0 * room);
    let within = |(x, y): (f64, f64)| ((x - window.x) / k, (y - window.y) / k);
    Seat { window, main: within((x, y)), sub: sub.map(within) }
}

#[derive(Default)]
struct Talk {
    ready: bool,
    turn: u64,
    now: Value,
    size: Option<Size>,
    /// The answer, once there is one.
    answer: Option<Option<String>>,
}
static TALK: Mutex<Talk> = Mutex::new(Talk { ready: false, turn: 0, now: Value::Null, size: None, answer: None });
static HEARD: Condvar = Condvar::new();
fn talk() -> MutexGuard<'static, Talk> {
    TALK.lock().unwrap_or_else(PoisonError::into_inner)
}
fn wait(ms: u64, until: impl Fn(&Talk) -> bool) -> MutexGuard<'static, Talk> {
    let t = HEARD.wait_timeout_while(talk(), Duration::from_millis(ms), |t| !until(t));
    t.unwrap_or_else(PoisonError::into_inner).0
}
fn answer(turn: Option<u64>, id: Option<String>) {
    let mut t = talk();
    if turn.is_none_or(|n| n == t.turn) && t.answer.is_none() {
        t.answer = Some(id);
        drop(t);
        HEARD.notify_all();
    }
}
fn handle(app: &AppHandle) -> Option<isize> {
    app.get_webview_window(LABEL)?.hwnd().ok().map(|h| h.0 as isize)
}
fn window(app: &AppHandle) -> Option<isize> {
    if app.get_webview_window(LABEL).is_none() {
        talk().ready = false;
        let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#menu".into()))
            .title("Menu")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .focused(false)
            .visible(false)
            .on_navigation(crate::shell::own_page)
            .build()
            .inspect_err(|e| eprintln!("menu: {e}"))
            .ok()?;
        // Something else has the keyboard now, so the person has turned to that.
        w.on_window_event(|e| {
            if matches!(e, WindowEvent::Focused(false)) {
                answer(None, None);
            }
        });
        let h = handle(app)?;
        app.run_on_main_thread(move || overlay::frameless(h)).ok()?;
    }
    let ready = wait(2500, |t| t.ready).ready;
    ready.then(|| handle(app))?
}
pub fn prepare(app: &AppHandle) {
    let _ = window(app);
}
fn tell(app: &AppHandle, turn: u64, mut v: Value) {
    v["turn"] = json!(turn);
    v["reduce"] = json!(crate::slide::reduce_motion(app));
    talk().now = v.clone();
    app.state::<Arc<App>>().bus.publish("menu.flow", None, v);
}

/// Shows a menu at the pointer and waits for the choice, so never on the thread of a window. Nothing when the person turned
/// away from it.
pub fn ask(app: &AppHandle, lines: &[Line]) -> Option<String> {
    // One menu at a time: another one closes the first.
    static ONE: Mutex<()> = Mutex::new(());
    answer(None, None);
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let known = |id: &String| flat(lines).iter().any(|l| l.id == id && !l.off);
    match drawn(app, lines) {
        Ok(id) => id.filter(known),
        Err(e) => {
            eprintln!("menu: {}", e.message);
            let all = flat(lines);
            let names: Vec<&str> = all.iter().map(|l| l.text.as_str()).collect();
            dock::menu(&names).and_then(|i| all.get(i)).map(|l| l.id.to_owned()).filter(known)
        }
    }
}
fn drawn(app: &AppHandle, lines: &[Line]) -> Result<Option<String>, AppError> {
    let bad = |what: &str| AppError::internal(what);
    let h = window(app).ok_or_else(|| bad("no page"))?;
    let at = app.cursor_position().map_err(|_| bad("no pointer"))?;
    let turn = {
        let mut t = talk();
        t.turn += 1;
        (t.size, t.answer) = (None, None);
        t.turn
    };
    tell(app, turn, json!({ "way": "lay", "lines": lines }));
    let size = wait(1500, |t| t.size.is_some()).size.ok_or_else(|| bad("no size"))?;
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    let on = |d: &&ol_core::window::Display| {
        let f = &d.frame;
        at.x >= f.x && at.x < f.x + f.w && at.y >= f.y && at.y < f.y + f.h
    };
    let d = displays.iter().find(on).or(displays.first()).ok_or_else(|| bad("no screen"))?;
    let s = seat((at.x, at.y), d.frame, d.scale, size);
    let before = overlay::in_front();
    overlay::put(h, s.window)?;
    overlay::show(h)?;
    overlay::front(h);
    tell(app, turn, json!({ "way": "open", "lines": lines, "main": s.main, "sub": s.sub }));
    let chosen = loop {
        if let Some(a) = wait(40, |t| t.answer.is_some()).answer.take() {
            break a;
        }
        // Also where the keyboard would not come here, so that nothing tells that the person turned away.
        if overlay::pressed_outside(h) {
            break None;
        }
    };
    tell(app, turn, json!({ "way": "gone", "lines": [] }));
    // Only from us, and not when the person has gone on to something else.
    if overlay::in_front() == h {
        overlay::back_to(before);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FADE);
        if talk().turn == turn && handle(&app).is_some() {
            overlay::hide(h);
        }
    });
    Ok(chosen)
}

pub fn register(r: &mut Router) {
    r.register(read("menu.flow"), |_, args| {
        parse_args::<NoArgs>(args)?;
        let mut t = talk();
        t.ready = true;
        let now = t.now.clone();
        drop(t);
        HEARD.notify_all();
        Ok(now)
    });
    r.register(read("menu.size"), |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u64,
            size: Size,
        }
        let a: Args = parse_args(args)?;
        let fits = |v: f64| v.is_finite() && (1.0..=2000.0).contains(&v);
        let sub = a.size.sub.is_none_or(|(down, w, h)| (0.0..=2000.0).contains(&down) && fits(w) && fits(h));
        if !fits(a.size.w) || !fits(a.size.h) || !sub {
            return Err(AppError::invalid("메뉴의 크기가 올바르지 않습니다."));
        }
        let mut t = talk();
        if t.turn == a.turn {
            t.size = Some(a.size);
        }
        drop(t);
        HEARD.notify_all();
        Ok(Value::Null)
    });
    r.register(read("menu.pick"), |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            turn: u64,
            id: Option<String>,
        }
        let a: Args = parse_args(args)?;
        answer(Some(a.turn), a.id);
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Rect = Rect { x: 0.0, y: 0.0, w: 2880.0, h: 1800.0 };
    const SIZE: Size = Size { w: 180.0, h: 150.0, sub: Some((60.0, 160.0, 130.0)) };
    fn main_at(s: &Seat) -> (f64, f64) {
        (s.window.x + s.main.0 * 2.0, s.window.y + s.main.1 * 2.0)
    }
    #[test]
    fn it_opens_at_the_pointer_and_never_leaves_the_screen() {
        assert_eq!(main_at(&seat((400.0, 300.0), SCREEN, 2.0, SIZE)), (400.0, 300.0));
        // On the Dock at the bottom it stands on the pointer.
        assert_eq!(main_at(&seat((400.0, 1750.0), SCREEN, 2.0, SIZE)), (400.0, 1450.0));
        for (x, y) in [(0.0, 0.0), (2879.0, 0.0), (0.0, 1799.0), (2879.0, 1799.0), (1440.0, 900.0)] {
            let s = seat((x, y), SCREEN, 2.0, SIZE);
            let (mx, my) = main_at(&s);
            assert!(mx >= 0.0 && my >= 0.0 && mx + 360.0 <= 2880.0 && my + 300.0 <= 1800.0, "{x},{y}: {mx},{my}");
            let sub = s.sub.unwrap();
            let (sx, sy) = (s.window.x + sub.0 * 2.0, s.window.y + sub.1 * 2.0);
            assert!(sx >= 0.0 && sy >= 0.0 && sx + 320.0 <= 2880.0 && sy + 260.0 <= 1800.0, "{x},{y}: {sx},{sy}");
            // Beside the line, not on the menu.
            assert!(sx >= mx + 350.0 || sx + 320.0 <= mx + 10.0, "{x},{y}: {mx} {sx}");
        }
    }
    #[test]
    fn only_lines_that_do_something_can_be_chosen() {
        let all = [line("a", "A"), rule(), line("more", "More").with(vec![line("b", "B"), line("c", "C").off(true)])];
        assert_eq!(flat(&all).iter().map(|l| l.id).collect::<Vec<_>>(), ["a", "b", "c"]);
    }
}
