//! Slide Over on Windows: the real window of an app glides in from the side, stays on top and glides away again. There is
//! no picture of it as on the Mac, since Windows lets a window stay above all others and wait beyond the screen.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use crate::slide::{self, Slide};
use ol_core::window::{Display, Edge, Rect, WindowInfo};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_platform_windows::{mirror, over as native};
use ol_window::{FoldMode, WindowService};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[derive(Clone)]
struct Item {
    slot: u32,
    window: String,
    resize: bool,
    app_id: String,
    name: String,
}
impl Item {
    /// What it is known by the next time it is here. The window of the phone belongs to this app, so it has a word of its own.
    fn key(&self) -> &str {
        if mirror::is(&self.window) {
            "phone"
        } else {
            &self.app_id
        }
    }
}

const KEPT: &str = "over.kept";
#[derive(Default)]
struct State {
    /// The apps that stay out until they are put away by hand.
    kept: Vec<String>,
    items: Vec<Item>,
    /// Slot of the card that is out, or was last.
    current: Option<u32>,
    shown: bool,
    /// The window the person worked in last that is no card: it gets the keyboard when the card goes.
    before: Option<String>,
    /// When a card went last.
    went: Option<Instant>,
    /// Whether the card is wanted, which is known before the movement has ended that is on its way.
    wanted: bool,
}

pub struct Over {
    app: Arc<App>,
    state: Mutex<State>,
    /// One movement at a time.
    moving: Mutex<()>,
}

