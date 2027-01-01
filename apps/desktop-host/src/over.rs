//! Slide Over for real apps: a stack of windows that glide in from the side over whatever the user is doing, stay on
//! top, take clicks and keys, and glide away again.
//!
//! While the user works in the card, the real window is in front at the same place and the card steps aside. As soon
//! as another app comes forward, the card covers the spot with the live picture. In a full-screen Space, where no
//! foreign window may appear, the card stays and passes the input on.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY, UI_AND_WORKFLOW};
use crate::slide::{self, Slide};
use ol_core::window::{Edge, Rect, WindowInfo};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router, Source};
use ol_platform_macos::card::{self, CardEvent};
use ol_window::{FoldMode, WindowService};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// Above and below: room for the hollows with which the card hangs on the edge.
const GAP: f64 = 28.0;
/// To the side of the screen: none, the card hangs on it.
const BESIDE: f64 = 0.0;

#[derive(Clone)]
struct Item {
    slot: u32,
    window: String,
    app_id: String,
    name: String,
    pid: i32,
    /// Home of a window that waits past the edge of the screen.
    parked: Option<Rect>,
}

#[derive(Default)]
struct State {
    items: Vec<Item>,
    /// Slot of the card that is out, or was last.
    current: Option<u32>,
    /// Actual size after the app applies its minimum, before any manual resize.
    placed: Option<(Rect, bool)>,
    shown: bool,
    /// The real window is in front and the card has stepped aside.
    live: bool,
    /// The user is in a full-screen Space, so the real window cannot come here.
    apart: bool,
}

pub struct Over {
    app: Arc<App>,
    state: Mutex<State>,
    /// One movement at a time.
    moving: Mutex<()>,
}

