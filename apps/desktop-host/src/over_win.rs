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
    native::slide(&i.window, area, p.edge, p.width, false, reduce(app))?;
    o.state().shown = false;
    o.announce();
    Ok(())
}

fn push_out(app: &AppHandle) -> AppResult<()> {
    let o = of(app);
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    park(app, &o)
}
fn bring_in(app: &AppHandle, slot: u32) -> AppResult<()> {
    let o = of(app);
    let _lock = o.moving.lock().unwrap_or_else(PoisonError::into_inner);
    let i = o.item(slot)?;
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
    let actual = native::slide(&i.window, d.work_area, p.edge, width, true, same || reduce(app))?;
    {
        let mut s = o.state();
        s.current = Some(slot);
        s.shown = true;
    }
    o.announce();
    service.note_place(slot, actual)
}
fn attach(app: &AppHandle, w: &WindowInfo) -> AppResult<()> {
    let o = of(app);
    if w.fullscreen {
        o.app.platform.set_full_screen(&w.id, false)?;
    }
    let known = o.state().items.iter().find(|i| i.window == w.id).map(|i| i.slot);
    if let Some(slot) = known {
        return bring_in(app, slot);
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
    if let Err(e) = bring_in(app, slot) {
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
    o.item(slot)?;
    app.state::<WindowService>().release_slot(slot)?;
    {
        let mut s = o.state();
        s.items.retain(|i| i.slot != slot);
        if s.current == Some(slot) {
            s.current = s.items.last().map(|i| i.slot);
            s.shown = false;
        }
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
    if of(app).state().shown {
        return Ok(());
    }
    toggle(app).map(drop)
}

/// Brings the following app of the stack; with a single one there is nothing to change.
fn next(app: &AppHandle) -> AppResult<()> {
    let next = {
        let over = of(app);
        let s = over.state();
        let at = s.items.iter().position(|i| Some(i.slot) == s.current).unwrap_or(0);
        s.items.get((at + 1) % s.items.len().max(1)).map(|i| i.slot)
    };
    bring_in(app, next.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Slide Over로 연 앱이 없습니다."))?)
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
        bring_in(app, slot)?;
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
                bring_in(&h, slot)?;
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
        bring_in(&h, slot)?;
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