impl Over {
    pub fn new(app: &Arc<App>) -> Self {
        let kept = app.store().setting(KEPT).ok().flatten().and_then(|v| serde_json::from_str(&v).ok());
        let state = Mutex::new(State { kept: kept.unwrap_or_default(), ..State::default() });
        Self { app: app.clone(), state, moving: Mutex::default() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn item(&self, slot: u32) -> AppResult<Item> {
        let found = self.state().items.iter().find(|i| i.slot == slot).cloned();
        found.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Slide Over에서 이 앱을 찾을 수 없습니다."))
    }
    pub fn has_apps(&self) -> bool {
        !self.state().items.is_empty()
    }
    fn view(&self) -> Value {
        let s = self.state();
        json!({
            "items": s.items.iter().map(|i| json!({
                "slot": i.slot, "appId": i.app_id, "appName": i.name,
                "shown": s.shown && s.current == Some(i.slot), "kept": s.kept.iter().any(|k| k == i.key()),
            })).collect::<Vec<_>>(),
            // One that can be brought although it is not here now.
            "adding": held_until().is_some_and(|t| t > Instant::now()),
            "phone": !self.app.demo && !s.items.iter().any(|i| mirror::is(&i.window)) && mirror::near(),
        })
    }
    fn announce(&self) {
        self.app.bus.publish("over.changed", None, self.view());
    }
}

/// Free above and below a card, in points. At the side it hangs on the edge of the screen without a gap.
const GAP: f64 = 28.0;
/// Where the card hangs. The wide one takes a little less than half of the screen.
fn seat(p: &slide::Prefs, d: &Display) -> Rect {
    let (area, k) = (ol_platform_windows::veil::attached(d.frame, d.work_area), d.scale);
    // Drawer preferences belong to Chak. Use a share of the screen only on first placement.
    let share = if p.over_wide { 0.46 } else { 0.30 };
    let width = (area.w * share).round();
    let x = if p.edge == Edge::Left { area.x } else { area.x + area.w - width };
    Rect::new(x, area.y + GAP * k, width, area.h - 2.0 * GAP * k)
}
/// The phone keeps its form, as large as in the hand or as large as the person made it, in the middle of the side.
fn resized(a: Rect, b: Rect) -> bool {
    (a.w - b.w).abs() >= 1. || (a.h - b.h).abs() >= 1.
}
fn may_detach(moving: bool, sizing: bool, grip: bool) -> bool {
    !moving && !sizing && !grip
}

#[test]
fn resize_and_grip_never_detach() {
    for flags in [(true, false, false), (false, true, false), (false, false, true), (true, true, false)] {
        assert!(!may_detach(flags.0, flags.1, flags.2));
    }
    assert!(may_detach(false, false, false));
}

fn pulled_out(a: Rect, b: Rect, scale: f64, pressed: bool) -> bool {
    pressed && !resized(a, b) && (a.x - b.x).hypot(a.y - b.y) > 48. * scale
}
#[test]
fn only_dragging_far_detaches() {
    let r = Rect::new(-500., 0., 500., 800.);
    assert!(!pulled_out(r, Rect { x: -550., w: 550., ..r }, 1., true));
    assert!(!pulled_out(r, Rect { x: -472., ..r }, 1., true));
    assert!(!pulled_out(r, Rect { x: -410., ..r }, 2., true));
    assert!(!pulled_out(r, Rect { x: -180., ..r }, 1., false));
    assert!(pulled_out(r, Rect { x: -180., ..r }, 1., true));
}
fn size_key(i: &Item, p: &slide::Prefs) -> String {
    format!("over.size.{}.{}", p.over_wide, i.key())
}
fn seat_of(o: &Over, i: &Item, p: &slide::Prefs, d: &Display) -> Rect {
    if !mirror::is(&i.window) {
        let mut at = seat(p, d);
        if let Some((w, h)) = o
            .app
            .store()
            .setting(&size_key(i, p))
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str::<(f64, f64)>(&v).ok())
            .filter(|(w, h)| *w > 0. && *h > 0.)
        {
            at.w = (w * d.scale).round().min(d.work_area.w);
            at.h = (h * d.scale).round().min(d.work_area.h);
            let room = ol_platform_windows::veil::attached(d.frame, d.work_area);
            if p.edge == Edge::Right {
                at.x = room.x + room.w - at.w
            }
            at.y = room.y + ((room.h - at.h) / 2.).round();
        }
        return at;
    }
    let (area, k) = (ol_platform_windows::veil::attached(d.frame, d.work_area), d.scale);
    let (w, h) = mirror::form();
    let room = (area.w * 0.62, area.h - 2.0 * GAP * k);
    let long = mirror::long_side(area.x + area.w / 2.0, area.y + area.h / 2.0, k, f64::MAX);
    let by = (room.0 / w).min(room.1 / h).min(long / w.max(h));
    let (w, h) = ((w * by).round(), (h * by).round());
    let x = if p.edge == Edge::Left { area.x } else { area.x + area.w - w };
    Rect::new(x, (area.y + (area.h - h) / 2.0).round(), w, h)
}
/// As wide as the window really is, still at its edge.
fn hung(at: Rect, real: &Rect, edge: Edge) -> Rect {
    Rect { x: if edge == Edge::Left { at.x } else { at.x + at.w - real.w }, w: real.w, h: real.h, ..at }
}
/// Beyond all screens at that side.
fn beyond(o: &Over, edge: Edge, w: f64) -> AppResult<f64> {
    let all = o.app.platform.list_displays()?;
    Ok(match edge {
        Edge::Left => all.iter().map(|d| d.frame.x).fold(f64::MAX, f64::min) - w - 24.0,
        Edge::Right => all.iter().map(|d| d.frame.x + d.frame.w).fold(f64::MIN, f64::max) + 24.0,
    })
}

fn of(app: &AppHandle) -> Arc<Over> {
    app.state::<Arc<Over>>().inner().clone()
}

fn reduce(app: &AppHandle) -> bool {
    slide::reduce_motion(app)
}

fn seen(over: &Over, id: &str) -> bool {
    over.app.platform.window(id).is_ok_and(|w| !w.minimized)
}
/// Gives the keyboard to what the person sees: the window used before the card, or the uppermost one that is no card.
fn give_back(over: &Over) {
    let os = &over.app.platform;
    let (before, cards) = {
        let s = over.state();
        (s.before.clone(), s.items.iter().map(|i| i.window.clone()).collect::<Vec<_>>())
    };
    let next = before.filter(|id| !cards.contains(id) && seen(over, id)).or_else(|| {
        let all = os.list_windows().unwrap_or_default();
        all.into_iter().find(|w| !w.minimized && !cards.contains(&w.id)).map(|w| w.id)
    });
    if let Some(id) = next {
        if let Err(e) = os.activate_window(&id) {
            eprintln!("slide over: {}", e.code.as_str());
        }
    }
}
/// The person is in the card with this window.
fn in_front(over: &Over, id: &str) -> bool {
    over.app.platform.foreground_window().ok().flatten().is_some_and(|w| w.id == id)
}

// Keep WS_VISIBLE so enumeration and recovery still work after a crash.
// Park beyond the virtual desktop, even when another monitor adjoins this one.
fn park(app: &AppHandle, o: &Over) -> AppResult<()> {
    let slot = {
        let s = o.state();
        s.current.filter(|_| s.shown)
    };
    let Some(slot) = slot else { return Ok(()) };
    let i = o.item(slot)?;
    let p = app.state::<Slide>().prefs();
    let service = app.state::<WindowService>();
    let mut dest = o.app.platform.window(&i.window)?.bounds;
    dest.x = beyond(o, p.edge, dest.w)?;
    service.note_place(slot, dest)?;
    {
        let mut s = o.state();
        s.shown = false;
        s.went = Some(Instant::now());
    }
    // First the keyboard, or what is typed meanwhile would end up in a window nobody sees.
    if in_front(o, &i.window) {
        give_back(o);
    }
    let mut gone = Ok(());
    crate::rim::go(app, reduce(app), || {
        gone = o.app.platform.shift_window(&i.window, dest.x, dest.y).and_then(|()| native::rest(&i.window));
    });
    o.announce();
    gone
}

fn push_out(app: &AppHandle) -> AppResult<()> {
    let o = of(app);
    o.state().wanted = false;
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    // Called again while this waited for the movement before it.
    if o.state().wanted {
        return Ok(());
    }
    park(app, &o)
}
/// `keyboard` says whether the person asked for it or only came by.
fn bring_in(app: &AppHandle, slot: u32, keyboard: bool) -> AppResult<()> {
    let o = of(app);
    o.state().wanted = true;
    let lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    if !o.state().wanted {
        return Ok(());
    }
    let i = o.item(slot)?;
    if o.app.platform.window(&i.window).is_err_and(|e| e.code == ErrorCode::NotFound) {
        drop(lock);
        remove(app, slot)?;
        return Err(AppError::new(ErrorCode::NotFound, format!("{} 창이 닫혔습니다.", i.name)));
    }
    let same = {
        let s = o.state();
        s.shown && s.current == Some(slot)
    };
    if !same {
        park(app, &o)?;
    }
    let p = app.state::<Slide>().prefs();
    let d = ol_platform_windows::attachment::attached(slide::display_in_use(app)?);
    let service = app.state::<WindowService>();
    if mirror::is(&i.window) {
        mirror::set_size(crate::iphone::on_display(app, &d.id)?);
    }
    let wanted = seat_of(&o, &i, &p, &d);
    if mirror::is(&i.window) {
        mirror::ask(mirror::Ask::Card);
    }
    let many = o.state().items.len() > 1;
    service.note_place(slot, wanted)?;
    let put = || -> AppResult<Rect> {
        let real = native::prepare(&i.window, wanted, beyond(&o, p.edge, wanted.w)?)?;
        let home = hung(wanted, &real, p.edge);
        let mut at = Ok(home);
        crate::rim::come(app, home, p.edge, d.scale, how(&i, many, &p), reduce(app), |rim| {
            at = native::seat(&i.window, home, rim);
        });
        at
    };
    let actual = put().inspect_err(|_| {
        o.state().wanted = false;
        crate::rim::drop_it(app);
    })?;
    {
        let mut s = o.state();
        s.current = Some(slot);
        s.shown = true;
    }
    o.announce();
    service.note_place(slot, actual)?;
    mind(app, slot, actual);
    if keyboard && !in_front(&o, &i.window) {
        // The card is there all the same when Windows keeps the keyboard where it is.
        let _ = o.app.platform.activate_window(&i.window);
    }
    Ok(())
}
/// Whether the card goes when something else is chosen.
fn leaves(app: &AppHandle, slot: u32) -> bool {
    let o = of(app);
    let kept = o.item(slot).is_ok_and(|i| o.state().kept.iter().any(|k| k == i.key()));
    !o.item(slot).is_ok_and(|i| native::moving(&i.window)) && !kept && app.state::<Slide>().prefs().over_leaves
}
/// Lets the card stay out, or go again as the others do.
fn keep(app: &AppHandle, slot: u32) -> AppResult<()> {
    let o = of(app);
    let key = o.item(slot)?.key().to_owned();
    let kept = {
        let mut s = o.state();
        match s.kept.iter().position(|k| *k == key) {
            Some(at) => drop(s.kept.remove(at)),
            None => s.kept.push(key),
        }
        s.kept.clone()
    };
    o.app.store().set_setting(KEPT, &json!(kept).to_string())?;
    o.announce();
    Ok(())
}
fn how(i: &Item, many: bool, p: &slide::Prefs) -> crate::rim::How {
    crate::rim::How { many, resize: i.resize, wide: p.over_wide, phone: mirror::is(&i.window) }
}
/// The other width, for the card that is out and for all that follow.
fn widen(app: &AppHandle) -> AppResult<()> {
    let p = app.state::<Slide>().change(app, |p| p.over_wide = !p.over_wide)?;
    let o = of(app);
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    let slot = {
        let s = o.state();
        s.current.filter(|_| s.shown)
    };
    let Some(slot) = slot else { return Ok(()) };
    let i = o.item(slot)?;
    if mirror::is(&i.window) {
        return Ok(());
    }
    let d = ol_platform_windows::attachment::attached(slide::display_in_use(app)?);
    let mut wanted = seat(&p, &d);
    let now = o.app.platform.window(&i.window)?.bounds.w;
    if p.over_wide && wanted.w < now + 80.0 * d.scale {
        // An app that is wide by itself has to get wider all the same.
        let more = (now + 200.0 * d.scale).min(d.work_area.w - 2.0 * GAP * d.scale) - wanted.w;
        wanted.w += more;
        wanted.x -= if p.edge == Edge::Right { more } else { 0.0 };
    }
    let real = o.app.platform.place_window(&i.window, wanted)?;
    let home = hung(wanted, &real, p.edge);
    let many = o.state().items.len() > 1;
    let mut at = Ok(home);
    crate::rim::come(app, home, p.edge, d.scale, how(&i, many, &p), true, |rim| {
        at = native::seat(&i.window, home, rim);
    });
    let at = at?;
    app.state::<WindowService>().note_place(slot, at)?;
    mind(app, slot, at);
    Ok(())
}
/// A window can be moved, resized or closed by hand while it is a card. The form around it does not stay behind then.
#[test]
fn only_a_change_of_size_counts() {
    let a = Rect::new(-500., 30., 500., 700.);
    assert!(!resized(a, Rect { x: -800., ..a }));
    assert!(resized(a, Rect { x: -560., w: 560., ..a }));
    assert!(resized(a, Rect { y: 10., h: 720., ..a }));
    assert!(resized(a, Rect { h: 620., ..a }));
}
fn mind(app: &AppHandle, slot: u32, mut home: Rect) {
    static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let turn = TURN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let o = of(&app);
        struct Remember<'a>(&'a Over, Option<(Instant, String, String)>);
        impl Remember<'_> {
            fn save(&mut self) {
                if let Some((_, key, value)) = self.1.take() {
                    log(self.0.app.store().set_setting(&key, &value));
                }
            }
        }
        impl Drop for Remember<'_> {
            fn drop(&mut self) {
                self.save()
            }
        }
        let mut pending_size = Remember(&o, None);
        let display = slide::display_in_use(&app).ok();
        let room = |d: &Display| ol_platform_windows::veil::attached(d.frame, d.work_area);
        let mut previous = display.as_ref().map(room);
        let mut pressed = false;
        let mut anchor = home;
        let mut scale = slide::display_in_use(&app).map_or(1., |d| d.scale);
        let mut sizing = false;
        let presses = ol_platform_windows::press::Presses::listen();
        loop {
            std::thread::sleep(Duration::from_millis(40));
            let there = {
                let s = o.state();
                s.shown && s.wanted && s.current == Some(slot)
            };
            if !there || !crate::rim::is_up() || TURN.load(std::sync::atomic::Ordering::SeqCst) != turn {
                return;
            }
            let Ok(i) = o.item(slot) else { return };
            // Another window or the desktop was pressed, also when that was in front all the time.
            let press = presses.take();
            if let Some(point @ (x, y)) = press {
                let (x, y) = (f64::from(x), f64::from(y));
                pressed = x >= home.x - 12. * scale
                    && x <= home.x + home.w + 12. * scale
                    && y >= home.y - 12. * scale
                    && y <= home.y + home.h + 12. * scale
                    && (mirror::is(&i.window) || native::on_caption(&i.window, point.0, point.1));
                anchor = home;
            }
            let moving = native::moving(&i.window);
            let grip = press.is_some_and(|(x, y)| crate::rim::contains(&app, x, y));
            if grip {
                pressed = false;
                continue;
            }
            if i.resize
                && press.is_some_and(|(x, y)| {
                    let (x, y) = (x as f64, y as f64);
                    x >= home.x - 9. * scale
                        && x <= home.x + home.w + 9. * scale
                        && y >= home.y - 9. * scale
                        && y <= home.y + home.h + 9. * scale
                        && !pressed
                })
            {
                sizing = true;
            }
            if moving && !pressed && i.resize {
                sizing = true;
            }
            if may_detach(moving, sizing, grip)
                && press.is_some_and(|p| native::elsewhere(&i.window, p))
                && leaves(&app, slot)
            {
                // What was pressed comes to the front first, or the window used before would take its place.
                std::thread::sleep(Duration::from_millis(70));
                return log(push_out(&app));
            }
            if sizing && !moving && native::place_of(&i.window).is_some_and(|r| resized(home, r)) {
                // Take the final dimensions before aligning the side, even on a very short drag.
                previous = None;
                pressed = false;
            } else if sizing && !moving && !ol_platform_windows::overlay::pressed() {
                previous = None;
                pressed = false;
                sizing = false;
            }
            if let Some(d) = display.as_ref().filter(|_| !moving && !sizing) {
                let next = room(d);
                if previous != Some(next) && !ol_platform_windows::overlay::pressed() {
                    let Ok(_guard) = o.moving.try_lock() else { continue };
                    if TURN.load(std::sync::atomic::Ordering::SeqCst) != turn {
                        return;
                    }
                    let p = app.state::<Slide>().prefs();
                    let x = if p.edge == Edge::Left { next.x } else { next.x + next.w - home.w };
                    if home.x != x && native::place_of(&i.window).is_some_and(|r| !resized(home, r)) {
                        let dest = Rect { x, ..home };
                        let many = o.state().items.len() > 1;
                        let mut result = Ok(home);
                        crate::rim::come(&app, dest, p.edge, d.scale, how(&i, many, &p), true, |h| {
                            result = native::seat(&i.window, dest, h)
                        });
                        if let Ok(at) = result {
                            home = at;
                            anchor = at;
                            log(app.state::<WindowService>().note_place(slot, at));
                        }
                    }
                    previous = Some(next);
                }
            }
            let actual = native::place_of(&i.window);
            if let Some(r) = actual.filter(|b| {
                !mirror::is(&i.window)
                    && b.w > 0.
                    && b.h > 0.
                    && (resized(home, *b) || b.x != home.x || b.y != home.y)
                    && (sizing || !pulled_out(anchor, *b, scale, pressed))
            }) {
                let Ok(_guard) = o.moving.try_lock() else { continue };
                if TURN.load(std::sync::atomic::Ordering::SeqCst) != turn {
                    return;
                }
                let p = app.state::<Slide>().prefs();
                let Ok(d) = slide::display_in_use(&app) else { continue };
                let many = o.state().items.len() > 1;
                crate::rim::come(&app, r, p.edge, d.scale, how(&i, many, &p), true, |_| {});
                log(app.state::<WindowService>().note_place(slot, r));
                if resized(home, r) {
                    pending_size.1 =
                        Some((Instant::now(), size_key(&i, &p), json!([r.w / d.scale, r.h / d.scale]).to_string()));
                    anchor = r;
                }
                scale = d.scale;
                home = r;
                continue;
            }
            if !ol_platform_windows::overlay::pressed() {
                pressed = false;
                anchor = home;
            }
            if pending_size.1.as_ref().is_some_and(|(t, _, _)| t.elapsed() >= Duration::from_millis(160)) {
                pending_size.save();
            }
            let near =
                |r: &Rect| [r.x - home.x, r.y - home.y, r.w - home.w, r.h - home.h].iter().all(|v| v.abs() < 6.0);
            // Asked often, so only for its place: all that is known of a window takes a hundred times as long.
            if !may_detach(moving || native::moving(&i.window), sizing, grip) {
                continue;
            }
            if !actual.is_some_and(|b| near(&b)) {
                let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
                if TURN.load(std::sync::atomic::Ordering::SeqCst) == turn {
                    crate::rim::drop_it(&app);
                }
                return;
            }
        }
    });
}
/// Until when an app that is chosen from the list belongs here, since the list was opened for that.
fn held_until() -> MutexGuard<'static, Option<Instant>> {
    static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
    UNTIL.lock().unwrap_or_else(PoisonError::into_inner)
}
fn attach(app: &AppHandle, w: &WindowInfo) -> AppResult<()> {
    held_until().take();
    let o = of(app);
    if w.fullscreen {
        o.app.platform.set_full_screen(&w.id, false)?;
    }
    let known = o.state().items.iter().find(|i| i.window == w.id).map(|i| i.slot);
    if let Some(slot) = known {
        return bring_in(app, slot, true);
    }
    if in_front(&o, &w.id) {
        // The window itself is what was used before; without it that is the next one below.
        o.state().before.take_if(|b| *b == w.id);
    }
    let p = app.state::<Slide>().prefs();
    let on = native::topmost(&w.id)?;
    let service = app.state::<WindowService>();
    let slot = service.register_slot(Some(&w.id), p.edge, p.width, FoldMode::Return)?.id;
    if let Err(error) = service.remember_topmost(slot, on) {
        service.release_slot(slot)?;
        return Err(error);
    }
    // The window of the phone belongs to this app, and is not called like it.
    let name = if mirror::is(&w.id) { mirror::kind::called().to_owned() } else { w.app_name.clone() };
    o.state().items.push(Item {
        slot,
        resize: w.resizable && !mirror::is(&w.id),
        window: w.id.clone(),
        app_id: w.app_id.clone(),
        name,
    });
    if let Err(e) = bring_in(app, slot, true) {
        remove(app, slot)?;
        return Err(e);
    }
    slide::refresh_edges(app)
}
// ---- the phone

