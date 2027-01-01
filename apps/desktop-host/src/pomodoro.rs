use crate::{
    alarm,
    app::App,
    commands::{write, UI_AND_HOTKEY},
    focus,
};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ModuleId, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

const KEY: &str = "pomodoro_cycle";

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Settings {
    work: u32,
    short: u32,
    long: u32,
    repeat: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { work: 25, short: 5, long: 15, repeat: false }
    }
}
impl Settings {
    fn valid(&self) -> bool {
        [self.work, self.short, self.long].into_iter().all(|n| (1..=180).contains(&n))
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Cycle {
    settings: Settings,
    completed: u32,
    day: i64,
    resting: bool,
    #[serde(default)]
    long_rest: bool,
    until: Option<i64>,
    paused: Option<i64>,
}

impl Cycle {
    fn minutes(&self) -> u32 {
        if !self.resting {
            self.settings.work
        } else if self.long_rest {
            self.settings.long
        } else {
            self.settings.short
        }
    }
    fn left(&self, now: i64) -> i64 {
        self.until
            .map(|t| t.saturating_sub(now).max(0))
            .or(self.paused)
            .unwrap_or_else(|| i64::from(self.minutes()) * 60)
    }
    fn advance(&mut self, now: i64, offset: i64) -> Option<bool> {
        let day = now.saturating_add(offset * 60).div_euclid(86400);
        let due = self.until.filter(|at| *at <= now);
        if let Some(at) = due {
            self.until = None;
            if self.resting {
                self.resting = false;
            } else {
                let workday = at.saturating_add(offset * 60).div_euclid(86400);
                self.completed = if self.day == workday { self.completed.saturating_add(1) } else { 1 };
                self.day = workday;
                self.resting = true;
                self.long_rest = self.completed.is_multiple_of(4);
                let end = at.saturating_add(i64::from(self.minutes()) * 60);
                if end > now {
                    self.until = Some(end);
                } else {
                    self.resting = false;
                }
            }
        }
        if day != self.day {
            self.day = day;
            self.completed = 0;
        }
        due.map(|_| self.resting)
    }
    fn change(&mut self, action: &str, settings: Option<Settings>, now: i64) -> AppResult<()> {
        match action {
            "view" => {}
            "save" => {
                let p = settings
                    .filter(Settings::valid)
                    .ok_or_else(|| AppError::invalid("1분부터 180분까지 설정해 주세요."))?;
                self.settings = p;
            }
            "toggle" if self.until.is_some() => {
                self.paused = Some(self.left(now));
                self.until = None;
            }
            "start" if self.until.is_some() => {}
            "start" | "toggle" => {
                self.until = Some(now.saturating_add(self.left(now)));
                self.paused = None;
            }
            "skip" => {
                self.resting = !self.resting;
                self.long_rest = false;
                self.paused = None;
                self.until = self.resting.then(|| now.saturating_add(i64::from(self.minutes()) * 60));
            }
            "reset" => {
                self.resting = false;
                self.paused = None;
                self.until = None;
            }
            _ => return Err(AppError::invalid("동작을 확인해 주세요.")),
        }
        Ok(())
    }
}
#[derive(Default)]
struct Session(Mutex<Cycle>, Condvar);

pub fn apply(h: &AppHandle, action: &str, settings: Option<Settings>) -> AppResult<Value> {
    let app = h.state::<Arc<App>>();
    let session = h.state::<Arc<Session>>();
    let now = focus::unix();
    let offset = i64::from(app.platform.local_offset(now));
    let mut c = session.0.lock().unwrap_or_else(PoisonError::into_inner);
    let mut next = c.clone();
    let transition = next.advance(now, offset);
    next.change(action, settings, now)?;
    let view = json!({
        "settings":next.settings,
        "until":next.until,
        "paused":next.paused.is_some(),
        "resting":next.resting,
        "completed":next.completed,
        "seconds":next.left(now),
        "total":next.minutes()*60
    });
    let changed = action != "view" || transition.is_some() || c.day != next.day;
    if changed {
        let data = serde_json::to_string(&next).map_err(|_| AppError::internal("집중 기록을 저장하지 못했습니다."))?;
        app.store().set_setting(KEY, &data)?;
        *c = next;
        session.1.notify_all();
    }
    let repeat = c.settings.repeat;
    let minutes = c.minutes();
    drop(c);
    if changed {
        app.bus.publish("pomodoro.changed", None, view.clone());
    }
    if let Some(rest) = transition.filter(|_| app.is_enabled(ModuleId::Focus)) {
        if repeat {
            alarm::countdown(h, if rest { "집중 시간이" } else { "쉬는 시간이" }.into(), true);
        } else {
            #[cfg(windows)]
            if !app.demo {
                std::thread::spawn(|| ol_platform_windows::ring(0.27));
            }
            #[cfg(not(windows))]
            alarm::chime(&app);
            alarm::say(
                h,
                alarm::Note {
                    about: alarm::About::Rest,
                    title: "뽀모도로".into(),
                    text: if rest {
                        format!("{minutes}분 쉬어 가세요.")
                    } else {
                        "다시 집중할 시간입니다.".into()
                    },
                    buttons: vec![],
                    hold: Some(6.),
                    page: "today",
                    #[cfg(windows)]
                    open: None,
                },
            );
        }
    }
    Ok(view)
}

pub fn restore(h: &AppHandle) {
    let app = h.state::<Arc<App>>();
    let c = app
        .store()
        .setting(KEY)
        .ok()
        .flatten()
        .and_then(|x| serde_json::from_str::<Cycle>(&x).ok())
        .filter(|c| c.settings.valid() && c.paused.is_none_or(|s| (0..=86_400).contains(&s)))
        .unwrap_or_default();
    let session = Arc::new(Session(Mutex::new(c), Condvar::new()));
    h.manage(session.clone());
    crate::progress::take_up(h);
    let handle = h.clone();
    std::thread::spawn(move || loop {
        let _ = apply(&handle, "view", None);
        let state = session.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = focus::unix();
        let wait = state.left(now).clamp(1, 15) as u64;
        let timeout = if state.until.is_some() {
            wait
        } else {
            let here = now + i64::from(handle.state::<Arc<App>>().platform.local_offset(now)) * 60;
            (86400 - here.rem_euclid(86400)) as u64
        };
        drop(session.1.wait_timeout(state, std::time::Duration::from_secs(timeout)));
    });
}
pub fn wake(h: &AppHandle) {
    if let Some(session) = h.try_state::<Arc<Session>>() {
        let _guard = session.0.lock().unwrap_or_else(PoisonError::into_inner);
        session.1.notify_all();
    }
}

fn legacy(work: f64, rest: f64, elapsed: f64, running: bool, at: i64, offset: i64) -> Cycle {
    let period = work + rest;
    let part = elapsed % period;
    let mut c = Cycle { resting: part >= work, ..Cycle::default() };
    c.settings.work = ((work / 60.).round() as u32).clamp(1, 180);
    c.settings.short = ((rest / 60.).round() as u32).clamp(1, 180);
    c.completed = (elapsed / period).min(12.) as u32 + u32::from(c.resting);
    c.day = at.saturating_add(offset * 60).div_euclid(86400);
    let left = ((if c.resting { period } else { work }) - part).ceil() as i64;
    if running {
        c.until = Some(at.saturating_add(left));
    } else {
        c.paused = Some(left);
    }
    c
}

#[test]
fn keeps_earlier_work_and_rest() {
    let active = legacy(1500., 300., 1820., true, 1000, 0);
    assert_eq!((active.completed, active.resting, active.until), (1, false, Some(2480)));
    let paused = legacy(1500., 300., 1600., false, 1000, 0);
    assert_eq!((paused.completed, paused.resting, paused.paused), (1, true, Some(200)));
}

#[test]
fn waking_and_crossing_midnight() {
    let mut s = Cycle::default();
    s.change("start", None, 85500).unwrap();
    assert_eq!(s.advance(87010, 0), Some(true));
    assert_eq!(s.completed, 1);
    assert_eq!(s.left(87010), 290);
    assert_eq!(s.advance(90000, 0), Some(false));
    assert_eq!(s.advance(90001, 0), None);
    assert_eq!(s.until, None);
}

pub fn migrate(h: &AppHandle, work: f64, rest: f64, elapsed: f64, running: bool, at: i64) {
    let app = h.state::<Arc<App>>();
    let Ok(saved) = app.store().setting(KEY) else { return };
    if saved.is_none()
        && (1.0..=86400.0).contains(&work)
        && (1.0..=86400.0).contains(&rest)
        && (0.0..1_000_000.0).contains(&elapsed)
    {
        let c = legacy(work, rest, elapsed, running, at, i64::from(app.platform.local_offset(at)));
        let settings = c.settings;
        *h.state::<Arc<Session>>().inner().0.lock().unwrap_or_else(PoisonError::into_inner) = c;
        if apply(h, "save", Some(settings)).is_err() {
            return;
        }
    }
    drop(app.store().set_setting(crate::progress::KEPT, ""));
}
pub fn register(r: &mut Router, h: &AppHandle) {
    let h = h.clone();
    r.register(
        CommandSpec { module: Some(ModuleId::Focus), sources: UI_AND_HOTKEY, ..write("pomodoro.control") },
        move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                action: String,
                settings: Option<Settings>,
            }
            let a = parse_args::<Args>(args)?;
            apply(&h, &a.action, a.settings)
        },
    );
}
#[test]
fn midnight_keeps_the_duration_of_an_active_long_rest() {
    let mut c = Cycle { completed: 3, until: Some(86340), ..Cycle::default() };
    assert_eq!(c.advance(86340, 0), Some(true));
    assert_eq!(c.advance(86400, 0), None);
    assert_eq!((c.completed, c.minutes(), c.left(86400)), (0, 15, 840));
}

