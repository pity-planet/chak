//! The ring under the pointer: the right button held for a moment. Over a file it has what can be done with files, over
//! chosen text what can be done with that, anywhere else eight things the person picked. Moved to a slice and let go,
//! or let go first and pressed there.

use crate::app::App;
use crate::commands::{read, run_quietly, write, NoArgs, UI_AND_HOTKEY};
use crate::corners::{self, Action};
use crate::native::hold::{self, Held};
use crate::slide;
use ol_core::platform::Selected;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

const KEY: &str = "ring";
const SLICES: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Prefs {
    on: bool,
    /// Clockwise from the top.
    items: [Action; SLICES],
}
impl Default for Prefs {
    fn default() -> Self {
        let named = ["shot", "right", "dial", "over_add", "palette", "memo", "play", "left"];
        Self { on: true, items: named.map(|n| Action::try_from(n.to_owned()).unwrap_or(corners::NONE)) }
    }
}
fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// What the open ring is about.
#[derive(Default)]
struct Now {
    about: Selected,
    /// Where the button went down, and the middle of the ring.
    at: (f64, f64),
    middle: (f64, f64),
    /// How many of the places above are one point of the page.
    scale: f64,
}
static NOW: Mutex<Option<Now>> = Mutex::new(None);
fn now() -> std::sync::MutexGuard<'static, Option<Now>> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What can be done with files and with text, as the page names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Deed {
    Airdrop,
    #[cfg(windows)]
    Share,
    /// To another computer of the user.
    Send,
    Convert,
    Zip,
    Keep,
    Store,
    Paths,
    Names,
    Copy,
    Plain,
    Note,
    Count,
    /// The menu the app itself has there.
    Menu,
}

/// Shows the ring for a place of the screen.
fn open(app: &AppHandle, x: f64, y: f64) -> AppResult<()> {
    show(app, hold::under(x, y), x, y)
}
fn pointer(app: &AppHandle) -> AppResult<(f64, f64)> {
    let displays = app.state::<Arc<App>>().platform.list_displays()?;
    slide::pointer_at(app, &displays)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "포인터의 위치를 찾지 못했습니다."))
}
fn show(app: &AppHandle, about: Selected, x: f64, y: f64) -> AppResult<()> {
    let (middle, scale) = slide::set_pointer(app, x, y)?;
    *now() = Some(Now { about, at: (x, y), middle, scale });
    // The one that is up may be about something else.
    app.state::<Arc<App>>().bus.publish("ring.opened", None, view(app));
    slide::show(app, Some("ring"), true)
}
fn view(app: &AppHandle) -> Value {
    let state = app.state::<Arc<App>>();
    let now = now();
    let about = match now.as_ref().map(|n| &n.about) {
        Some(Selected::Files(f)) => json!({
            "kind": "files", "count": f.len(), "folder": cfg!(windows) && f.iter().any(|p| p.is_dir()),
            "name": f.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy()),
        }),
        Some(Selected::Text(t)) => json!({ "kind": "text", "count": t.chars().count(), "name": null }),
        _ => json!({ "kind": "none", "count": 0, "name": null }),
    };
    let on = |m| state.is_enabled(m);
    json!({
        "prefs": load(&state), "about": about,
        "peers": if on(ModuleId::Share) { app.state::<Arc<crate::share::Shares>>().linked() } else { Vec::new() },
        "off": { "file": !on(ModuleId::File), "atlas": !on(ModuleId::Atlas), "focus": !on(ModuleId::Focus) },
    })
}

fn heard(app: &AppHandle, h: Held) {
    let state = app.state::<Arc<App>>();
    match h {
        Held::Open(x, y) => {
            if state.platform.is_locked() {
                return;
            }
            if let Err(e) = open(app, x, y) {
                eprintln!("ring failed: {}: {}", e.code.as_str(), e.message);
            }
        }
        Held::Moved(x, y) | Held::Up(x, y) => {
            let Some((m, k)) = now().as_ref().map(|n| (n.middle, n.scale)) else { return };
            let up = matches!(h, Held::Up(..));
            state.bus.publish("ring.aim", None, json!({ "x": (x - m.0) / k, "y": (y - m.1) / k, "up": up }));
        }
    }
}