/// Its screen has come: it takes its place as a card, and comes out at once.
pub fn phone_came(app: &AppHandle) -> AppResult<()> {
    let id = mirror::id().ok_or_else(|| AppError::new(ErrorCode::NotFound, "아이폰 화면을 찾지 못했습니다."))?;
    let w = app.state::<Arc<App>>().platform.window(&id)?;
    attach(app, &w)
}
fn phone(app: &AppHandle) -> Option<u32> {
    let id = mirror::id()?;
    of(app).state().items.iter().find(|i| i.window == id).map(|i| i.slot)
}
/// It was turned, or is to have another size.
pub fn phone_visible(app: &AppHandle) -> Option<bool> {
    let slot = phone(app)?;
    let over = of(app);
    let s = over.state();
    Some(s.shown && s.current == Some(slot))
}

pub fn phone_turned(app: &AppHandle) {
    let Some(slot) = phone(app) else { return };
    log(refit(app, slot));
}
pub fn reanchor(app: &AppHandle) {
    let o = of(app);
    let slot = {
        let s = o.state();
        s.current.filter(|_| s.shown && s.wanted)
    };
    if let Some(slot) = slot {
        log(refit(app, slot));
    }
}
fn refit(app: &AppHandle, slot: u32) -> AppResult<()> {
    let o = of(app);
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let s = o.state();
        if !s.shown || s.current != Some(slot) {
            // It gets its new form when it comes.
            return Ok(());
        }
    }
    let i = o.item(slot)?;
    let (p, d) = (app.state::<Slide>().prefs(), ol_platform_windows::attachment::attached(slide::display_in_use(app)?));
    if mirror::is(&i.window) {
        mirror::set_size(crate::iphone::on_display(app, &d.id)?);
    }
    let home = o.app.platform.place_window(&i.window, seat_of(&o, &i, &p, &d))?;
    let many = o.state().items.len() > 1;
    let mut at = Ok(home);
    crate::rim::come(app, home, p.edge, d.scale, how(&i, many, &p), true, |rim| {
        at = native::seat(&i.window, home, rim);
    });
    let at = at?;
    app.state::<WindowService>().note_place(slot, at)?;
    mind(app, slot, at);
    Ok(())
}
/// `id` is what its window was.
pub fn phone_went(app: &AppHandle, id: &str) {
    let slot = of(app).state().items.iter().find(|i| i.window == id).map(|i| i.slot);
    if let Some(slot) = slot {
        log(remove(app, slot));
    }
}
/// Brings it out, wherever it is.
pub fn phone_show(app: &AppHandle) -> AppResult<()> {
    match phone(app) {
        Some(slot) => bring_in(app, slot, true),
        None => phone_came(app),
    }
}
fn remove(app: &AppHandle, slot: u32) -> AppResult<()> {
    release(app, slot)?;
    slide::refresh_edges(app)
}

