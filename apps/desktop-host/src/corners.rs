use crate::app::App;
use crate::commands::{read, run_quietly, write, NoArgs};
use crate::native::actions::{self, View};
use crate::native::keys_media::Key;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

const KEY: &str = "corners";

/// What a corner can do. Written as one word, or as `app:`, `workflow:` and `project:` with what is meant behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plain {
    None,
    Shot,
    ShotFull,
    Mute,
    Mic,
    Louder,
    Softer,
    Play,
    Next,
    Windows,
    AppWindows,
    Desktop,
    Spotlight,
    Lock,
    Display,
    Sleep,
    Dark,
    Awake,
    Brighter,
    Darker,
    Panel,
    Palette,
    Drop,
    Dial,
    Over,
    OverAdd,
    Left,
    Right,
    Full,
    Center,
    Back,
    Memo,
    #[serde(rename = "timer_5")]
    Timer5,
    #[serde(rename = "timer_10")]
    Timer10,
    #[serde(rename = "timer_25")]
    Timer25,
}
/// What a corner of the trackpad or a slice of the ring does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Action {
    Plain(Plain),
    App(String),
    Workflow(String),
    Project(String),
}
impl Action {
    pub(crate) fn capture_mode(&self) -> Option<&'static str> {
        match self {
            Self::Plain(Plain::Shot) => Some("area"),
            Self::Plain(Plain::ShotFull) => Some("screen"),
            _ => None,
        }
    }
}
impl TryFrom<String> for Action {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        let with = |id: &str, make: fn(String) -> Self| {
            let fine = !id.is_empty() && id.len() <= 200 && !id.chars().any(char::is_control);
            fine.then(|| make(id.to_owned())).ok_or("사용할 수 없는 동작입니다.")
        };
        match s.split_once(':') {
            Some(("app", id)) => with(id, Self::App),
            Some(("workflow", id)) => with(id, Self::Workflow),
            Some(("project", id)) => with(id, Self::Project),
            Some(_) => Err("사용할 수 없는 동작입니다."),
            None => serde_json::from_value(json!(s)).map(Self::Plain).map_err(|_| "사용할 수 없는 동작입니다."),
        }
    }
}
impl From<Action> for String {
    fn from(a: Action) -> Self {
        match a {
            Action::Plain(p) => json!(p).as_str().unwrap_or("none").to_owned(),
            Action::App(id) => format!("app:{id}"),
            Action::Workflow(id) => format!("workflow:{id}"),
            Action::Project(id) => format!("project:{id}"),
        }
    }
}
pub const NONE: Action = Action::Plain(Plain::None);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Prefs {
    /// Two taps.
    on: bool,
    tl: Action,
    tr: Action,
    bl: Action,
    br: Action,
    /// A finger that rests, each corner in the order above.
    rest: bool,
    rests: [Action; 4],
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            on: false,
            tl: Action::Plain(Plain::Shot),
            tr: Action::Plain(Plain::Mute),
            bl: NONE,
            br: NONE,
            rest: false,
            rests: [NONE; 4],
        }
    }
}

fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
impl Prefs {
    fn taps(&self) -> [&Action; 4] {
        [&self.tl, &self.tr, &self.bl, &self.br]
    }
    fn is_idle(&self) -> bool {
        (!self.on || self.taps().iter().all(|a| **a == NONE)) && (!self.rest || self.rests.iter().all(|a| *a == NONE))
    }
}
/// Which corners do something after two taps, and which when a finger rests there.
pub fn enabled(app: &App) -> ([bool; 4], [bool; 4]) {
    let p = load(app);
    (p.taps().map(|a| p.on && *a != NONE), p.rests.each_ref().map(|a| p.rest && *a != NONE))
}

/// Set when a new memo was asked for; the page takes it as soon as it is there.
static MEMO: AtomicBool = AtomicBool::new(false);

