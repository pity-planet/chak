//! Alarms that ring, and the one place where the app says something by itself: a drop out of the upper edge of the
//! screen on the Mac, the side panel elsewhere.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use crate::slide;
use ol_core::{parse_args, AppError, CommandSpec, ErrorCode, ModuleId, Router};
use ol_timer::alarm::Alarm;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// A test that runs beside somebody's work makes no sound and brings nothing onto their screen.
#[cfg(feature = "selftest")]
fn silent_test() -> bool {
    std::env::args().any(|a| a == "--today-test")
}
pub fn chime(app: &App) {
    #[cfg(feature = "selftest")]
    if silent_test() {
        return;
    }
    let _ = app.platform.chime();
}

const LONGEST: u64 = 600;
const TIMER: &str = ":timer:";
const REST: &str = ":rest:";

fn pulse(seconds: u64) -> (f32, u64) {
    if seconds >= LONGEST {
        (0.3, 60)
    } else {
        (0.12 + 0.88 * seconds.min(10) as f32 / 10., 2)
    }
}

pub fn countdown(app: &AppHandle, label: String, rest: bool) {
    let at = crate::focus::unix();
    let state = app.state::<Arc<App>>();
    let local = (at + i64::from(state.platform.local_offset(at)) * 60).rem_euclid(86400);
    let me = app.state::<Arc<Alarms>>();
    let mut s = me.state();
    let id = format!("{}{}:{}:{}", if rest { REST } else { TIMER }, at, std::process::id(), s.serial);
    let alarm = Alarm {
        time: format!("{:02}:{:02}", local / 3600, local / 60 % 60),
        label,
        weekdays: [false; 7],
        date: None,
        on: false,
    };
    s.enqueue(Due { id, at, alarm, missed: false, again: false });
    drop(s);
    turn(app);
}

fn synthetic(id: &str) -> bool {
    id.starts_with(TIMER) || id.starts_with(REST)
}

const SNOOZE: i64 = 5;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ringing {
    token: u64,
    id: String,
    label: String,
    time: String,
    since: i64,
    #[serde(skip)]
    at: i64,
    #[serde(skip)]
    alarm: Alarm,
}

/// An alarm that is on, and since when: what was over before that is none of its business.
struct Set {
    id: String,
    alarm: Alarm,
    since: i64,
}
/// Put off until `at`, as it was when it rang: one that rings only once is switched off by then.
#[derive(Clone, Serialize, Deserialize)]
struct Snoozed {
    id: String,
    at: i64,
    alarm: Alarm,
}

#[derive(Default)]
struct State {
    serial: u64,
    answered: Option<std::time::Instant>,
    alarms: Vec<Set>,
    /// Everything due up to here has been dealt with.
    seen: i64,
    started: i64,
    /// The last time each alarm had its turn. It does not have the same turn again when the clock is set back.
    done: Vec<(String, i64)>,
    snoozed: Vec<Snoozed>,
    ringing: Option<Ringing>,
    /// Those that came due while another one was ringing.
    waiting: VecDeque<Ringing>,
    /// What else was to be said meanwhile.
    held: Vec<Note>,
}

#[derive(Default)]
pub struct Alarms {
    state: Mutex<State>,
    wake: Condvar,
    resumes: std::sync::atomic::AtomicU64,
}
impl Alarms {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What came due since the last look: when, and whether it is too late to ring.
#[derive(Debug, PartialEq)]
struct Due {
    id: String,
    at: i64,
    alarm: Alarm,
    missed: bool,
    /// It was put off before.
    again: bool,
}

impl State {
    fn restore(&mut self, rows: &[ol_storage::Item], now: i64, pending: &str) {
        self.started = now;
        self.snoozed = serde_json::from_str(pending).unwrap_or_default();
        self.take(stored(rows), now);
        for a in self.alarms.iter_mut().filter(|a| a.alarm.once()) {
            if let Some(at) = rows.iter().find(|r| r.id == a.id).and_then(|r| ol_spend::unix(&r.updated_at)) {
                a.since = at.min(now);
                self.seen = self.seen.min(a.since);
            }
        }
    }

    fn rewind(&mut self, now: i64) {
        if now < self.seen {
            self.seen = now;
            self.started = self.started.min(now);
            for a in &mut self.alarms {
                a.since = a.since.min(now);
            }
        }
    }

    fn off(&mut self) {
        self.alarms.clear();
        self.snoozed.retain(|s| synthetic(&s.id));
        self.waiting.retain(|r| synthetic(&r.id));
        if self.ringing.as_ref().is_some_and(|r| !synthetic(&r.id)) {
            self.ringing = None;
        }
        self.held.clear();
    }
    fn enqueue(&mut self, d: Due) {
        self.serial = self.serial.wrapping_add(1);
        let alarm = d.alarm;
        self.waiting.push_back(Ringing {
            token: self.serial,
            id: d.id,
            label: name(&alarm),
            time: alarm.time.clone(),
            since: 0,
            at: d.at,
            alarm,
        });
    }
    fn answer(&mut self, token: Option<u64>) -> Option<Ringing> {
        let current = self.ringing.as_ref()?.token;
        // Older page buttons send no token. Ignore a second click in the same gesture.
        if token
            .map_or_else(|| self.answered.is_some_and(|t| t.elapsed() < Duration::from_millis(500)), |t| t != current)
        {
            return None;
        }
        self.answered = Some(std::time::Instant::now());
        self.ringing.take()
    }