/// Listens to the right button as long as the function and its module are on.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<Arc<App>>();
    let on = state.is_enabled(ModuleId::System) && !state.is_paused() && load(&state).on;
    #[cfg(feature = "selftest")]
    let on = on && !crate::selftest::hands_off();
    if on == hold::is_on() {
        return;
    }
    if !on {
        return hold::stop();
    }
    let h = app.clone();
    // In their order, and never on the thread the button waits for.
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || told.into_iter().for_each(|e| heard(&h, e)));
    if let Err(e) = hold::start(Arc::new(move |e| {
        let _ = tell.send(e);
    })) {
        // It begins when the right is given; the page about rights says that it is missing.
        eprintln!("ring not started: {}", e.code.as_str());
    }
}

#[cfg(windows)]
pub fn give(app: &AppHandle, at: &str) -> AppResult<()> {
    act(app, Deed::Airdrop, Some(at))
}

fn act(app: &AppHandle, deed: Deed, to: Option<&str>) -> AppResult<()> {
    let Some(Now { about, at, .. }) = now().take() else {
        return Err(AppError::new(ErrorCode::NotFound, "링이 닫혔습니다. 다시 길게 누르세요."));
    };
    #[cfg(windows)]
    if deed == Deed::Airdrop {
        if let (Selected::Files(files), true) = (about, slide::shows(app, "ring")) {
            return crate::airdrop::give(app, to.unwrap_or_default(), &files);
        }
        return Err(AppError::invalid("보낼 파일을 선택하세요."));
    }
    let _ = slide::hide(app);
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let call =
        |name, args| run_quietly(app, &format!("ring-{}", NEXT.fetch_add(1, Ordering::Relaxed)), name, args).map(drop);
    let done = |icon: &'static str, n: usize| crate::media_keys::sign(app, icon, u32::try_from(n).ok());
    let wrong = || AppError::new(ErrorCode::Conflict, "이 항목에는 쓸 수 없습니다.");
    match (deed, about) {
        (Deed::Menu, _) => {
            // The ring has to be out of the way first.
            std::thread::sleep(std::time::Duration::from_millis(260));
            hold::click(at.0, at.1)
        }
        #[cfg(windows)]
        (Deed::Share, Selected::Files(f)) => hold::airdrop(&f),
        #[cfg(not(windows))]
        (Deed::Airdrop, Selected::Files(f)) => hold::airdrop(&f),
        #[cfg(target_os = "macos")]
        (Deed::Send, Selected::Files(_)) if to.is_none() => call("surface.show", json!({"page":"share"})),
        (Deed::Send, Selected::Files(f)) => app.state::<Arc<crate::share::Shares>>().send(to.unwrap_or_default(), &f),
        (Deed::Convert | Deed::Zip, Selected::Files(f)) => {
            crate::file_commands::hold(app, &f);
            if deed == Deed::Zip {
                call("files.enqueue", json!({ "action": { "action": "zip" } }))?;
            }
            // The other ring comes out where this one goes.
            slide::show(app, Some("drop"), true)
        }
        (Deed::Keep, Selected::Files(f)) => {
            crate::bar::hold_files(app, &f);
            done("ok", f.len());
            Ok(())
        }
        (Deed::Store, Selected::Files(f)) => {
            app.state::<Arc<crate::atlas::Atlas>>().add(&f)?;
            done("ok", f.len());
            Ok(())
        }
        (Deed::Paths | Deed::Names, Selected::Files(f)) => {
            let line = |p: &std::path::PathBuf| match deed {
                Deed::Paths => p.to_string_lossy().into_owned(),
                _ => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            };
            crate::system_commands::copy(f.iter().map(line).collect::<Vec<_>>().join("\n"))?;
            done("ok", f.len());
            Ok(())
        }
        (Deed::Copy | Deed::Plain, Selected::Text(t)) => {
            let t = if deed == Deed::Plain { t.split_whitespace().collect::<Vec<_>>().join(" ") } else { t };
            crate::system_commands::copy(t)?;
            crate::media_keys::sign(app, "ok", None);
            Ok(())
        }
        (Deed::Note, Selected::Text(t)) => {
            call("items.put", json!({ "kind": "note", "id": null, "body": { "text": t } }))?;
            crate::media_keys::sign(app, "notes", None);
            Ok(())
        }
        (Deed::Count, Selected::Text(t)) => {
            done("letter", t.chars().count());
            Ok(())
        }
        _ => Err(wrong()),
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::System), ..s };
    let h = handle.clone();
    r.register(on(read("ring.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view(&h))
    });
    let h = handle.clone();
    r.register(on(write("ring.set")), move |_, args| {
        let p: Prefs = parse_args(args)?;
        let state = h.state::<Arc<App>>();
        let text = serde_json::to_string(&p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        state.store().set_setting(KEY, &text)?;
        refresh(&h);
        Ok(view(&h))
    });
    // With the keyboard, at the pointer; once more closes it.
    let h = handle.clone();
    r.register(on(CommandSpec { sources: UI_AND_HOTKEY, ..write("ring.open") }), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if now().take().is_some() && slide::shows(&h, "ring") {
            slide::hide(&h)?;
            return Ok(Value::Null);
        }
        let (x, y) = pointer(&h)?;
        open(&h, x, y)?;
        Ok(Value::Null)
    });
    // One key for whatever is at hand: with something chosen what can be done with it, with nothing chosen the search.
    let h = handle.clone();
    r.register(on(CommandSpec { sources: UI_AND_HOTKEY, ..write("ring.help") }), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if now().take().is_some() && slide::shows(&h, "ring") {
            slide::hide(&h)?;
            return Ok(Value::Null);
        }
        // Without the right to look there is still the search.
        match h.state::<Arc<App>>().platform.selection().unwrap_or_default() {
            Selected::Nothing => {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                let id = format!("help-{}", NEXT.fetch_add(1, Ordering::Relaxed));
                run_quietly(&h, &id, "palette.toggle", json!({})).map(|_| Value::Null)
            }
            about => {
                let (x, y) = pointer(&h)?;
                show(&h, about, x, y).map(|()| Value::Null)
            }
        }
    });
    let h = handle.clone();
    r.register(on(write("ring.run")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// A slice the person picked, by what it does.
            slice: Option<Action>,
            deed: Option<Deed>,
            /// Which computer, where that has to be said.
            to: Option<String>,
        }
        let h = h.clone();
        match parse_args(args)? {
            Args { slice: Some(a), deed: None, to: None } => {
                now().take();
                if a.capture_mode().is_none() {
                    slide::hide(&h)?;
                }
                corners::run(&h, &a)?;
            }
            Args { slice: None, deed: Some(d), to } => act(&h, d, to.as_deref())?,
            _ => return Err(AppError::invalid("한 가지만 고를 수 있습니다.")),
        }
        Ok(Value::Null)
    });
}

/// For the tests: as if the button had been held there.
#[cfg(feature = "selftest")]
pub fn pretend(app: &AppHandle, about: Selected, x: f64, y: f64) -> AppResult<()> {
    show(app, about, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_ring_is_full_from_the_start_and_keeps_what_was_picked() {
        let p = Prefs::default();
        assert!(p.on && p.items.iter().all(|a| *a != corners::NONE));
        let mut own = p.clone();
        own.items[2] = Action::App("com.apple.Safari".into());
        assert_eq!(serde_json::from_str::<Prefs>(&serde_json::to_string(&own).unwrap()).unwrap(), own);
        assert!(serde_json::from_str::<Prefs>(r#"{"items":["shot"]}"#).is_err());
    }
    #[test]
    fn the_page_offers_exactly_these_deeds() {
        let page = include_str!("../../desktop-ui/src/Under.svelte");
        let offered: Vec<&str> =
            page.lines().filter_map(|l| l.trim().strip_prefix("{ id: \"")?.split('"').next()).collect();
        assert_eq!(offered.len(), 13);
        for id in offered {
            assert!(serde_json::from_value::<Deed>(json!(id)).is_ok(), "{id}");
        }
    }
}