fn release(app: &AppHandle, slot: u32) -> AppResult<()> {
    let o = of(app);
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    let i = o.item(slot)?;
    // Back at its place it would be below everything if it had waited there.
    let waited = !(o.state().shown && o.state().current == Some(slot));
    let mut freed = Ok(());
    let mut free = || freed = app.state::<WindowService>().release_slot(slot);
    if waited {
        free();
    } else {
        crate::rim::go(app, reduce(app), free);
    }
    if mirror::is(&i.window) {
        // It stands by itself from now on, with an edge of its own.
        mirror::ask(mirror::Ask::Free);
    } else {
        freed?;
    }
    {
        let mut s = o.state();
        s.items.retain(|i| i.slot != slot);
        if s.current == Some(slot) {
            s.current = s.items.last().map(|i| i.slot);
            s.shown = false;
            s.wanted = false;
        }
    }
    if waited {
        native::raise(&i.window);
    }
    o.announce();
    Ok(())
}
pub fn release_all(app: &AppHandle) {
    let slots: Vec<u32> = of(app).state().items.iter().map(|i| i.slot).collect();
    for s in slots {
        if let Err(e) = release(app, s) {
            eprintln!("Slide Over 창 복구 실패: {}", e.code.as_str());
        }
    }
}

/// The pointer reached the screen edge: the card comes, but never goes this way.
pub fn edge_touched(app: &AppHandle) -> AppResult<()> {
    if of(app).state().wanted {
        return Ok(());
    }
    call(app, false).map(drop)
}