    /// The alarms as they are stored now. One that is new, or changed, counts from this moment.
    fn take(&mut self, rows: Vec<(String, Alarm)>, now: i64) {
        let update = |id: &str, a: &mut Alarm| {
            if synthetic(id) {
                return true;
            }
            let Some((_, row)) = rows.iter().find(|(key, _)| key == id) else { return false };
            if row.on != a.on || row.time != a.time || row.weekdays != a.weekdays || row.date != a.date {
                return false;
            }
            a.label.clone_from(&row.label);
            true
        };
        self.waiting.retain_mut(|r| {
            if !update(&r.id, &mut r.alarm) {
                return false;
            }
            r.label = name(&r.alarm);
            true
        });
        self.snoozed.retain_mut(|r| update(&r.id, &mut r.alarm));
        if self.ringing.as_mut().is_some_and(|r| !update(&r.id, &mut r.alarm)) {
            self.ringing = None;
        }
        let old = std::mem::take(&mut self.alarms);
        let since = |id: &str, a: &Alarm| {
            let was = old.iter().find(|o| o.id == id);
            was.filter(|o| o.alarm.time == a.time && o.alarm.weekdays == a.weekdays && o.alarm.date == a.date)
                .map_or(now, |o| o.since)
        };
        let on = rows.into_iter().filter(|(_, a)| a.on);
        self.alarms = on.map(|(id, alarm)| Set { since: since(&id, &alarm), id, alarm }).collect();
        if self.seen == 0 {
            self.seen = now;
        }
    }
    fn due(&mut self, now: i64, offset: &dyn Fn(i64) -> i64) -> Vec<Due> {
        // A clock set back must not keep new times from coming.
        self.rewind(now);
        let local = |at| at + offset(at) * 60;
        let started = self.started;
        let missed = |at: i64| at < started;
        let mut out: Vec<Due> = Vec::new();
        for a in &self.alarms {
            let Some(at) = a.alarm.passed(self.seen.max(a.since.min(now)), now, offset) else { continue };
            if self.done.iter().any(|d| d.0 == a.id && d.1 == local(at)) {
                continue;
            }
            out.push(Due { id: a.id.clone(), at, alarm: a.alarm.clone(), missed: missed(at), again: false });
        }
        for d in &out {
            self.done.retain(|(id, _)| *id != d.id);
            self.done.push((d.id.clone(), local(d.at)));
        }
        let (over, later) = std::mem::take(&mut self.snoozed).into_iter().partition(|s| s.at <= now);
        self.snoozed = later;
        let again = |s: Snoozed| Due {
            missed: !synthetic(&s.id) && s.at < self.started,
            id: s.id,
            at: s.at,
            alarm: s.alarm,
            again: true,
        };
        out.extend(Vec::into_iter(over).map(again));
        out.sort_by_key(|d| d.at);
        self.seen = now;
        out
    }
    /// The next moment anything is due, and what it is called.
    fn next(&self, now: i64, offset: &dyn Fn(i64) -> i64) -> Option<(String, i64, String)> {
        let planned =
            self.alarms.iter().filter_map(|a| Some((a.id.clone(), a.alarm.next(now, offset)?, a.alarm.label.clone())));
        let put_off = self.snoozed.iter().map(|s| (s.id.clone(), s.at, s.alarm.label.clone()));
        planned.chain(put_off).min_by_key(|x| x.1)
    }
}

fn offset_of(app: &App) -> impl Fn(i64) -> i64 + '_ {
    move |t| i64::from(app.platform.local_offset(t))
}

const PENDING: &str = "alarm_snoozed";

fn save(store: &ol_storage::Store, pending: &[Snoozed]) -> ol_core::AppResult<()> {
    let text = serde_json::to_string(pending).map_err(|_| AppError::internal("알람을 저장하지 못했습니다."))?;
    store.set_setting(PENDING, &text)
}

