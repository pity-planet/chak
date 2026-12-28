//! The taskbar of Windows: at which side it is, and whether it hides. Its settings belong to the system, and what is shown
//! is what the taskbar says about itself. Two things are kept here, because Windows can do them at the bottom alone:
//! whether this app hides it, and whether it is thin.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, ErrorCode, Router};
use ol_platform_windows::taskbar::{self, Bar};
use ol_platform_windows::veil;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const EDGES: [&str; 4] = ["left", "top", "right", "bottom"];

const KEY: &str = "taskbar_hides";
const THIN: &str = "taskbar_thin";
const BOTTOM: u32 = 3;

fn wants(app: &App) -> bool {
    is_on(app, KEY)
}
fn is_on(app: &App, key: &str) -> bool {
    app.store().setting(key).ok().flatten().as_deref() == Some("1")
}
fn view(app: &App, b: Bar) -> Value {
    let hides = if b.edge == BOTTOM { b.hides } else { wants(app) };
    json!({ "edge": EDGES.get(b.edge as usize), "hides": hides, "moves": b.moves, "thin": is_on(app, THIN) })
}
/// A demo leaves the person's taskbar alone, unless a test asks for it.
fn may(app: &App) -> bool {
    !app.demo || cfg!(feature = "selftest") && std::env::var_os("OL_TEST_TASKBAR").is_some()
}
/// Hides it, or gives it back: at the start, after a change and when everything is paused.
pub fn refresh(app: &App) {
    if !may(app) {
        return;
    }
    let want = veil::Want {
        hides: wants(app),
        thin: is_on(app, THIN),
        still: app.store().setting("motion").ok().flatten().as_deref() == Some("reduced"),
    };
    if (want.hides || want.thin) && !app.is_paused() && taskbar::get().edge != BOTTOM {
        veil::start(want);
    } else {
        veil::stop();
        // One that a run which ended badly left clear.
        veil::give_back();
    }
}
fn hide(app: &App, on: bool) -> AppResult<Bar> {
    let now = taskbar::get();
    let now = if now.edge == BOTTOM { taskbar::hide(on)? } else { now };
    app.store().set_setting(KEY, if on && now.edge != BOTTOM { "1" } else { "0" })?;
    refresh(app);
    Ok(now)
}
fn go_to(app: &App, edge: u32) -> AppResult<Bar> {
    let now = taskbar::get();
    if now.edge == edge {
        return Ok(now);
    }
    let hid = if now.edge == BOTTOM { now.hides } else { wants(app) };
    // Where it goes to it has to be seen, and the room to be counted anew.
    veil::stop();
    let moved = taskbar::go_to(edge);
    if moved.is_err() {
        refresh(app);
    }
    // Windows forgets this on the way. Who had it hidden wants it so at the other side as well.
    let now = moved?;
    hide(app, hid || now.hides).map(|_| now)
}
pub fn register(r: &mut Router, app: &Arc<App>) {
    let a = app.clone();
    r.register(read("taskbar.get"), move |_, args| parse_args::<NoArgs>(args).map(|_| view(&a, taskbar::get())));
    let a = app.clone();
    r.register(write("taskbar.set"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            edge: Option<String>,
            hides: Option<bool>,
            thin: Option<bool>,
        }
        let Args { edge, hides, thin } = parse_args(args)?;
        if !may(&a) {
            return Err(AppError::new(ErrorCode::Conflict, "데모 모드에서는 시스템 설정을 바꿀 수 없습니다."));
        }
        let mut now = taskbar::get();
        if let Some(edge) = edge {
            let at = EDGES.iter().position(|e| *e == edge).ok_or_else(|| AppError::invalid("없는 위치입니다."))?;
            now = go_to(&a, at as u32)?;
        }
        if let Some(on) = hides {
            now = hide(&a, on)?;
        }
        if let Some(on) = thin {
            a.store().set_setting(THIN, if on { "1" } else { "0" })?;
            refresh(&a);
        }
        Ok(view(&a, now))
    });
}