impl Over {
    pub fn new(app: &Arc<App>) -> Self {
        Self { app: app.clone(), state: Mutex::default(), moving: Mutex::default() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// One movement at a time. Only the main thread waits for nobody: it ends the app, and whoever is moving something
    /// waits for it.
    fn alone(&self) -> Option<MutexGuard<'_, ()>> {
        if !ol_platform_macos::is_main() {
            return Some(self.moving.lock().unwrap_or_else(PoisonError::into_inner));
        }
        match self.moving.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
    fn item(&self, slot: u32) -> AppResult<Item> {
        let found = self.state().items.iter().find(|i| i.slot == slot).cloned();
        found.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Slide Over에서 이 앱을 찾을 수 없습니다."))
    }
    /// The app of the card that is out.
    fn out(&self) -> Option<Item> {
        let s = self.state();
        let slot = s.current.filter(|_| s.shown)?;
        s.items.iter().find(|i| i.slot == slot).cloned()
    }
    fn park(&self, slot: u32, home: Option<Rect>) {
        if let Some(i) = self.state().items.iter_mut().find(|i| i.slot == slot) {
            i.parked = home;
        }
    }
    pub fn has_apps(&self) -> bool {
        !self.state().items.is_empty()
    }
    fn view(&self) -> Value {
        let s = self.state();
        json!({
            "items": s.items.iter().map(|i| json!({
                "slot": i.slot, "appId": i.app_id, "appName": i.name,
                "shown": s.shown && s.current == Some(i.slot),
            })).collect::<Vec<_>>(),
        })
    }
    fn announce(&self) {
        self.app.bus.publish("over.changed", None, self.view());
    }
}

fn of(app: &AppHandle) -> Arc<Over> {
    app.state::<Arc<Over>>().inner().clone()
}

fn reduce(app: &AppHandle) -> bool {
    slide::reduce_motion(app)
}

fn lost(e: &AppError) -> bool {
    e.code == ErrorCode::NotFound
}

/// Whether its window is closed for good. A window that is just being hidden or put on other desktops says for a moment that
/// it is not there, and nobody may lose an app from here because of that.
fn is_closed(over: &Over, i: &Item) -> bool {
    for wait in [0, 60, 120, 240] {
        std::thread::sleep(Duration::from_millis(wait));
        if !over.app.platform.window(&i.window).is_err_and(|e| lost(&e)) {
            return false;
        }
    }
    #[cfg(feature = "selftest")]
    eprintln!("closed: {}", i.app_id);
    true
}

fn listener(app: &AppHandle) -> card::CardListener {
    let app = app.clone();
    Arc::new(move |e| {
        let app = app.clone();
        // Card events arrive on the main thread or a capture queue; moving windows must wait on neither.
        std::thread::spawn(move || on_event(&app, e));
    })
}

/// In front of the user right now: is it a full-screen Space?
fn full_screen(over: &Over) -> bool {
    over.app.platform.foreground_window().ok().flatten().is_some_and(|w| w.fullscreen)
}

/// Where a window waits unseen: a single point of its corner stays inside the screen, or macOS would pull it back.
fn waiting_place(over: &Over) -> Option<(f64, f64)> {
    // With several displays "past the edge" may be the next screen.
    match over.app.platform.list_displays().ok()?.as_slice() {
        [d] => Some((d.frame.x + d.frame.w - 1.0, d.frame.y + d.frame.h - 1.0)),
        _ => None,
    }
}

/// Hiding takes every window of the app along, so an app with several gets only this one tucked away.
fn hide_real(over: &Over, i: &Item, hidden: bool) -> AppResult<()> {
    let os = &over.app.platform;
    let parked = over.state().items.iter().find(|x| x.slot == i.slot).and_then(|x| x.parked);
    if !hidden {
        if let Some(home) = parked {
            os.shift_window(&i.window, home.x, home.y)?;
            over.park(i.slot, None);
        }
        if os.window(&i.window).is_ok_and(|w| w.minimized) {
            os.set_minimized(&i.window, false)?;
        }
        return os.hide_app(&i.window, false);
    }
    if parked.is_some() {
        return Ok(());
    }
    // Not knowing counts as several: hiding the app could take other documents along.
    let one = os.windows_of(&i.app_id).is_ok_and(|l| !ol_platform_macos::has_several(&i.app_id, l.len()));
    if one {
        os.make_way(i.pid);
        return os.hide_app(&i.window, true);
    }
    let w = os.window(&i.window)?;
    match waiting_place(over).filter(|_| !w.minimized) {
        Some((x, y)) => {
            over.park(i.slot, Some(w.bounds));
            os.shift_window(&i.window, x, y)?;
        }
        None => os.set_minimized(&i.window, true)?,
    }
    // The app stays in front although its window is gone; give the keyboard back to what the user sees, or the next
    // letters would go to another document of the same app.
    let done = os.yield_front(i.pid);
    // When macOS brings the app to the front later, it gives the keys to its main window: not to the one nobody sees.
    let others = os.windows_of(&i.app_id).unwrap_or_default();
    if let Some(w) = others.iter().find(|w| w.id != i.window && !w.minimized && !w.fullscreen) {
        let _ = os.make_main(&w.id);
    }
    done
}

/// Lets the real window take over at the card's place. Quietly stays with the card when macOS refuses, or when the
/// window is on another desktop. Says whether the window has the keyboard.
fn hand_over(over: &Over, i: &Item) -> bool {
    let os = &over.app.platform;
    if !os.is_here(&i.window) {
        over.state().apart = true;
        return false;
    }
    if os.activate_window(&i.window).is_err() {
        return false;
    }
    over.state().live = true;
    // The app needs a moment to draw itself in front before the card may go.
    let ready = os.wait_for_focus(&i.window, 350);
    std::thread::sleep(Duration::from_millis(30));
    let _ = card::step_aside();
    // Nobody sees the picture now, so nothing is looked at.
    let _ = card::blind();
    ready
}

/// The real window stays before all others, whoever has the keyboard. Where macOS does not let it, the live picture takes
/// its place as before.
fn stay_on_top(app: &AppHandle, over: &Over, i: &Item) {
    static LAST: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    let os = &over.app.platform;
    let Ok(w) = os.window(&i.window) else { return };
    let often = {
        // An app that insists on being first must not make the two change places for ever.
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        // Who presses around a lot is no such app.
        if ol_platform_macos::pressed_within(1.0) {
            last.clear();
        }
        last.retain(|t| t.elapsed() < Duration::from_secs(8));
        last.push(Instant::now());
        last.len() > 5
    };
    #[cfg(feature = "selftest")]
    eprintln!("stay on top, often {often}");
    let _ = card::cover(w.bounds);
    if !often && os.lift(&i.window) {
        over.state().live = true;
        let _ = card::step_aside();
        let _ = card::blind();
        return;
    }
    over.state().live = false;
    if let Err(e) = picture(app, i) {
        // An empty board would only cover the window.
        clear_card(over);
        over.announce();
        log(Err(e));
    }
}

/// The live picture. The window server lists a window again only a moment after it reappears.
fn picture(app: &AppHandle, i: &Item) -> AppResult<()> {
    let until = Instant::now() + Duration::from_millis(1500);
    loop {
        let bounds = of(app).app.platform.window(&i.window)?.bounds;
        match card::mirror(i.pid, bounds, listener(app)) {
            Err(e) if lost(&e) && Instant::now() < until => std::thread::sleep(Duration::from_millis(60)),
            other => return other,
        }
    }
}

/// Brings the card of an app in. `keyboard` says whether the person asked for it or only came by.
fn bring_in(app: &AppHandle, slot: u32, keyboard: bool) -> AppResult<()> {
    let over = of(app);
    tell(&format!("bring in {slot}"));
    let one = over.alone();
    let r = come(app, &over, slot, keyboard);
    tell(&format!("brought in {slot}"));
    let Err(e) = r else { return r.and_then(|soft| soft.map_or(Ok(()), Err)) };
    // Nothing may stay hidden or tucked away because of this.
    let gone = over.item(slot).is_ok_and(|i| is_closed(&over, &i));
    if gone {
        let _ = take_out(app, &over, slot);
    } else if let Ok(i) = over.item(slot) {
        clear_card(&over);
        let _ = hide_real(&over, &i, false);
        let _ = app.state::<WindowService>().fold_slot(slot);
        over.announce();
    }
    drop(one);
    if gone {
        let _ = slide::refresh_edges(app);
    }
    Err(e)
}
/// `Ok` with an error in it: the window is there, only its picture is not.
fn come(app: &AppHandle, over: &Arc<Over>, slot: u32, keyboard: bool) -> AppResult<Option<AppError>> {
    let mut i = over.item(slot)?;
    let (out, live, current) = {
        let s = over.state();
        (s.shown, s.live, s.current)
    };
    if out && current == Some(slot) {
        if keyboard && !live && !over.state().apart {
            hand_over(over, &i);
        }
        return Ok(None);
    }
    let apart = full_screen(over);
    if let Some(old) = current.filter(|_| out).and_then(|c| over.item(c).ok()) {
        let _ = put_away(app, over, &old, reduce(app));
    }
    let os = over.app.platform.clone();
    let service = app.state::<WindowService>();
    let now = os.window(&i.window)?;
    if now.fullscreen {
        // The person made it large while it was the card.
        let new = leave_full(app, &now)?.id;
        service.follow(slot, &new)?;
        if let Some(x) = over.state().items.iter_mut().find(|x| x.slot == slot) {
            x.window.clone_from(&new);
        }
        i.window = new;
    }
    let prefs = app.state::<Slide>().prefs();
    let area = slide::display_in_use(app)?.work_area;
    let wanted = seat_for(over, &i, &prefs, &area);
    let _ = card::tools(over.state().items.len() > 1, prefs.over_wide);
    // Before it is shown again: an app on one desktop would take the person there.
    os.everywhere(i.pid, true);
    // Out of sight while it is resized, so it does not jump across the screen. Before that it is written down where it
    // goes: if everything ends here, the next start finds it by its size.
    service.note_place(slot, wanted)?;
    tell("before hiding");
    hide_real(over, &i, true)?;
    tell("hidden");
    let parked = waiting_place(over).filter(|_| over.item(slot).is_ok_and(|i| i.parked.is_some()));
    let mut at = if let Some((x, y)) = parked {
        // Sized while out of sight; it moves here only once the card covers the place.
        let real = os.place_window(&i.window, Rect::new(x, y, wanted.w, wanted.h))?;
        Rect::new(wanted.x, wanted.y, real.w, real.h)
    } else {
        service.place_slot(slot, wanted, &area)?.actual
    };
    // An app with its own minimum width still hangs on the edge, or fills the screen at most.
    if prefs.edge == Edge::Right && (at.x + at.w - (area.x + area.w - BESIDE)).abs() > 1.0 {
        at.x = (area.x + area.w - BESIDE - at.w).max(area.x);
        if parked.is_none() {
            at = os.place_window(&i.window, at)?;
        }
    }
    if parked.is_some() {
        over.park(slot, Some(at));
        service.note_place(slot, at)?;
    }
    let same = current == Some(slot);
    let icon = if same { None } else { os.app_icon(&i.app_id, 128).ok() };
    card::prepare(i.pid, at, prefs.edge, icon, same, listener(app))?;
    {
        let mut s = over.state();
        s.current = Some(slot);
        s.placed = Some((at, prefs.over_wide));
        s.shown = true;
        s.live = false;
        s.apart = apart;
    }
    over.announce();
    if apart {
        // Keys go to the app's main window, which need not be this one.
        let _ = os.make_main(&i.window);
    }
    tell("before the card");
    card::slide_in(apart && keyboard, reduce(app))?;
    tell("card in");
    hide_real(over, &i, false)?;
    // The window server lists it a moment after it reappears.
    let until = Instant::now() + Duration::from_millis(700);
    while !apart && !os.is_here(&i.window) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !apart && os.is_here(&i.window) {
        // The window itself, no picture of it: it can be used at once.
        if !(keyboard && hand_over(over, &i)) && !over.state().live {
            stay_on_top(app, over, &i);
        }
        return Ok(None);
    }
    let soft = picture(app, &i).err();
    if keyboard && !apart && !hand_over(over, &i) && over.state().apart {
        // Its window is on another desktop: the card takes the keys and hands them on.
        let _ = os.make_main(&i.window);
        let _ = card::take_keys();
    }
    match soft {
        // Without a picture an empty board would only be in the way of the window.
        Some(e) if !over.state().live => {
            clear_card(over);
            Err(e)
        }
        soft => Ok(soft),
    }
}

/// Where the card hangs. The wide one takes a little less than half of the screen.
fn seat(prefs: &slide::Prefs, area: &Rect) -> Rect {
    let wide = if prefs.over_wide { (area.w * 0.46).max(prefs.width + 80.0) } else { prefs.width };
    let width = wide.min(area.w - 2.0 * GAP);
    let x = if prefs.edge == Edge::Left { area.x + BESIDE } else { area.x + area.w - width - BESIDE };
    Rect::new(x, area.y + GAP, width, area.h - 2.0 * GAP)
}

fn size_key(i: &Item, wide: bool) -> String {
    format!("over.size.{wide}.{}", i.app_id)
}

fn seat_for(over: &Over, i: &Item, prefs: &slide::Prefs, area: &Rect) -> Rect {
    let saved = over
        .app
        .store()
        .setting(&size_key(i, prefs.over_wide))
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<(f64, f64)>(&s).ok());
    fit_card(seat(prefs, area), prefs.edge, area, saved)
}

fn fit_card(mut r: Rect, edge: Edge, area: &Rect, saved: Option<(f64, f64)>) -> Rect {
    if let Some((w, h)) = saved.filter(|(w, h)| *w > 0. && *h > 0.) {
        r.w = w.min(area.w);
        r.h = h.min(area.h);
        r.y = area.y + (area.h - r.h) / 2.;
        if edge == Edge::Right {
            r.x = area.x + area.w - r.w;
        }
    }
    r
}

fn resized(old: Rect, new: Rect) -> bool {
    new.is_valid() && ((old.w - new.w).abs() > 1. || (old.h - new.h).abs() > 1.)
}

fn remember(over: &Over, i: &Item, w: &WindowInfo) {
    let s = over.state();
    if !s.live || s.current != Some(i.slot) || w.fullscreen || w.minimized || i.app_id.is_empty() {
        return;
    }
    let Some((at, wide)) = s.placed else { return };
    drop(s);
    let r = w.bounds;
    if resized(at, r) {
        log(over.app.store().set_setting(&size_key(i, wide), &json!([r.w, r.h]).to_string()));
    }
}

fn finish_resize(app: &AppHandle, over: &Over, i: &Item) -> AppResult<()> {
    let Some((old, wide)) = over.state().placed else { return Ok(()) };
    let os = &over.app.platform;
    let w = os.window(&i.window)?;
    if !over.state().live || w.fullscreen || w.minimized || !w.resizable || !resized(old, w.bounds) {
        return Ok(());
    }
    let displays = os.list_displays()?;
    let Some(d) = ol_core::window::display_for(&old, &displays) else { return Ok(()) };
    let area = d.work_area;
    let mut at = w.bounds;
    at.x = if app.state::<Slide>().prefs().edge == Edge::Right { area.x + area.w - at.w } else { area.x };
    at = at.clamped_to(&area);
    if at.distance(&w.bounds) > 1. {
        at = os.place_window(&i.window, at)?;
    }
    remember(over, i, &WindowInfo { bounds: at, ..w });
    app.state::<WindowService>().note_place(i.slot, at)?;
    over.state().placed = Some((at, wide));
    card::reframe(at)
}

#[test]
fn saved_card_fits_and_stays_attached() {
    let area = Rect::new(100., 20., 800., 600.);
    assert!(!resized(area, Rect::new(120., 30., 800., 600.)));
    assert!(resized(area, Rect::new(120., 30., 780., 600.)));
    assert_eq!(fit_card(area, Edge::Right, &area, Some((500., 400.))), Rect::new(400., 120., 500., 400.));
    assert_eq!(fit_card(area, Edge::Left, &area, Some((900., 700.))), area);
}

/// The other width, for the card that is out and for all that follow.
fn widen(app: &AppHandle) -> AppResult<()> {
    let prefs = app.state::<Slide>().change(app, |p| p.over_wide = !p.over_wide)?;
    let over = of(app);
    let _one = over.alone();
    let Some(i) = over.out() else { return Ok(()) };
    let area = slide::display_in_use(app)?.work_area;
    let os = &over.app.platform;
    let window = os.window(&i.window)?;
    remember(&over, &i, &window);
    let mut wanted = seat_for(&over, &i, &prefs, &area);
    let now = window.bounds.w;
    if prefs.over_wide && wanted == seat(&prefs, &area) && wanted.w < now + 80.0 {
        // An app that is wide by itself has to get wider all the same.
        let more = (now + 200.0).min(area.w - 2.0 * GAP) - wanted.w;
        wanted.w += more;
        wanted.x -= if prefs.edge == Edge::Right { more } else { 0.0 };
    }
    let mut at = os.place_window(&i.window, wanted)?;
    if prefs.edge == Edge::Right && (at.x + at.w - (area.x + area.w - BESIDE)).abs() > 1.0 {
        // It has a width of its own that it keeps to.
        at.x = (area.x + area.w - BESIDE - at.w).max(area.x);
        at = os.place_window(&i.window, at)?;
    }
    app.state::<WindowService>().note_place(i.slot, at)?;
    let _ = card::tools(over.state().items.len() > 1, prefs.over_wide);
    over.state().placed = Some((at, prefs.over_wide));
    card::reframe(at)?;
    if over.state().live {
        return Ok(());
    }
    picture(app, &i)
}

/// No card any more, whatever became of its window.
fn clear_card(over: &Over) {
    {
        let mut s = over.state();
        s.shown = false;
        s.live = false;
    }
    let _ = card::remove();
    let _ = card::blind();
}

fn put_away(app: &AppHandle, over: &Arc<Over>, i: &Item, reduce: bool) -> AppResult<()> {
    if over.state().live {
        // The picture takes the window's place first, then the window can go unseen.
        match over.app.platform.window(&i.window) {
            Ok(w) => {
                remember(over, i, &w);
                card::cover(w.bounds)?;
            }
            Err(e) if lost(&e) && is_closed(over, i) => return take_out(app, over, i.slot),
            // It does not answer right now; the card goes all the same.
            Err(_) => {}
        }
    }
    {
        let mut s = over.state();
        s.shown = false;
        s.live = false;
    }
    let hidden = hide_real(over, i, true);
    let gone = card::slide_out(reduce);
    // The first card that takes the keyboard brings this whole program to the front with it, although its panel asks for
    // the opposite. The keyboard belongs to what is seen now.
    let _ = over.app.platform.yield_front(i32::try_from(std::process::id()).unwrap_or(-1));
    over.app.platform.everywhere(i.pid, false);
    card::blind()?;
    over.announce();
    see_off(app, i.slot);
    hidden.and(gone)
}

/// An app that was called to the front a moment before it is hidden may answer the two in the wrong order, and stands there
/// again. So it is looked after for a moment, and hidden once more. Later than that it is the person who wants it back.
fn see_off(app: &AppHandle, slot: u32) {
    let over = of(app);
    std::thread::spawn(move || {
        for wait in [60, 120, 200, 300, 300] {
            std::thread::sleep(Duration::from_millis(wait));
            let _one = over.alone();
            // It has been called again since.
            if over.out().is_some_and(|o| o.slot == slot) {
                return;
            }
            let Ok(i) = over.item(slot) else { return };
            let os = &over.app.platform;
            let back = match i.parked {
                Some(_) => os
                    .window(&i.window)
                    .is_ok_and(|w| waiting_place(&over).is_some_and(|(x, _)| w.bounds.x < x - 3.0 && !w.minimized)),
                // What is on the screen counts, and not what the app says about itself.
                None => os.is_here(&i.window),
            };
            if back {
                #[cfg(feature = "selftest")]
                eprintln!("came back by itself: {}", i.app_id);
                if i.parked.is_some() {
                    if let Some((x, y)) = waiting_place(&over) {
                        log(os.shift_window(&i.window, x, y));
                    }
                } else {
                    log(hide_real(&over, &i, true));
                }
            }
        }
    });
}

fn push_out(app: &AppHandle) -> AppResult<()> {
    let over = of(app);
    let _one = over.alone();
    let Some(i) = over.out() else { return Ok(()) };
    put_away(app, &over, &i, reduce(app))
}
/// The screen is locked, or there is another one: the card goes, and what waits unseen stays unseen.
pub fn put_aside(app: &AppHandle) {
    log(push_out(app));
    let over = of(app);
    let _one = over.alone();
    let waiting: Vec<Item> = over.state().items.iter().filter(|i| i.parked.is_some()).cloned().collect();
    for i in waiting {
        let os = &over.app.platform;
        log(match (waiting_place(&over), i.parked) {
            (Some((x, y)), _) => os.shift_window(&i.window, x, y),
            (None, Some(home)) => os.shift_window(&i.window, home.x, home.y).and_then(|()| {
                over.park(i.slot, None);
                os.set_minimized(&i.window, true)
            }),
            _ => Ok(()),
        });
    }
}

/// Nobody waits for the answer of a gesture, so a failure at least shows up in the log.
fn log(r: AppResult<()>) {
    if let Err(e) = r {
        eprintln!("slide over failed: {}: {}", e.code.as_str(), e.message);
    }
}

fn on_event(app: &AppHandle, e: CardEvent) {
    let over = of(app);
    match e {
        CardEvent::PushedAway => return log(push_out(app)),
        CardEvent::Next => return log(step(app)),
        CardEvent::Tool(t) => {
            use ol_platform_macos::tab::Tool;
            return log(match t {
                Tool::In => push_out(app),
                Tool::Next => step(app),
                Tool::Width => widen(app),
                Tool::Out => match over.out() {
                    Some(i) => remove(app, i.slot),
                    None => Ok(()),
                },
            });
        }
        CardEvent::Elsewhere => {
            if app.state::<Slide>().prefs().over_leaves {
                log(push_out(app));
            }
            return;
        }
        _ => {}
    }
    let one = over.alone();
    let Some(i) = over.out() else { return };
    let os = &over.app.platform;
    match e {
        CardEvent::PushedAway | CardEvent::Next | CardEvent::Elsewhere | CardEvent::Tool(_) => {}
        CardEvent::Released => log(finish_resize(app, &over, &i)),
        CardEvent::Lifted => {
            over.state().live = false;
            let _ = hide_real(&over, &i, true);
        }
        CardEvent::Settled => {
            let _ = hide_real(&over, &i, false);
            hand_over(&over, &i);
        }
        CardEvent::Clicked { x, y, count } => {
            let Ok(w) = os.window(&i.window) else { return };
            let (gx, gy) = (w.bounds.x + x, w.bounds.y + y);
            // The app in front may have gone full screen since the card came.
            let apart = full_screen(&over) || !os.is_here(&i.window);
            over.state().apart = apart;
            if apart {
                // What assistive software cannot press gets the click itself. Nobody is taken to another desktop.
                if os.press_at(&i.window, gx, gy).is_err() {
                    let _ = card::click_through(x, y, count);
                }
            } else if hand_over(&over, &i) {
                // The press that brought the window forward should also do what it was meant for. Not when something
                // else has the keyboard now, such as a question nobody has seen in the picture.
                std::thread::sleep(Duration::from_millis(40));
                let _ = card::click(gx, gy, count);
            }
        }
        CardEvent::Below => {
            if over.state().live {
                stay_on_top(app, &over, &i);
            }
        }
        CardEvent::Ended => {
            if is_closed(&over, &i) {
                let _ = take_out(app, &over, i.slot);
                drop(one);
                let _ = slide::refresh_edges(app);
            } else if os.is_away(&i.window) {
                // Hidden or put into the Dock by the person: as good as pushed away.
                clear_card(&over);
                over.announce();
            } else {
                // Another desktop is there, or only the picture ended.
                settle_here(app, &over, &i);
            }
        }
    }
}

/// For the tests: what happened when, and who was in front.
fn tell(_what: &str) {
    #[cfg(all(feature = "selftest", target_os = "macos"))]
    {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let at = START.get_or_init(Instant::now).elapsed().as_millis();
        eprintln!("{at} {_what} (front {:?})", ol_platform_macos::probe::front());
    }
}

/// When another desktop came last.
static CAME: Mutex<Option<Instant>> = Mutex::new(None);
/// Another desktop has come just now. Told apart from `desktop_changed`, which may have to wait for its turn.
pub fn desktop_came() {
    *CAME.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}
/// On a new desktop macOS gives the front to one of the apps there by itself, a moment before or after it says that the
/// desktop is there. Who clicks an app that lives on another desktop has it in front well before that.
fn by_itself(front: Instant) -> bool {
    std::thread::sleep(Duration::from_millis(200).saturating_sub(front.elapsed()));
    let came = *CAME.lock().unwrap_or_else(PoisonError::into_inner);
    came.is_some_and(|t| t > front || front - t < Duration::from_millis(1500))
}

/// Another app came to the front.
pub fn front_changed(app: &AppHandle, pid: i32) {
    let over = of(app);
    tell(&format!("front changed to {pid}"));
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    if pid == own || !over.has_apps() {
        return;
    }
    let waiting = over.state().items.iter().find(|i| i.pid == pid && i.parked.is_some()).map(|i| i.slot);
    if let Some(slot) = waiting {
        call_back(app, pid, slot);
    }
    if !over.state().live {
        return;
    }
    let one = over.alone();
    // Much may have happened while this waited for its turn.
    let front = over.app.platform.foreground_window().ok().flatten();
    let Some(i) = over.out().filter(|_| over.state().live) else { return };
    if front.as_ref().is_some_and(|f| f.app_id == i.app_id) {
        return;
    }
    let os = &over.app.platform;
    let w = match os.window(&i.window) {
        Ok(w) => w,
        Err(e) if lost(&e) && is_closed(&over, &i) => {
            let _ = take_out(app, &over, i.slot);
            drop(one);
            let _ = slide::refresh_edges(app);
            return;
        }
        Err(_) => return,
    };
    if w.fullscreen || os.is_away(&i.window) {
        clear_card(&over);
        over.announce();
        return;
    }
    settle_here(app, &over, &i);
    // Right after the change macOS may still be busy with the order of the windows there.
    for _ in 0..4 {
        if over.state().live || !os.is_here(&i.window) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        settle_here(app, &over, &i);
    }
}

/// The card is out: it has to be seen on the desktop that is there now. The window itself where macOS lets it be, on top.
/// Into the full screen of another app no foreign window may come; there the live picture stands in for it.
fn settle_here(app: &AppHandle, over: &Over, i: &Item) {
    let os = &over.app.platform;
    let Ok(w) = os.window(&i.window) else { return };
    let live = over.state().live;
    if os.is_here(&i.window) {
        over.state().apart = false;
        if !live || !ol_platform_macos::stack::on_top(i.pid, &w.bounds) {
            stay_on_top(app, over, i);
        }
        return;
    }
    {
        let mut s = over.state();
        s.live = false;
        s.apart = true;
    }
    let _ = card::cover(w.bounds);
    if let Err(e) = picture(app, i) {
        clear_card(over);
        over.announce();
        log(Err(e));
    }
}

/// Another desktop came to the front, by a swipe, a key or an app that went full screen.
pub fn desktop_changed(app: &AppHandle) {
    tell("desktop changed");
    let over = of(app);
    if !over.state().shown {
        return;
    }
    let _one = over.alone();
    let Some(i) = over.out() else { return };
    let os = &over.app.platform;
    if os.window(&i.window).is_ok_and(|w| w.fullscreen) || os.is_away(&i.window) {
        clear_card(&over);
        over.announce();
        return;
    }
    settle_here(app, &over, &i);
}

/// A window that waits past the edge can be chosen in its own app, from a menu or a list. Nobody may type into something
/// unseen, so it comes back as the card. Watched only while that app is in front. When nobody chose it, the keyboard
/// goes to what can be seen instead.
fn call_back(app: &AppHandle, pid: i32, slot: u32) {
    static WATCHED: AtomicBool = AtomicBool::new(false);
    if WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (app, over, front) = (app.clone(), of(app), Instant::now());
    std::thread::spawn(move || {
        if by_itself(front) {
            leave_waiting(&over, pid, slot);
        }
        let chosen = loop {
            let Ok(i) = over.item(slot) else { break false };
            let front = over.app.platform.foreground_window().ok().flatten();
            if i.parked.is_none() || front.as_ref().is_some_and(|f| f.app_id != i.app_id) || i.pid != pid {
                break false;
            }
            if front.is_some_and(|f| f.id == i.window) {
                break true;
            }
            std::thread::sleep(Duration::from_millis(400));
        };
        WATCHED.store(false, Ordering::SeqCst);
        if chosen {
            tell("called back");
            log(bring_in(&app, slot, true));
        }
    });
}

/// macOS brought an app to the front whose window waits past the edge: the keys go to another app.
fn leave_waiting(over: &Over, pid: i32, slot: u32) {
    let os = &over.app.platform;
    // It says which window has the keys only a moment after it has come.
    for _ in 0..6 {
        let Ok(i) = over.item(slot) else { return };
        let front = os.foreground_window().ok().flatten();
        if i.parked.is_none() || front.as_ref().is_some_and(|f| f.app_id != i.app_id) {
            return;
        }
        if front.is_some_and(|f| f.id == i.window) {
            tell("came by itself");
            log(os.yield_front(pid));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// The window that has left full screen. Usually it is the same one. Some apps make a new one for that, and then it has
/// to be the only one with its title: any other window of the app is another document.
fn after_full<'a>(now: &'a [WindowInfo], was: &WindowInfo, others: &[String]) -> Option<&'a WindowInfo> {
    let free = |w: &WindowInfo| !w.fullscreen && !w.minimized;
    if let Some(same) = now.iter().find(|w| w.id == was.id) {
        return Some(same).filter(|w| free(w));
    }
    let mut like = now.iter().filter(|w| free(w) && w.title == was.title && !others.contains(&w.id));
    like.next().filter(|_| like.next().is_none())
}

/// Lets a window step out of full screen. The system takes about a second for that.
pub fn leave_full(app: &AppHandle, was: &WindowInfo) -> AppResult<WindowInfo> {
    let stuck = || AppError::new(ErrorCode::Conflict, "이 앱의 전체 화면을 먼저 해제하세요.");
    let os = of(app).app.platform.clone();
    let others: Vec<String> =
        os.windows_of(&was.app_id)?.into_iter().map(|w| w.id).filter(|id| *id != was.id).collect();
    os.set_full_screen(&was.id, false).map_err(|_| stuck())?;
    let until = Instant::now() + Duration::from_secs(6);
    let (mut w, mut calm) = (was.clone(), 0);
    // It has to stay where it is for a moment.
    while calm < 3 {
        std::thread::sleep(Duration::from_millis(150));
        let now = os.window(&was.id).map_or_else(|_| os.windows_of(&was.app_id).unwrap_or_default(), |n| vec![n]);
        match after_full(&now, was, &others) {
            Some(n) => {
                calm = if n.id == w.id && n.bounds == w.bounds { calm + 1 } else { 0 };
                w = n.clone();
            }
            None => calm = 0,
        }
        if Instant::now() > until {
            return Err(stuck());
        }
    }
    Ok(w)
}

fn attach(app: &AppHandle, w: &WindowInfo, keyboard: bool) -> AppResult<()> {
    let over = of(app);
    let known = over.state().items.iter().find(|i| i.window == w.id).map(|i| i.slot);
    let slot = match known {
        Some(s) => s,
        None => {
            let (prefs, service) = (app.state::<Slide>().prefs(), app.state::<WindowService>());
            // One that could not be put back before is still registered.
            let old = service.slots().into_iter().find(|s| s.window_id == w.id);
            let slot = match old {
                Some(s) => s,
                None => service.register_slot(Some(&w.id), prefs.edge, prefs.width, FoldMode::Return)?,
            };
            let pid = over.app.platform.owner(&w.id)?;
            over.state().items.push(Item {
                slot: slot.id,
                window: w.id.clone(),
                app_id: w.app_id.clone(),
                name: w.app_name.clone(),
                pid,
                parked: None,
            });
            slot.id
        }
    };
    bring_in(app, slot, keyboard)?;
    // From now on the screen edge calls the card.
    slide::refresh_edges(app)
}

fn remove(app: &AppHandle, slot: u32) -> AppResult<()> {
    let over = of(app);
    let one = over.alone();
    let r = take_out(app, &over, slot);
    drop(one);
    let _ = slide::refresh_edges(app);
    r
}
/// Puts a window back where the user had it, if it still exists, and forgets it. Whoever calls has the turn.
fn take_out(app: &AppHandle, over: &Arc<Over>, slot: u32) -> AppResult<()> {
    let i = over.item(slot)?;
    if over.out().is_some_and(|o| o.slot == slot) {
        if let Ok(w) = over.app.platform.window(&i.window) {
            remember(over, &i, &w);
        }
        clear_card(over);
    }
    over.app.platform.everywhere(i.pid, false);
    // The app may be gone; then there is nothing to put back.
    let _ = hide_real(over, &i, false);
    let result = app.state::<WindowService>().release_slot(slot);
    {
        let mut s = over.state();
        s.items.retain(|x| x.slot != slot);
        if s.current == Some(slot) {
            s.current = s.items.last().map(|x| x.slot);
            s.shown = false;
            s.live = false;
        }
    }
    over.announce();
    result
}

/// For quit, pause and module off: every window goes back to where the user had it.
pub fn release_all(app: &AppHandle) {
    let slots: Vec<u32> = of(app).state().items.iter().map(|i| i.slot).collect();
    for s in slots {
        let _ = remove(app, s);
    }
}

pub fn has_apps(app: &AppHandle) -> bool {
    of(app).has_apps()
}
pub fn is_out(app: &AppHandle) -> bool {
    of(app).state().shown
}
/// The next app of the stack, or nothing with a single one.
pub fn step(app: &AppHandle) -> AppResult<()> {
    if of(app).state().items.len() < 2 {
        // Only one: at least it is really there.
        desktop_changed(app);
        return Ok(());
    }
    next(app)
}

/// The pointer reached the screen edge: the card comes, but never goes this way. Coming by with the pointer is no wish
/// to type somewhere else; a push or a click there is.
pub fn edge_touched(app: &AppHandle) -> AppResult<()> {
    let over = of(app);
    let slot = {
        let s = over.state();
        if s.shown {
            return Ok(());
        }
        s.current.or_else(|| s.items.last().map(|i| i.slot))
    };
    slot.map_or(Ok(()), |slot| bring_in(app, slot, app.state::<Slide>().prefs().edge_calls != slide::Calls::Touch))
}

/// Brings the following app of the stack; with a single one there is nothing to change.
fn next(app: &AppHandle) -> AppResult<()> {
    let next = {
        let over = of(app);
        let s = over.state();
        let at = s.items.iter().position(|i| Some(i.slot) == s.current).unwrap_or(0);
        s.items.get((at + 1) % s.items.len().max(1)).map(|i| i.slot)
    };
    bring_in(app, next.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Slide Over로 연 앱이 없습니다."))?, true)
}

pub fn toggle(app: &AppHandle) -> AppResult<Value> {
    let over = of(app);
    let (shown, current) = {
        let s = over.state();
        (s.shown, s.current.or_else(|| s.items.last().map(|i| i.slot)))
    };
    if shown {
        push_out(app)?;
    } else {
        let Some(slot) = current else {
            // Nothing to call yet: offer the apps, each with its button to float it.
            slide::show(app, Some("dock"), true)?;
            return Ok(over.view());
        };
        bring_in(app, slot, true)?;
    }
    Ok(over.view())
}

fn on(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::Window), allowed_when_paused: false, ..spec }
}
fn hot(name: &'static str) -> CommandSpec {
    CommandSpec { sources: UI_AND_HOTKEY, ..on(write(name)) }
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
    let h = handle.clone();
    r.register(on(read("over.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(hot("over.attach"), move |_, args| {
        let id = parse_args::<Target>(args)?.id;
        let windows = h.state::<WindowService>();
        let mut w = windows.resolve(id.as_deref())?;
        if w.fullscreen {
            w = leave_full(&h, &w)?;
        }
        if slide::is_visible(&h) {
            slide::hide(&h)?;
        }
        attach(&h, &w, true)?;
        Ok(of(&h).view())
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(write("over.open_app")) }, move |ctx, args| {
        let id = parse_args::<AppId>(args)?.id;
        // The person asked for it and still waits. After a while, or when a task did this, they may be typing elsewhere.
        let (asked, start) = (ctx.source != Source::Workflow, Instant::now());
        let keyboard = || asked && start.elapsed() < Duration::from_millis(1800);
        let over = of(&h);
        let os = &over.app.platform;
        let find = || os.windows_of(&id).map(|l| l.into_iter().find(|w| !w.fullscreen));
        if slide::is_visible(&h) {
            slide::hide(&h)?;
        }
        let known = over.state().items.iter().find(|i| i.app_id == id).map(|i| i.slot);
        if let Some(slot) = known {
            match bring_in(&h, slot, keyboard()) {
                // Its window was closed in the meantime; the app may have another one.
                Err(e) if lost(&e) => {}
                r => return r.map(|()| over.view()),
            }
        }
        let mut w = find()?;
        if w.is_none() {
            // It is there, but in full screen.
            if let Some(full) = os.windows_of(&id)?.into_iter().find(|w| w.fullscreen) {
                w = Some(leave_full(&h, &full)?);
            }
        }
        if w.is_none() {
            os.open_behind(&id)?;
            let until = Instant::now() + Duration::from_secs(8);
            while w.is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(120));
                w = find()?;
            }
        }
        let w = w.ok_or_else(|| AppError::new(ErrorCode::NotFound, "이 앱의 창을 찾지 못했습니다."))?;
        attach(&h, &w, keyboard())?;
        Ok(over.view())
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: &str, title: &str, fullscreen: bool) -> WindowInfo {
        WindowInfo {
            id: id.into(),
            app_id: "app".into(),
            app_name: "App".into(),
            title: Some(title.into()),
            bounds: Rect::new(0.0, 0.0, 600.0, 400.0),
            display_id: None,
            minimized: false,
            focused: false,
            movable: true,
            resizable: true,
            fullscreen,
        }
    }

    #[test]
    fn only_the_window_that_was_in_full_screen_is_taken() {
        let was = window("1", "Letter", true);
        let id = |now: &[WindowInfo], others: &[String]| after_full(now, &was, others).map(|w| w.id.clone());
        // The same one, as soon as it is out; another document of the app is never a stand-in.
        assert_eq!(id(&[window("2", "Letter", false), window("1", "Letter", false)], &[]).as_deref(), Some("1"));
        assert_eq!(id(&[window("2", "Letter", false), window("1", "Letter", true)], &[]), None);
        assert_eq!(id(&[window("2", "Bill", false)], &[]), None);
        // A new one in its place, when there is no doubt.
        assert_eq!(id(&[window("2", "Bill", false), window("3", "Letter", false)], &[]).as_deref(), Some("3"));
        assert_eq!(id(&[window("3", "Letter", false)], &["3".into()]), None);
        assert_eq!(id(&[window("3", "Letter", false), window("4", "Letter", false)], &[]), None);
    }
}