/// The screen is locked, or there is another one: the card goes, and what waits unseen stays beyond all screens.
pub fn put_aside(app: &AppHandle) {
    let Some(o) = app.try_state::<Arc<Over>>().map(|o| o.inner().clone()) else { return };
    log(push_out(app));
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    let (p, items) = (app.state::<Slide>().prefs(), o.state().items.clone());
    let Ok(all) = o.app.platform.list_displays() else { return };
    let left = all.iter().map(|d| d.frame.x).fold(f64::MAX, f64::min);
    let right = all.iter().map(|d| d.frame.x + d.frame.w).fold(f64::MIN, f64::max);
    for i in items {
        let Ok(w) = o.app.platform.window(&i.window) else { continue };
        let x = if p.edge == Edge::Left { left - w.bounds.w - 24. } else { right + 24. };
        if !w.minimized && (w.bounds.x - x).abs() > 3. {
            let to = Rect { x, ..w.bounds };
            log(app.state::<WindowService>().note_place(i.slot, to));
            log(o.app.platform.shift_window(&i.window, x, w.bounds.y));
        }
    }
}

/// Another window came to the front.
pub fn front_changed(app: &AppHandle, _pid: i32) {
    let Some(over) = app.try_state::<Arc<Over>>().map(|o| o.inner().clone()) else { return };
    // Neither the taskbar nor a panel of ours is a window anybody works in.
    let Some(front) = over.app.platform.foreground_window().ok().flatten().filter(|w| w.focused) else { return };
    let (card, out, before, just) = {
        let mut s = over.state();
        let card = s.items.iter().find(|i| i.window == front.id).map(|i| i.slot);
        let before = s.before.clone();
        if card.is_none() {
            s.before = Some(front.id.clone());
        }
        let out = s.current.filter(|_| s.shown);
        (card, out, before, s.went.is_some_and(|t| t.elapsed() < Duration::from_millis(900)))
    };
    match (card, out) {
        // Something else was chosen: the card goes, if the person wants it so.
        (None, Some(slot)) if leaves(app, slot) => {
            log(push_out(app));
        }
        // One that waits beyond the screen has the keyboard, and nobody may type into something unseen.
        (Some(slot), out) if out != Some(slot) => {
            // Windows chooses the next window by itself when the one in front goes, and may do so late after a card went.
            let by_itself = just || before.is_none_or(|b| !seen(&over, &b));
            if by_itself {
                give_back(&over);
            } else {
                log(bring_in(app, slot, true));
            }
        }
        _ => {}
    }
    // Closed for good meanwhile: there is nothing to call any more.
    let items = over.state().items.clone();
    for i in items {
        if over.app.platform.window(&i.window).is_err_and(|e| e.code == ErrorCode::NotFound)
            && !native::exists(&i.window)
        {
            log(remove(app, i.slot));
        }
    }
}
/// Nobody waits for the answer, so a failure at least shows up in the log.
fn log(r: AppResult<()>) {
    if let Err(e) = r {
        eprintln!("slide over failed: {}: {}", e.code.as_str(), e.message);
    }
}