pub fn run(h: &AppHandle, id: &Action) -> AppResult<()> {
    use Plain::*;
    // Every press is a request of its own: the same number twice would only get the first answer again.
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let call = |name, args| run_quietly(h, &format!("corner-{}", NEXT.fetch_add(1, Ordering::Relaxed)), name, args);
    let sign = |icon: &'static str, number| crate::media_keys::sign(h, icon, number);
    let choice = id;
    let id = match id {
        Action::Plain(p) => p,
        // Apps, windows and projects are seen; a workflow may do something out of sight.
        Action::App(id) => return call("apps.launch", json!({ "id": id })).map(drop),
        Action::Workflow(id) => {
            call("workflow.run", json!({ "id": id }))?;
            sign("ring", Option::None);
            return Ok(());
        }
        Action::Project(id) => {
            let plan = call("projects.plan", json!({ "id": id }))?;
            let ready = |s: &&Value| matches!(s["state"].as_str(), Some("ready" | "open"));
            let chosen: Vec<&Value> =
                plan["steps"].as_array().into_iter().flatten().filter(ready).map(|s| &s["index"]).collect();
            return call("projects.restore", json!({ "id": id, "chosen": chosen, "windows": true })).map(drop);
        }
    };
    let snap = |preset| call("window.snap", json!({ "id": null, "preset": preset })).map(drop);
    let timer = |minutes: u32| {
        call("timer.start", json!({ "plan": { "kind": "countdown", "seconds": minutes * 60 } }))?;
        sign("timer", Some(minutes));
        Ok(())
    };
    let key = |key| crate::media_keys::press_once(h, key);
    match id {
        None => Ok(()),
        Shot | ShotFull => call("shot.start", json!({ "mode": choice.capture_mode() })).map(drop),
        Mute => key(Key::Mute),
        Louder => key(Key::VolumeUp),
        Softer => key(Key::VolumeDown),
        Brighter => key(Key::BrightnessUp),
        Darker => key(Key::BrightnessDown),
        Mic => {
            let app = h.state::<Arc<App>>();
            let silent = actions::mic(
                |k| Ok(app.store().setting(k)?.and_then(|v| v.parse().ok())),
                |k, v| app.store().set_setting(k, &v.map(|n| n.to_string()).unwrap_or_default()),
            )?;
            sign(if silent { "mic_off" } else { "mic" }, Option::None);
            Ok(())
        }
        Play | Next => {
            let connected = h.state::<Arc<crate::ambient_commands::Ambient>>().prefs().connected;
            if connected.is_empty() {
                actions::media(*id == Next)?;
            } else {
                let status = call("media.status", json!({}))?;
                let runs = |p: &&_| {
                    let all = status["players"].as_array();
                    all.is_some_and(|list| list.iter().any(|v| v["id"] == json!(p) && v["running"] == true))
                };
                let player = connected
                    .iter()
                    .find(|p| json!(p) == status["player"])
                    .or_else(|| connected.iter().find(runs))
                    .or(connected.first());
                let action = if *id == Next { "next" } else { "play_pause" };
                call("media.control", json!({ "player": player, "action": action }))?;
            }
            sign(if *id == Next { "next" } else { "play" }, Option::None);
            Ok(())
        }
        Windows => actions::expose(View::All),
        AppWindows => actions::expose(View::Front),
        Desktop => actions::expose(View::Desktop),
        Spotlight => actions::spotlight(),
        Lock => actions::lock(),
        Display => actions::display(),
        Sleep => actions::sleep(),
        Dark => actions::dark().map(drop),
        Awake => {
            let on = !actions::is_awake();
            actions::keep_awake(on)?;
            sign(if on { "awake" } else { "awake_off" }, Option::None);
            Ok(())
        }
        Panel => call("slide.toggle", json!({ "page": "windows" })).map(drop),
        Palette => call("palette.toggle", json!({})).map(drop),
        Drop => call("drop.toggle", json!({})).map(drop),
        Dial => call("quick.toggle", json!({"page":"dial"})).map(drop),
        Over => call("over.toggle", json!({})).map(drop),
        OverAdd => call("over.attach", json!({ "id": null })).map(drop),
        Left => snap("left_half"),
        Right => snap("right_half"),
        Full => snap("maximize"),
        Center => snap("center"),
        Back => call("window.restore", json!({ "id": null })).map(drop),
        Memo => {
            let app = h.state::<Arc<App>>();
            if !app.is_enabled(ModuleId::Focus) {
                return Err(AppError::unsupported("설정에서 ‘오늘과 타이머’를 켜면 메모를 쓸 수 있습니다."));
            }
            MEMO.store(true, Ordering::SeqCst);
            crate::slide::show(h, Some("today"), true)?;
            app.bus.publish("today.wish", Option::None, Value::Null);
            Ok(())
        }
        Timer5 => timer(5),
        Timer10 => timer(10),
        Timer25 => timer(25),
    }
}