/// Takes the alarms from the store anew. Called when they change and when the module is switched.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<Arc<App>>();
    let me = app.state::<Arc<Alarms>>();
    let enabled = state.is_enabled(ModuleId::Focus);
    let mut s = me.state();
    let had = s.ringing.is_some();
    let now = crate::focus::unix();
    let count = s.snoozed.len();
    let mut loaded = false;
    let store = state.store();
    if enabled {
        let Ok(rows) = store.items("alarm", false) else { return };
        if s.seen == 0 {
            let Ok(pending) = store.setting(PENDING) else { return };
            loaded = pending.is_some();
            s.restore(&rows, now, pending.as_deref().unwrap_or("[]"));
        } else {
            s.take(stored(&rows), now);
        }
    } else {
        if s.seen == 0 {
            let Ok(pending) = store.setting(PENDING) else { return };
            s.restore(&[], now, pending.as_deref().unwrap_or("[]"));
        }
        s.off();
        s.seen = now;
    }
    if !enabled || loaded || count != s.snoozed.len() {
        if let Err(e) = save(&store, &s.snoozed) {
            eprintln!("alarm: {}", e.message);
        }
    }
    drop(store);
    let dismiss = had && s.ringing.is_none();
    drop(s);
    if dismiss {
        quiet(app);
        turn(app);
    }
    me.wake.notify_all();
}

fn stored(rows: &[ol_storage::Item]) -> Vec<(String, Alarm)> {
    rows.iter().filter_map(|r| Some((r.id.clone(), serde_json::from_str(&r.body).ok()?))).collect()
}

/// Looks after the alarms for as long as the app runs. Without one it sleeps until there is one.
pub fn wake(app: &AppHandle) {
    let Some(alarms) = app.try_state::<Arc<Alarms>>() else { return };
    let _state = alarms.state();
    alarms.resumes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    alarms.wake.notify_all();
}

pub fn present(app: &AppHandle) {
    let Some(me) = app.try_state::<Arc<Alarms>>() else { return };
    let current = me.state().ringing.clone();
    if let Some(r) = current {
        notice(app, &r);
    }
}