/// Brings the following app of the stack; with a single one there is nothing to change.
fn next(app: &AppHandle) -> AppResult<()> {
    let next = {
        let over = of(app);
        let s = over.state();
        let at = s.items.iter().position(|i| Some(i.slot) == s.current).unwrap_or(0);
        s.items.get((at + 1) % s.items.len().max(1)).map(|i| i.slot)
    };
    let next = next.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Slide Over로 연 앱이 없습니다."))?;
    bring_in(app, next, true)
}

pub fn toggle(app: &AppHandle) -> AppResult<Value> {
    call(app, true)
}
fn call(app: &AppHandle, keyboard: bool) -> AppResult<Value> {
    let over = of(app);
    let (shown, current) = {
        let s = over.state();
        (s.wanted && !s.items.is_empty(), s.current.or_else(|| s.items.last().map(|i| i.slot)))
    };
    if shown {
        push_out(app)?;
    } else {
        let Some(slot) = current else {
            // Nothing to call yet: offer the apps, each with its button to float it.
            slide::show(app, Some("dock"), true)?;
            return Ok(over.view());
        };
        bring_in(app, slot, keyboard)?;
    }
    Ok(over.view())
}

fn on(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::Window), allowed_when_paused: false, ..spec }
}
fn hot(name: &'static str) -> CommandSpec {
    CommandSpec { sources: UI_AND_HOTKEY, ..on(write(name)) }
}

