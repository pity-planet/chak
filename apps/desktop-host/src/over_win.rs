//! Slide Over on Windows: the real window of an app glides in from the side, stays on top and glides away again. There is
//! no picture of it as on the Mac, since Windows lets a window stay above all others and wait beyond the screen.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use crate::slide::{self, Slide};
use ol_core::window::{Edge, WindowInfo};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_platform_windows::over as native;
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
    app_id: String,
    name: String,
}

#[derive(Default)]
struct State {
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
        Self { app: app.clone(), state: Mutex::default(), moving: Mutex::default() }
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
    let mut area = slide::display_in_use(app)?.work_area;
    for d in o.app.platform.list_displays()? {
        let right = (area.x + area.w).max(d.frame.x + d.frame.w);
        area.x = area.x.min(d.frame.x);
        area.w = right - area.x;
    }
    let service = app.state::<WindowService>();
    let mut dest = o.app.platform.window(&i.window)?.bounds;
    dest.x = if p.edge == Edge::Left { area.x - dest.w - 24. } else { area.x + area.w + 24. };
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
    let gone = native::slide(&i.window, area, p.edge, p.width, false, reduce(app));
    let rest = native::rest(&i.window);
    o.announce();
    gone?;
    rest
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
    let d = slide::display_in_use(app)?;
    let width = p.width * d.scale;
    let service = app.state::<WindowService>();
    service.note_place(slot, native::target(d.work_area, p.edge, width))?;
    let actual = native::slide(&i.window, d.work_area, p.edge, width, true, same || reduce(app))
        .inspect_err(|_| o.state().wanted = false)?;
    {
        let mut s = o.state();
        s.current = Some(slot);
        s.shown = true;
    }
    o.announce();
    service.note_place(slot, actual)?;
    if keyboard && !in_front(&o, &i.window) {
        // The card is there all the same when Windows keeps the keyboard where it is.
        let _ = o.app.platform.activate_window(&i.window);
    }
    Ok(())
}
fn attach(app: &AppHandle, w: &WindowInfo) -> AppResult<()> {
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
    o.state().items.push(Item { slot, window: w.id.clone(), app_id: w.app_id.clone(), name: w.app_name.clone() });
    if let Err(e) = bring_in(app, slot, true) {
        remove(app, slot)?;
        return Err(e);
    }
    slide::refresh_edges(app)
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
    app.state::<WindowService>().release_slot(slot)?;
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
            let to = ol_core::window::Rect { x, ..w.bounds };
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
        (None, Some(_)) if app.state::<Slide>().prefs().over_leaves => {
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
        attach(&h, &w)?;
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
            if let Some(slot) = known {
                bring_in(&h, slot, true)?;
                return Ok(over.view());
            }
            let mut w = find()?;
            if w.is_none() {
                os.launch_app(&id)?;
                let until = Instant::now() + Duration::from_secs(8);
                while w.is_none() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(120));
                    w = find()?;
                }
            }
            let w = w.ok_or_else(|| AppError::new(ErrorCode::NotFound, "이 앱의 창을 찾지 못했습니다."))?;
            attach(&h, &w)?;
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