#[test]
fn four_then_long_and_wait() {
    let mut c = Cycle::default();
    let mut t = 0;
    for n in 1..=5 {
        c.change("start", None, t).unwrap();
        t += 1500;
        assert_eq!(c.advance(t, 0), Some(true));
        assert_eq!(c.completed, n);
        t += if n == 4 { 900 } else { 300 };
        assert_eq!(c.advance(t, 0), Some(false));
        assert_eq!(c.until, None);
    }
    c.advance(86400, 0);
    assert_eq!(c.completed, 0);
}
#[test]
fn custom_lengths_and_repeat_are_saved_together() {
    let mut c = Cycle::default();
    let settings = Settings { work: 1, short: 2, long: 3, repeat: true };
    c.change("save", Some(settings), 0).unwrap();
    c.change("toggle", None, 10).unwrap();
    assert_eq!(c.advance(70, 0), Some(true));
    assert_eq!(c.left(71), 119);
    let restored: Cycle = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(restored.settings, settings);
    assert_eq!(restored.until, Some(190));
    assert!(c.change("save", Some(Settings { short: 0, ..settings }), 80).is_err());
    assert_eq!(c.settings, settings);
}

#[test]
fn skip_does_not_count() {
    let mut c = Cycle::default();
    c.change("toggle", None, 0).unwrap();
    c.change("toggle", None, 30).unwrap();
    assert_eq!(c.left(300), 1470);
    c.change("skip", None, 300).unwrap();
    assert_eq!(c.completed, 0);
    assert_eq!(c.advance(600, 0), Some(false));
}