// The launcher may have hidden before Windows reports a failure.
fn announce_error(app: &AppHandle, error: AppError) -> AppError {
    if !slide::is_visible(app) {
        crate::alarm::say(
            app,
            crate::alarm::Note {
                about: crate::alarm::About::Phone,
                title: "Slide Over로 열지 못했습니다.".into(),
                text: error.message.clone(),
                buttons: Vec::new(),
                hold: Some(5.0),
                page: "dock",
                open: None,
            },
        );
    }
    error
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Target {
        id: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct AppId {
        id: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SlotId {
        slot: u32,
    }
    // The same from the layouts that Windows shows at the button that makes a window large.
    let h = handle.clone();
    ol_platform_windows::snap::watch(Arc::new(move |id| {
        crate::commands::run_in_background(&h, "over.attach", json!({ "id": id }));
    }));
    let h = handle.clone();
    r.register(on(read("over.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(hot("over.attach"), move |_, args| {
        let id = parse_args::<Target>(args)?.id;
        let w = h.state::<WindowService>().resolve(id.as_deref()).map_err(|e| {
            if e.code == ErrorCode::NotFound {
                AppError::new(
                    e.code,
                    "창을 찾지 못했습니다. 닫힌 창이나 관리자 권한으로 실행한 앱의 창은 사용할 수 없습니다.",
                )
            } else {
                e
            }
        })?;
        if slide::is_visible(&h) {
            slide::hide(&h)?;
        }
        attach(&h, &w).map_err(|e| announce_error(&h, e))?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(
        CommandSpec { sources: crate::commands::UI_AND_WORKFLOW, ..on(write("over.open_app")) },
        move |_, args| {
            let id = parse_args::<AppId>(args)?.id;
            let over = of(&h);
            let os = &over.app.platform;
            let find =
                || os.list_windows().map(|l| l.into_iter().filter(|w| w.app_id == id).min_by_key(|w| w.fullscreen));
            if slide::is_visible(&h) {
                slide::hide(&h)?;
            }
            let known = over.state().items.iter().find(|i| i.app_id == id).map(|i| i.slot);
            let report = |e| announce_error(&h, e);
            if let Some(slot) = known {
                bring_in(&h, slot, true).map_err(report)?;
                return Ok(over.view());
            }
            let mut w = find().map_err(report)?;
            if w.is_none() {
                os.launch_app(&id).map_err(report)?;
                let until = Instant::now() + Duration::from_secs(8);
                while w.is_none() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(120));
                    w = find().map_err(report)?;
                }
            }
            let w =
                w.ok_or_else(|| AppError::new(ErrorCode::NotFound, "이 앱의 창을 찾지 못했습니다.")).map_err(report)?;
            attach(&h, &w).map_err(report)?;
            Ok(over.view())
        },
    );
    let h = handle.clone();
    r.register(hot("over.toggle"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        toggle(&h)
    });
    let h = handle.clone();
    r.register(on(write("over.show")), move |_, args| {
        let slot = parse_args::<SlotId>(args)?.slot;
        if slide::is_visible(&h) {
            slide::hide(&h)?;
        }
        bring_in(&h, slot, true)?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(on(write("over.tool")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            what: String,
        }
        let what = parse_args::<Args>(args)?.what;
        let out = {
            let o = of(&h);
            let s = o.state();
            s.current.filter(|_| s.shown)
        };
        match (what.as_str(), out) {
            ("in", _) => push_out(&h)?,
            ("next", _) => next(&h)?,
            // The apps, each with its button that puts it here.
            ("add", _) => {
                *held_until() = Some(Instant::now() + Duration::from_secs(60));
                slide::show(&h, Some("dock"), true)?;
            }
            ("phone", _) => crate::iphone::bring(&h)?,
            ("width", _) => widen(&h)?,
            ("keep", Some(slot)) => keep(&h, slot)?,
            ("out", Some(slot)) => remove(&h, slot)?,
            ("disconnect", Some(slot)) => {
                let windows = of(&h);
                let current = windows.item(slot)?;
                if mirror::is(&current.window) {
                    windows.app.platform.close_window(&current.window)?;
                }
            }
            ("home", Some(_)) => drop(mirror::ask(mirror::Ask::Home)),
            ("fetch", Some(_)) => drop(mirror::fetch()),
            ("choose", Some(_)) => drop(mirror::choose()),
            ("apps", Some(_)) => drop(mirror::ask(mirror::Ask::Apps)),
            ("smaller", Some(_)) => crate::iphone::resize(&h, false)?,
            ("larger", Some(_)) => crate::iphone::resize(&h, true)?,
            _ => return Err(AppError::invalid("없는 단추입니다.")),
        }
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(hot("over.next"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        next(&h)?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(on(write("over.remove")), move |_, args| {
        remove(&h, parse_args::<SlotId>(args)?.slot)?;
        Ok(of(&h).view())
    });
}

// ---- for the trackpad

pub fn has_apps(app: &AppHandle) -> bool {
    app.try_state::<Arc<Over>>().is_some_and(|o| o.has_apps())
}
/// Whether a card is out.
pub fn is_out(app: &AppHandle) -> bool {
    let o = of(app);
    let s = o.state();
    s.wanted && !s.items.is_empty()
}
/// Three fingers to a side: the app before or after the one that is out. The one that waits comes out first.
pub fn pass(app: &AppHandle, back: bool) -> AppResult<()> {
    let o = of(app);
    let to = {
        let s = o.state();
        let n = s.items.len();
        let Some(at) = s.items.iter().position(|i| Some(i.slot) == s.current).or(n.checked_sub(1)) else {
            return Ok(());
        };
        let to = if !s.wanted {
            at
        } else if back {
            (at + n - 1) % n
        } else {
            (at + 1) % n
        };
        eprintln!("three fingers: {} of {n}, out {}", to + 1, s.wanted);
        (s.items[to].slot, s.wanted && to == at)
    };
    let (to, alone) = to;
    if alone {
        // Silence would look as if it were broken.
        crate::alarm::say(
            app,
            crate::alarm::Note {
                about: crate::alarm::About::Phone,
                title: "바꿀 앱이 없습니다.".into(),
                text: "앱을 하나 더 담으세요.".into(),
                buttons: vec![("추가", "over.tool", json!({ "what": "add" }))],
                hold: Some(4.0),
                page: "dock",
                open: None,
            },
        );
        return Ok(());
    }
    bring_in(app, to, true)
}
/// The following app of the stack; with a single one there is nothing to change.
pub fn step(app: &AppHandle) -> AppResult<()> {
    if of(app).state().items.len() > 1 {
        next(app)
    } else {
        Ok(())
    }
}