pub fn watch(app: &AppHandle) {
    let app = app.clone();
    refresh(&app);
    let h = app.clone();
    app.state::<Arc<App>>().bus.subscribe(move |e| {
        if e.kind == "items.changed" && e.payload["kind"] == "alarm" {
            // Not from here: the store may still be busy with the change that is being told.
            let h = h.clone();
            std::thread::spawn(move || {
                refresh(&h);
                tell(&h);
            });
        }
    });
    std::thread::spawn(move || {
        let state = app.state::<Arc<App>>().inner().clone();
        let me = app.state::<Arc<Alarms>>().inner().clone();
        let offset = offset_of(&state);
        loop {
            let now = crate::focus::unix();
            let mut s = me.state();
            s.rewind(now);
            if s.next(s.seen, &offset).is_none_or(|(_, at, _)| at > now) {
                s.seen = now;
                let wait = s.next(now, &offset).map(|(_, t, _)| (t - now).clamp(0, 20));
                // Waiting does not count time asleep and the clock may be changed, so it looks at least every 20
                // seconds while an alarm is on.
                drop(match wait {
                    Some(t) => {
                        let t = Duration::from_millis((t * 1000).max(100).cast_unsigned());
                        me.wake.wait_timeout(s, t).unwrap_or_else(PoisonError::into_inner).0
                    }
                    None => me.wake.wait(s).unwrap_or_else(PoisonError::into_inner),
                });
                continue;
            }
            if !state.is_enabled(ModuleId::Focus) {
                s.off();
                for d in s.due(now, &offset) {
                    s.enqueue(d);
                }
                drop(s);
                turn(&app);
                continue;
            }
            // Keep the store guard from the fresh snapshot through all one-time writes.
            let store = state.store();
            let Ok(rows) = store.items("alarm", false) else {
                drop(store);
                drop(s);
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let had = s.ringing.is_some();
            let count = s.snoozed.len();
            s.take(stored(&rows), now);
            let dismiss = had && s.ringing.is_none();
            let mut changed = false;
            for mut d in s.due(now, &offset) {
                if d.alarm.once() && !d.again {
                    let off = Alarm { on: false, ..d.alarm.clone() };
                    let Some(row) = rows.iter().find(|r| r.id == d.id) else { continue };
                    let saved = serde_json::to_string(&off)
                        .map_err(|_| AppError::internal("알람을 저장하지 못했습니다."))
                        .and_then(|body| store.replace_alarm(row, &body));
                    match saved {
                        Ok(true) => {
                            changed = true;
                            s.alarms.retain(|a| a.id != d.id);
                            d.alarm = off;
                        }
                        Ok(false) => {
                            changed = true;
                            continue;
                        }
                        Err(e) => eprintln!("alarm: {}", e.message),
                    }
                }
                if d.missed {
                    s.held.push(unheard(&d.alarm.time, &name(&d.alarm)));
                } else {
                    s.enqueue(d);
                }
            }
            if count != s.snoozed.len() {
                if let Err(e) = save(&store, &s.snoozed) {
                    eprintln!("alarm: {}", e.message);
                }
            }
            drop(store);
            drop(s);
            if dismiss {
                quiet(&app);
            }
            if changed {
                state.bus.publish("items.changed", None, json!({"kind":"alarm"}));
            }
            turn(&app);
        }
    });
}

#[cfg(target_os = "macos")]
fn is_ringing(app: &AppHandle) -> bool {
    app.state::<Arc<Alarms>>().state().ringing.is_some()
}
fn name(a: &Alarm) -> String {
    if a.label.trim().is_empty() {
        "알람".into()
    } else {
        a.label.trim().to_owned()
    }
}

fn tell(app: &AppHandle) {
    let state = app.state::<Arc<App>>();
    state.bus.publish("alarm.changed", None, view(app));
}

fn silent(muted: Option<bool>, level: Option<f64>) -> bool {
    muted == Some(true) || level == Some(0.0)
}

fn sound_off(app: &AppHandle) -> bool {
    app.state::<Arc<App>>().platform.audio().is_ok_and(|a| silent(a.muted, a.level))
}

fn view(app: &AppHandle) -> Value {
    let state = app.state::<Arc<App>>();
    let silent = sound_off(app);
    let s = app.state::<Arc<Alarms>>().inner().clone();
    let s = s.state();
    let next = s.next(crate::focus::unix(), &offset_of(&state));
    let next = next.map(|(id, at, label)| json!({ "id": id, "at": at, "label": label }));
    json!({ "silent": silent, "ringing": s.ringing, "next": next })
}

/// The next one in the row, or what had to wait for the last one.
fn turn(app: &AppHandle) {
    let me = app.state::<Arc<Alarms>>().inner().clone();
    let (r, held) = {
        let mut s = me.state();
        if s.ringing.is_some() {
            return;
        }
        let r = s.waiting.pop_front().map(|r| Ringing { since: crate::focus::unix(), ..r });
        s.ringing.clone_from(&r);
        (r, if s.ringing.is_none() { std::mem::take(&mut s.held) } else { Vec::new() })
    };
    tell(app);
    let Some(r) = r else {
        if let Some(n) = summary(held) {
            say(app, n);
        }
        return;
    };
    notice(app, &r);
    ring_loop(app, me, r);
}

fn notice(app: &AppHandle, r: &Ringing) {
    let timer = synthetic(&r.id);
    let mut title = if r.id.starts_with(TIMER) {
        "타이머".to_owned()
    } else if r.id.starts_with(REST) {
        "뽀모도로".to_owned()
    } else {
        r.time.clone()
    };
    if sound_off(app) {
        title.push_str(" · 소리가 꺼져 있습니다.");
    }
    let late = (r.since - r.at) / 60;
    let text = if timer {
        format!("{} 끝났습니다.", r.label)
    } else if late > 0 {
        format!("{} · {late}분 전에 울릴 예정이었습니다.", r.label)
    } else {
        format!("{} 알람이 울렸습니다.", r.label.trim_end_matches("알람").trim()).trim().into()
    };
    let note = Note {
        about: if r.id.starts_with(REST) {
            About::Rest
        } else if timer {
            About::Timer
        } else {
            About::Alarm
        },
        title,
        text,
        buttons: vec![
            ("확인", "alarm.stop", json!({"token":r.token})),
            ("5분 더", "alarm.snooze", json!({"token":r.token})),
        ],
        hold: None,
        page: "today",
        #[cfg(windows)]
        open: None,
    };
    show(app, note, Some(r.token));
}

fn ring_loop(app: &AppHandle, me: Arc<Alarms>, r: Ringing) {
    #[cfg(feature = "selftest")]
    if silent_test() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Arc<App>>().inner().clone();
        let mine = || me.state().ringing.as_ref().is_some_and(|a| a.token == r.token);
        let mut next = 0;
        let mut wake = me.resumes.load(std::sync::atomic::Ordering::Relaxed);
        let began = std::time::Instant::now();
        #[cfg(windows)]
        let mut down = ol_platform_windows::adapter_keys();
        // Poll only during an active alert. Keep key acknowledgement responsive during playback too.
        #[cfg(windows)]
        let mut sound: Option<std::thread::JoinHandle<()>> = None;
        while mine() {
            #[cfg(windows)]
            {
                let keys = ol_platform_windows::adapter_keys();
                if keys & !down != 0 {
                    crate::commands::run_in_background(&app, "alarm.stop", json!({"token":r.token}));
                    std::thread::sleep(Duration::from_millis(160));
                }
                down = keys;
            }
            let resumed = me.resumes.load(std::sync::atomic::Ordering::Relaxed);
            if wake != resumed {
                wake = resumed;
                next = 0;
            }
            let elapsed = began.elapsed().as_secs();
            if elapsed >= next && mine() {
                let (gain, delay) = pulse(elapsed);
                #[cfg(windows)]
                if !state.demo && sound.as_ref().is_none_or(std::thread::JoinHandle::is_finished) {
                    sound = Some(std::thread::spawn(move || ol_platform_windows::ring(gain)));
                }
                #[cfg(not(windows))]
                {
                    let _ = gain;
                    chime(&state);
                }
                next = elapsed + delay;
            }
            std::thread::sleep(Duration::from_millis(if elapsed < LONGEST { 35 } else { 80 }));
        }
    });
}
fn summary(mut held: Vec<Note>) -> Option<Note> {
    let mut missed = held.extract_if(.., |n| n.about == About::Alarm).collect::<Vec<_>>();
    if missed.len() < 2 {
        return missed.pop().or_else(|| held.pop());
    }
    let text = missed
        .iter()
        .map(|n| format!("{} {}", n.title.split_whitespace().next().unwrap_or_default(), n.text))
        .collect::<Vec<_>>()
        .join(" · ");
    Some(Note { title: format!("알람 {}개를 놓쳤습니다.", missed.len()), text, ..missed.pop()? })
}
fn unheard(time: &str, label: &str) -> Note {
    Note {
        about: About::Alarm,
        title: format!("{time} 알람을 놓쳤습니다."),
        text: label.to_owned(),
        buttons: vec![("확인", "", Value::Null)],
        hold: Some(3600.0),
        page: "today",
        #[cfg(windows)]
        open: None,
    }
}
// ---- saying something -----------------------------------------------------------------------------------------------