/// A corner was tapped twice, or a finger rested on it.
pub fn hit(h: &AppHandle, index: usize, rested: bool) -> AppResult<()> {
    let app = h.state::<Arc<App>>();
    if app.is_paused() || !app.is_enabled(ModuleId::Window) {
        return Ok(());
    }
    let p = load(&app);
    let id = if rested { p.rests.get(index) } else { p.taps().get(index).copied() };
    let Some(id) = id.filter(|id| **id != NONE && if rested { p.rest } else { p.on }) else { return Ok(()) };
    run(h, id)?;
    app.bus.publish("corners.ran", None, json!({ "corner": index, "rested": rested }));
    Ok(())
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Window), ..s };
    let h = handle.clone();
    r.register(on(read("corners.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(load(&h.state::<Arc<App>>())))
    });
    let h = handle.clone();
    r.register(on(write("corners.set")), move |_, args| {
        let p: Prefs = parse_args(args)?;
        let app = h.state::<Arc<App>>();
        let before = load(&app);
        let put = |p: &Prefs| {
            let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
            app.store().set_setting(KEY, &text)
        };
        put(&p)?;
        if let Err(e) = crate::gestures::refresh(&h) {
            // Without the right it is kept and begins when that is given. Stopping corners always works.
            if e.code == ErrorCode::PermissionDenied || p.is_idle() {
                return Ok(json!(p));
            }
            put(&before)?;
            let _ = crate::gestures::refresh(&h);
            return Err(e);
        }
        Ok(json!(p))
    });
    let h = handle.clone();
    r.register(on(write("corners.try")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Try {
            id: Action,
        }
        run(&h, &parse_args::<Try>(args)?.id)?;
        Ok(json!(null))
    });
    r.register(read("today.wish"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "memo": MEMO.swap(false, Ordering::SeqCst) }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_capture_uses_the_hotkey_modes() {
        for (slice, mode) in [("shot", "area"), ("shot_full", "screen")] {
            let action = Action::try_from(slice.to_owned()).unwrap();
            assert_eq!(action.capture_mode(), Some(mode));
        }
        assert!(Action::Plain(Plain::Mute).capture_mode().is_none());
    }
    #[test]
    fn what_was_chosen_before_still_counts() {
        let old = r#"{"on":true,"tl":"shot","tr":"mute","bl":"app_windows","br":"none"}"#;
        let p: Prefs = serde_json::from_str(old).unwrap();
        assert_eq!((p.on, p.rest, &p.bl), (true, false, &Action::Plain(Plain::AppWindows)));
        assert_eq!(p.rests, [NONE; 4]);
        assert!(!p.is_idle() && Prefs::default().is_idle());
    }
    #[test]
    fn a_choice_is_one_word_or_names_what_it_opens() {
        for text in ["timer_25", "over_add", "app:com.apple.Safari", "workflow:w-1", "project:a:b"] {
            let a: Action = serde_json::from_value(json!(text)).unwrap();
            assert_eq!(json!(a), json!(text));
        }
        for bad in ["", "app:", "file:/etc/passwd", "rm", "app:a\nb"] {
            assert!(serde_json::from_value::<Action>(json!(bad)).is_err(), "{bad}");
        }
    }
    #[test]
    fn the_page_offers_all_of_them_and_nothing_else() {
        let page = include_str!("../../desktop-ui/src/look/corners.ts");
        let offered: Vec<&str> = page.lines().filter_map(|l| l.trim().strip_prefix("[\"")?.split('"').next()).collect();
        assert_eq!(offered.len(), 34);
        for id in offered {
            assert!(serde_json::from_value::<Plain>(json!(id)).is_ok(), "{id}");
        }
    }
}