/// What it is about, which decides its colour: the same as on the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Alarm,
    Timer,
    Rest,
    #[cfg(target_os = "macos")]
    Usage,
    /// Something that was asked for could not be done.
    Trouble,
    /// A notice of the phone, and a call on it.
    #[cfg(windows)]
    Phone,
    #[cfg(windows)]
    Call,
}
pub struct Note {
    pub about: About,
    pub title: String,
    pub text: String,
    /// What it says, and the command it runs; an empty one only closes.
    pub buttons: Vec<(&'static str, &'static str, Value)>,
    /// Seconds until it goes by itself.
    pub hold: Option<f64>,
    /// The page that shows the same where there is no drop.
    pub page: &'static str,
    /// What a press on it does, beside its buttons.
    #[cfg(windows)]
    pub open: Option<&'static str>,
}

/// Says something, once no alarm is ringing: nothing takes the place of the button that stops one.
pub fn say(app: &AppHandle, n: Note) {
    let me = app.state::<Arc<Alarms>>();
    let mut s = me.state();
    if s.ringing.is_some() || !s.waiting.is_empty() {
        s.held.push(n);
        return;
    }
    drop(s);
    show(app, n, None);
}
fn show(app: &AppHandle, n: Note, token: Option<u64>) {
    #[cfg(feature = "selftest")]
    if silent_test() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        use ol_platform_macos::{island, light, on_main};
        let Ok(d) = slide::display_in_use(app) else { return };
        let _ = n.page;
        let note = island::Note {
            icon: match n.about {
                About::Alarm => "pager",
                About::Timer => "timer",
                About::Rest | About::Usage => "timer",
                About::Trouble => "close",
            }
            .into(),
            hue: match n.about {
                About::Alarm => light::Hue::Coral,
                About::Timer => light::Hue::Ember,
                About::Rest | About::Usage => light::Hue::Lime,
                About::Trouble => light::Hue::Steel,
            },
            title: n.title,
            text: n.text,
            buttons: n.buttons.iter().map(|b| b.0.to_owned()).collect(),
            hold: n.hold,
        };
        let (h, reduce) = (app.clone(), slide::reduce_motion(app));
        let answers = n.buttons;
        let heard = Arc::new(move |i: Option<usize>| {
            if let Some((_, command, args)) = i.and_then(|i| answers.get(i)).filter(|b| !b.1.is_empty()) {
                crate::commands::run_in_background(&h, command, args.clone());
            }
        });
        let _ = on_main(move |m| {
            if app.state::<Arc<Alarms>>().state().ringing.as_ref().map(|r| r.token) == token {
                island::show(m, d.frame, &note, reduce, heard);
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        {
            let alarms = app.state::<Arc<Alarms>>();
            if alarms.state().ringing.as_ref().map(|r| r.token) != token {
                return;
            }
            let labels: Vec<String> = n.buttons.iter().map(|b| b.0.to_owned()).collect();
            let answer = |h: &AppHandle, actions: &[(&'static str, &'static str, Value)], i: usize| {
                if let Some((_, command, args)) = actions.get(i).filter(|b| !b.1.is_empty()) {
                    crate::commands::run_in_background(h, command, args.clone());
                }
            };
            let (icon, hue) = match n.about {
                About::Alarm => ("pager", "coral"),
                About::Timer => ("timer", "ember"),
                About::Rest => ("timer", "lime"),
                About::Trouble => ("close", "steel"),
                About::Phone => ("bell", "sky"),
                About::Call => ("phone", "lime"),
            };
            let said = crate::air::Said {
                icon,
                hue,
                title: n.title.clone(),
                text: n.text.clone(),
                buttons: labels.clone(),
                hold: n.hold,
                opens: n.open.is_some(),
                small: matches!(n.about, About::Phone | About::Call),
            };
            let (h, actions) = (app.clone(), n.buttons.clone());
            let heard = Box::new(move |i: Option<usize>| {
                if let (Some(crate::air::WHOLE), Some(open)) = (i, n.open) {
                    crate::commands::run_in_background(&h, open, json!({}));
                } else if let Some(i) = i {
                    answer(&h, &actions, i);
                }
            });
            // Without its page the same stands in a plain window, so that nothing that rings goes unseen.
            let (h, actions) = (app.clone(), n.buttons);
            let plain = move || {
                let shown = {
                    let h = h.clone();
                    ol_platform_windows::overlay::alarm(
                        format!("{}\r\n{}", n.title, n.text),
                        n.hold.unwrap_or(315_360_000.),
                        labels,
                        move |i| answer(&h, &actions, i),
                    )
                };
                if shown.is_err() {
                    let _ = slide::show(&h, Some(n.page), false);
                }
            };
            crate::air::say(app, said, heard, plain);
        }
        #[cfg(not(windows))]
        {
            let _ = (token, n.about, n.title, n.text, n.buttons, n.hold);
            let _ = slide::show(app, Some(n.page), false);
        }
    }
}
/// Says that something could not be done, and why. For what was asked without a page of ours in front.
pub fn trouble(app: &AppHandle, what: &str, why: &str) {
    let note = Note {
        about: About::Trouble,
        title: what.to_owned(),
        text: why.to_owned(),
        buttons: Vec::new(),
        hold: Some(4.5),
        page: "windows",
        #[cfg(windows)]
        open: None,
    };
    #[cfg(target_os = "macos")]
    say(app, note);
    // The panel elsewhere would only cover what the person is doing.
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        say(app, note);
        #[cfg(not(windows))]
        let _ = (app, note);
    }
}
/// Takes what is said away, because it was answered somewhere else.
pub fn quiet(_app: &AppHandle) {
    #[cfg(windows)]
    {
        let alarms = _app.state::<Arc<Alarms>>();
        let state = alarms.state();
        if state.ringing.is_none() {
            crate::air::quiet(_app);
            ol_platform_windows::overlay::quiet();
        }
    }
    #[cfg(target_os = "macos")]
    let _ = ol_platform_macos::on_main(|m| {
        if !is_ringing(_app) {
            ol_platform_macos::island::dismiss(m);
        }
    });
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(CommandSpec { allowed_when_paused: true, ..read("alarm.state") }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view(&h))
    });
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Stop {
        token: Option<u64>,
    }
    let stale = || AppError::new(ErrorCode::Conflict, "이미 끈 알람입니다.");
    let h = handle.clone();
    // Stopping an alarm must work whatever else is switched off.
    let always = CommandSpec { allowed_when_paused: true, sources: UI_AND_HOTKEY, ..write("alarm.stop") };
    r.register(always, move |_, args| {
        let token = parse_args::<Stop>(args)?.token;
        let answered = h.state::<Arc<Alarms>>().state().answer(token).ok_or_else(stale)?;
        if answered.id.starts_with(TIMER) {
            let t = &h.state::<Arc<crate::progress::Progress>>().timer;
            if t.view().phase == ol_timer::Phase::Complete {
                drop(t.reset());
            }
        }
        quiet(&h);
        turn(&h);
        Ok(view(&h))
    });
    let h = handle.clone();
    let always = CommandSpec { allowed_when_paused: true, sources: UI_AND_HOTKEY, ..write("alarm.snooze") };
    r.register(always, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            token: Option<u64>,
            minutes: Option<i64>,
        }
        let args = parse_args::<Args>(args)?;
        let minutes = args.minutes.unwrap_or(SNOOZE);
        if !(1..=60).contains(&minutes) {
            return Err(AppError::invalid("1분에서 60분까지 미룰 수 있습니다."));
        }
        {
            let me = h.state::<Arc<Alarms>>();
            let mut s = me.state();
            let was = s.answer(args.token).ok_or_else(stale)?;
            let mut pending = s.snoozed.clone();
            pending.retain(|o| o.id != was.id);
            pending.push(Snoozed {
                id: was.id.clone(),
                at: crate::focus::unix() + minutes * 60,
                alarm: was.alarm.clone(),
            });
            if let Err(e) = save(&h.state::<Arc<App>>().store(), &pending) {
                s.ringing = Some(was);
                s.answered = None;
                return Err(e);
            }
            s.snoozed = pending;
            drop(s);
            if was.id.starts_with(TIMER) {
                let timer = &h.state::<Arc<crate::progress::Progress>>().timer;
                if timer.view().phase == ol_timer::Phase::Complete {
                    drop(timer.reset());
                }
            }
            me.wake.notify_all();
        }

        quiet(&h);
        turn(&h);
        Ok(view(&h))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const FRIDAY_7: i64 = 1_798_149_600;
    fn seoul(_: i64) -> i64 {
        540
    }
    fn alarm(time: &str, daily: bool) -> Alarm {
        Alarm { time: time.into(), label: String::new(), weekdays: [daily; 7], on: true, date: None }
    }
    fn state(time: &str) -> State {
        let mut s = State::default();
        s.take(vec![("a".into(), alarm(time, true))], FRIDAY_7);
        s
    }
    /// Which ones came due, when, and whether too late.
    fn due(s: &mut State, now: i64) -> Vec<(String, i64, bool)> {
        s.due(now, &seoul).into_iter().map(|d| (d.id, d.at, d.missed)).collect()
    }
    #[test]
    fn rings_once_even_after_long_sleep() {
        let half = FRIDAY_7 + 1800;
        let mut s = state("07:30");
        assert_eq!(s.next(FRIDAY_7, &seoul), Some(("a".into(), half, String::new())));
        assert!(due(&mut s, half - 1).is_empty());
        assert_eq!(due(&mut s, half), [("a".into(), half, false)]);
        assert!(due(&mut s, half + 1).is_empty());
        assert_eq!(due(&mut state("07:30"), half + 599), [("a".into(), half, false)]);
        assert_eq!(due(&mut state("07:30"), FRIDAY_7 + 7200), [("a".into(), half, false)]);
    }
    #[test]
    fn one_that_rings_once_can_be_put_off() {
        let mut s = State::default();
        s.take(vec![("a".into(), alarm("07:30", false))], FRIDAY_7);
        let first = s.due(FRIDAY_7 + 1800, &seoul).remove(0);
        assert!(!first.again);
        // It is switched off in the store, and put off by the person.
        s.take(vec![("a".into(), Alarm { on: false, ..first.alarm.clone() })], FRIDAY_7 + 1801);
        s.snoozed.push(Snoozed { id: "a".into(), at: FRIDAY_7 + 2100, alarm: first.alarm });
        assert_eq!(s.next(FRIDAY_7 + 1802, &seoul).map(|n| n.1), Some(FRIDAY_7 + 2100));
        let second = s.due(FRIDAY_7 + 2100, &seoul).remove(0);
        assert!(second.again && !second.missed && second.alarm.time == "07:30");
        assert!(s.snoozed.is_empty() && s.next(FRIDAY_7 + 2101, &seoul).is_none());
    }
    #[test]
    fn a_new_alarm_does_not_answer_for_the_time_before_it() {
        // The app runs since seven without an alarm; at nine one for eight o'clock is made. It means tomorrow.
        let mut s = State::default();
        s.take(Vec::new(), FRIDAY_7);
        let nine = FRIDAY_7 + 2 * 3600;
        s.take(vec![("a".into(), alarm("08:00", false))], nine);
        assert!(due(&mut s, nine).is_empty());
        assert_eq!(s.next(nine, &seoul).map(|n| n.1), Some(FRIDAY_7 + 86_400 + 3600));
        // The same for one whose time is changed. One that is only renamed goes on.
        let mut s = state("09:30");
        s.take(vec![("a".into(), alarm("08:00", true))], nine);
        assert!(due(&mut s, nine).is_empty());
        let mut s = state("08:00");
        s.take(vec![("a".into(), Alarm { label: "약".into(), ..alarm("08:00", true) })], FRIDAY_7 + 3601);
        assert_eq!(due(&mut s, FRIDAY_7 + 3602), [("a".into(), FRIDAY_7 + 3600, false)]);
    }
    #[test]
    fn a_clock_set_back_neither_silences_an_alarm_nor_rings_it_twice() {
        let half = FRIDAY_7 + 1800;
        let mut s = state("07:30");
        assert_eq!(due(&mut s, half).len(), 1);
        // Back to twenty past seven: half past comes again, but it had its turn.
        assert!(due(&mut s, half - 600).is_empty());
        assert!(due(&mut s, half + 5).is_empty());
        // The next day it rings as ever.
        assert_eq!(due(&mut s, half + 86_400), [("a".into(), half + 86_400, false)]);
    }
    #[test]
    fn two_at_the_same_time_both_come() {
        let mut s = State::default();
        s.take(vec![("a".into(), alarm("07:30", false)), ("b".into(), alarm("07:30", true))], FRIDAY_7);
        let ids: Vec<String> = due(&mut s, FRIDAY_7 + 1800).into_iter().map(|d| d.0).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn stale_answers_and_switching_off() {
        let mut s = State::default();
        s.take(vec![("a".into(), alarm("07:30", true)), ("b".into(), alarm("07:30", true))], FRIDAY_7);
        for d in s.due(FRIDAY_7 + 2000, &seoul) {
            s.enqueue(d);
        }
        s.ringing = s.waiting.pop_front();
        let first = s.answer(None).unwrap();
        s.ringing = s.waiting.pop_front();
        assert!(s.answer(Some(first.token)).is_none());
        assert!(s.answer(None).is_none());
        assert_eq!(s.ringing.as_ref().unwrap().id, "b");
        s.held.push(unheard("07:30", "약"));
        s.off();
        assert!(s.ringing.is_none() && s.held.is_empty() && s.waiting.is_empty());
    }
    #[test]
    fn only_unchanged_pending_alarms_survive() {
        let mut s = state("07:30");
        let d = s.due(FRIDAY_7 + 1800, &seoul).remove(0);
        let off = Alarm { on: false, ..alarm("07:30", false) };
        s.snoozed.push(Snoozed { id: "b".into(), at: d.at + 300, alarm: off.clone() });
        s.enqueue(d);
        s.take(vec![("a".into(), Alarm { on: false, ..alarm("07:30", true) }), ("b".into(), off)], FRIDAY_7 + 1801);
        assert!(s.waiting.is_empty());
        assert_eq!(s.snoozed.len(), 1);
        s.take(vec![], FRIDAY_7 + 1802);
        assert!(s.snoozed.is_empty());
    }

    #[test]
    fn synthetic_alerts_survive_edits_and_keep_fifo_order() {
        let mut s = State::default();
        for key in [TIMER, REST] {
            s.enqueue(Due { id: key.into(), at: 100, alarm: alarm("08:00", false), missed: false, again: false });
        }
        s.take(Vec::new(), 200);
        s.ringing = s.waiting.pop_front();
        let first = s.answer(None).unwrap();
        assert_eq!(first.id, TIMER);
        s.ringing = s.waiting.pop_front();
        assert!(s.answer(Some(first.token)).is_none());
        assert_eq!(s.ringing.as_ref().unwrap().id, REST);
    }

    #[test]
    fn cadence_and_gain() {
        assert!(pulse(0).0 < pulse(5).0 && pulse(5).0 < pulse(10).0);
        assert_eq!(pulse(599), (1., 2));
        assert_eq!(pulse(600), (0.3, 60));
        assert_eq!(pulse(660), (0.3, 60));
    }
    #[test]
    fn sound_warning() {
        assert!(silent(Some(true), Some(0.7)));
        assert!(silent(Some(false), Some(0.0)));
        assert!(!silent(None, None));
        assert!(!silent(Some(false), Some(0.01)));
    }

    #[test]
    fn restart_keeps_future_snoozes_and_reports_past_ones() {
        let a = Alarm { on: false, ..alarm("07:00", false) };
        let row = ol_storage::Item {
            id: "a".into(),
            body: serde_json::to_string(&a).unwrap(),
            updated_at: "2026-12-24T22:00:00Z".into(),
        };
        let at = FRIDAY_7 + 300;
        let dir = tempfile::tempdir().unwrap();
        save(&ol_storage::Store::open(dir.path()).unwrap(), &[Snoozed { id: "a".into(), alarm: a, at }]).unwrap();
        let pending = ol_storage::Store::open(dir.path()).unwrap().setting(PENDING).unwrap().unwrap();
        for now in [at - 1, at + 1] {
            let mut s = State::default();
            s.restore(std::slice::from_ref(&row), now, &pending);
            assert_eq!(s.next(now, &seoul).unwrap().1, at);
            assert_eq!(due(&mut s, now.max(at)), [("a".into(), at, now > at)]);
        }
    }

    #[test]
    fn restart_after_a_one_time_alarm() {
        let row = ol_storage::Item {
            id: "a".into(),
            body: serde_json::to_string(&alarm("07:30", false)).unwrap(),
            updated_at: "2026-12-24T22:00:00.123Z".into(),
        };
        let mut s = State::default();
        let now = FRIDAY_7 + 1801;
        s.restore(&[row], now, "[]");
        assert_eq!(due(&mut s, now), [("a".into(), now - 1, true)]);
    }

    #[test]
    fn before_creation_and_the_repeated_hour() {
        let mut s = state("06:30");
        assert!(due(&mut s, FRIDAY_7 - 3600).is_empty());
        assert_eq!(due(&mut s, FRIDAY_7 - 1800).len(), 1);
        let mut s = state("07:30");
        let offset = |t| if t < FRIDAY_7 + 3600 { 540 } else { 480 };
        assert_eq!(s.due(FRIDAY_7 + 1800, &offset).len(), 1);
        assert!(s.due(FRIDAY_7 + 3600, &offset).is_empty());
        assert!(s.due(FRIDAY_7 + 5400, &offset).is_empty());
    }

    #[test]
    fn both_missed_alarms_are_named() {
        let n = summary(vec![unheard("07:30", "약"), unheard("07:30", "출발")]).unwrap();
        assert_eq!(n.text, "07:30 약 · 07:30 출발");
    }
    #[test]
    fn editing_one_at_wake_keeps_the_other() {
        let mut s = State::default();
        s.take(vec![("a".into(), alarm("07:30", false)), ("b".into(), alarm("07:30", true))], FRIDAY_7);
        let now = FRIDAY_7 + 1900;
        s.take(vec![("a".into(), alarm("08:00", false)), ("b".into(), alarm("07:30", true))], now);
        assert_eq!(due(&mut s, now), [("b".into(), FRIDAY_7 + 1800, false)]);
        assert_eq!(due(&mut s, FRIDAY_7 + 3600), [("a".into(), FRIDAY_7 + 3600, false)]);
    }
}
