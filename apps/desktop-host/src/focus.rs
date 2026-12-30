//! The "today" page: small things the user keeps here, a pause before distracting apps, and time spent in apps.
//! Everything stays on this computer.

use crate::agenda::Connected;
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_WORKFLOW};
use crate::feeds::Feeds;
use crate::slide;
use ol_core::platform::Presence;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_focus::usage::{Event, Kind, Ledger};
use ol_focus::{calc, days, habits, ics, notes, units, weather};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const GUARD: &str = "focus_guard";
const USAGE: &str = "focus_usage";
const WEATHER: &str = "focus_weather";
const LAYOUT: &str = "focus_layout";
const CALENDARS: &str = "focus_calendars";
/// No key or pointer for this long counts as away.
const AWAY: f64 = 120.0;
/// Older time is forgotten by itself.
const KEPT_DAYS: i64 = 35;
const NOTE_KEEP_DAYS: i64 = 30;
const LONGEST: usize = 100_000;

/// Apps nobody should be kept from, whatever is on the list.
const NEVER_STOPPED: &[&str] = &[
    "com.apple.finder",
    "com.apple.systempreferences",
    "com.apple.VoiceOver",
    "com.apple.VoiceOverUtility",
    "com.apple.ActivityMonitor",
    "com.apple.FaceTime",
    "com.apple.MobileSMS",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardPrefs {
    on: bool,
    /// Identifier and name of each app that asks first.
    apps: Vec<(String, String)>,
    /// Minutes an app stays open to use after the user has said yes.
    minutes: u32,
}
impl Default for GuardPrefs {
    fn default() -> Self {
        Self { on: false, apps: Vec::new(), minutes: 10 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct UsagePrefs {
    on: bool,
    excluded: Vec<String>,
    /// Days a finished day is kept.
    keep: i64,
}
impl Default for UsagePrefs {
    fn default() -> Self {
        Self { on: false, excluded: Vec::new(), keep: 366 }
    }
}

/// A finished day, kept after its single events are gone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Past {
    total: i64,
    #[serde(rename = "break")]
    longest_break: i64,
    apps: Vec<(String, i64)>,
    hours: Vec<i64>,
}
const PAST: &str = "focus_days";

impl From<ol_focus::usage::Day> for Past {
    fn from(mut d: ol_focus::usage::Day) -> Self {
        d.apps.sort_by_key(|(_, seconds)| std::cmp::Reverse(*seconds));
        d.apps.truncate(12);
        Self { total: d.total, longest_break: d.longest_break, apps: d.apps, hours: d.hours.to_vec() }
    }
}

#[derive(Clone)]
struct Held {
    app_id: String,
    name: String,
    window: Option<String>,
    code: String,
}

#[derive(Default)]
struct State {
    guard: GuardPrefs,
    usage: UsagePrefs,
    ledger: Ledger,
    held: Option<Held>,
    allowed: HashMap<String, Instant>,
    /// What the clock showed at the last event, and when that was by a clock nobody can set.
    heard: Option<(i64, Instant)>,
}

pub struct Focus {
    app: Arc<App>,
    state: Mutex<State>,
    /// Ends an older round of watching for the user being away.
    watching: AtomicU64,
}

fn load<T: serde::de::DeserializeOwned + Default>(app: &App, key: &str) -> T {
    app.store().setting(key).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save<T: Serialize>(app: &App, key: &str, v: &T) -> AppResult<()> {
    let text = serde_json::to_string(v).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
    app.store().set_setting(key, &text)
}
/// A page that is open looks again, whichever window the choice was made in.
fn chosen(app: &App) {
    app.bus.publish("focus.changed", None, Value::Null);
}

pub fn unix() -> i64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    d.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// The local calendar day of a moment.
pub fn day_text(app: &App, at_unix: i64) -> String {
    days::text((at_unix + i64::from(app.platform.local_offset(at_unix)) * 60).div_euclid(86_400))
}

/// The moment of a local day and time, in Unix seconds; without a time its midnight. `None` when it does not exist.
pub fn at_local(app: &App, day: &str, time: Option<&str>) -> Option<i64> {
    let a = Appointment { title: String::new(), day: day.into(), start: time.map(Into::into), end: None };
    // The offset of that very day, summer time included.
    let (guess, _) = a.unix(0)?;
    Some(a.unix(i64::from(app.platform.local_offset(guess)))?.0)
}

/// Four digits that differ from the last ones, so typing them stays a decision.
fn code() -> String {
    static LAST: AtomicU64 = AtomicU64::new(7);
    let t =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| u64::from(d.subsec_nanos()));
    let n = (LAST.load(Ordering::Relaxed).wrapping_mul(6_364_136_223_846_793_005).wrapping_add(t)) >> 7;
    LAST.store(n | 1, Ordering::Relaxed);
    format!("{:04}", n % 10_000)
}

impl Focus {
    pub fn new(app: &Arc<App>) -> Self {
        let mut ledger = Ledger::default();
        if let Some(text) = app.store().setting("focus_ledger").ok().flatten() {
            ledger = serde_json::from_str(&text).unwrap_or_default();
        }
        let state = State { guard: load(app, GUARD), usage: load(app, USAGE), ledger, ..State::default() };
        Self { app: app.clone(), state: Mutex::new(state), watching: AtomicU64::new(0) }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn active(&self) -> bool {
        self.app.is_enabled(ModuleId::Focus) && !self.app.is_paused()
    }

    fn is_away(&self) -> bool {
        self.app.platform.idle_seconds().is_some_and(|s| s >= AWAY)
    }
    fn hear(&self, kind: Kind) {
        let mut s = self.state();
        if s.usage.on {
            s.ledger.hear(Event { at_unix: unix(), kind });
            s.heard = Some((unix(), Instant::now()));
        }
    }
    fn keep(&self) {
        let now = unix();
        let (ledger, keep) = {
            let mut s = self.state();
            s.ledger.prune(now - KEPT_DAYS * 86_400);
            (s.ledger.clone(), s.usage.keep.clamp(1, 3660))
        };
        let _ = save(&self.app, "focus_ledger", &ledger);
        // Days that are over are summed up once.
        let offset = self.app.platform.local_offset(now);
        let today = (now + i64::from(offset) * 60).div_euclid(86_400);
        let mut past: BTreeMap<String, Past> = load(&self.app, PAST);
        let before = past.len();
        for back in 1..KEPT_DAYS {
            let day = days::text(today - back);
            if let std::collections::btree_map::Entry::Vacant(free) = past.entry(day) {
                let d = Past::from(ledger.day(free.key(), offset));
                if d.total > 0 {
                    free.insert(d);
                }
            }
        }
        let oldest = days::text(today - keep);
        past.retain(|day, _| *day >= oldest);
        if past.len() != before {
            let _ = save(&self.app, PAST, &past);
        }
    }
    /// The last days up to today, oldest first, empty ones included.
    fn report(&self, count: i64) -> Vec<(String, Past)> {
        let now = unix();
        let offset = self.app.platform.local_offset(now);
        let today = (now + i64::from(offset) * 60).div_euclid(86_400);
        let mut past: BTreeMap<String, Past> = load(&self.app, PAST);
        let mut ledger = self.state().ledger.clone();
        ledger.touch(now);
        (0..count)
            .rev()
            .map(|back| {
                let day = days::text(today - back);
                let known = past.remove(&day).filter(|_| back > 0);
                let d = known.unwrap_or_else(|| {
                    if back < KEPT_DAYS {
                        ledger.day(&day, offset).into()
                    } else {
                        Past::default()
                    }
                });
                (day, d)
            })
            .collect()
    }
}

fn me(app: &AppHandle) -> Arc<Focus> {
    app.state::<Arc<Focus>>().inner().clone()
}

/// Another app came to the front: count its time, and stop it for a question when the user wanted that.
pub fn front_changed(app: &AppHandle, pid: i32) {
    let f = me(app);
    if !f.active() {
        return;
    }
    let Some(id) = f.app.platform.app_of(&[pid]) else { return };
    f.hear(Kind::Front(id.clone()));
    // Changing apps is a sign of life that need not wait for the next look.
    if !f.is_away() {
        f.hear(Kind::Active);
    }
    let ask = {
        let mut s = f.state();
        let name = s.guard.apps.iter().find(|(a, _)| *a == id).map(|(_, n)| n.clone());
        let free = s.allowed.get(&id).is_some_and(|until| *until > Instant::now());
        match name.filter(|_| s.guard.on && !free && !NEVER_STOPPED.contains(&id.as_str())) {
            Some(name) => {
                let window = f.app.platform.windows_of(&id).ok().and_then(|l| l.into_iter().next()).map(|w| w.id);
                let held = Held { app_id: id, name, window, code: code() };
                s.held = Some(held.clone());
                Some(held)
            }
            None => None,
        }
    };
    if let Some(h) = ask {
        // Only put out of sight. Nothing is closed, and the user can always say "open anyway".
        if let Some(w) = &h.window {
            let _ = f.app.platform.hide_app(w, true);
        }
        f.app.bus.publish("focus.held", None, held_view(Some(&h)));
        let _ = slide::show(app, Some("challenge"), true);
    }
}

/// Asks before one of our own launch paths opens an app the user wanted to be slowed down for. True means: not now.
pub fn asks_first(app: &AppHandle, id: &str) -> bool {
    let Some(f) = app.try_state::<Arc<Focus>>().map(|f| f.inner().clone()) else { return false };
    if !f.active() || NEVER_STOPPED.contains(&id) {
        return false;
    }
    let held = {
        let mut s = f.state();
        let free = s.allowed.get(id).is_some_and(|until| *until > Instant::now());
        let name = s.guard.apps.iter().find(|(a, _)| a == id).map(|(_, n)| n.clone());
        let Some(name) = name.filter(|_| s.guard.on && !free) else { return false };
        let held = Held { app_id: id.to_owned(), name, window: None, code: code() };
        s.held = Some(held.clone());
        held
    };
    f.app.bus.publish("focus.held", None, held_view(Some(&held)));
    let _ = slide::show(app, Some("challenge"), true);
    true
}

fn held_view(h: Option<&Held>) -> Value {
    json!(h.map(|h| json!({ "appId": h.app_id, "name": h.name, "code": h.code })))
}

/// Notices when the user is away. Looks every half minute, and only while time is being counted.
pub fn refresh(app: &AppHandle) {
    let f = me(app);
    let turn = f.watching.fetch_add(1, Ordering::SeqCst) + 1;
    if !(f.active() && f.state().usage.on) {
        f.state().ledger.hear(Event { at_unix: unix(), kind: Kind::Stopped });
        f.keep();
        return;
    }
    if let Ok(Some(w)) = f.app.platform.foreground_window() {
        f.hear(Kind::Front(w.app_id));
    }
    std::thread::spawn(move || {
        let mut away = false;
        let mut rounds = 0u32;
        while f.watching.load(Ordering::SeqCst) == turn {
            let now = f.is_away();
            if now != away {
                away = now;
                f.hear(if away { Kind::Idle } else { Kind::Active });
            }
            rounds += 1;
            if rounds.is_multiple_of(10) {
                f.keep();
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

pub fn presence_changed(app: &AppHandle, p: Presence) {
    let f = me(app);
    if p == Presence::Awake {
        app.state::<Arc<crate::progress::Progress>>().timer.wake();
        crate::pomodoro::wake(app);
        crate::alarm::wake(app);
    }
    if matches!(p, Presence::Awake | Presence::Unlocked) {
        let handle = app.clone();
        std::thread::spawn(move || crate::alarm::present(&handle));
    }
    if p == Presence::ClockSet {
        crate::pomodoro::wake(app);
        let now = unix();
        let mut s = f.state();
        if let Some((at, since)) = s.heard.filter(|_| s.usage.on) {
            let was = at + i64::try_from(since.elapsed().as_secs()).unwrap_or(0);
            s.ledger.clock_set(was, now);
        }
        s.heard = Some((now, Instant::now()));
        return;
    }
    if f.active() {
        f.hear(match p {
            Presence::Locked => Kind::Locked,
            Presence::Unlocked => Kind::Unlocked,
            Presence::Asleep => Kind::Asleep,
            Presence::Awake => Kind::Awake,
            Presence::ClockSet => return,
        });
    }
}

/// Seconds per app for each of the last days, oldest first. Empty unless the user has time counted.
pub fn history(app: &AppHandle, days: i64) -> Vec<Vec<(String, i64)>> {
    let f = me(app);
    let s = f.state();
    if !s.usage.on {
        return Vec::new();
    }
    let now = unix();
    let offset = f.app.platform.local_offset(now);
    let today = (now + i64::from(offset) * 60).div_euclid(86_400);
    (0..days).rev().map(|back| s.ledger.day(&days::text(today - back), offset).apps).collect()
}

/// At the end of the run: what has been counted is kept, and nothing runs on in the meantime.
pub fn stop(app: &AppHandle) {
    let f = me(app);
    f.watching.fetch_add(1, Ordering::SeqCst);
    f.state().ledger.hear(Event { at_unix: unix(), kind: Kind::Stopped });
    f.keep();
}

// ---- small things kept here -----------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
enum Size {
    #[serde(rename = "1x1")]
    Small,
    #[serde(rename = "2x1")]
    Wide,
    #[serde(rename = "2x2")]
    Large,
}

/// Bodies are checked here, so nothing unreadable gets into the store.
fn checked(kind: &str, body: Value) -> AppResult<Value> {
    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Note {
        text: String,
        /// Identifier of a project the note belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pinned: bool,
    }
    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Check {
        title: String,
        done: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        /// "YYYY-MM-DD", when it has to be done by a day.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        due: Option<String>,
    }
    let bad = || AppError::invalid("입력한 내용을 확인하세요.");
    let known = |p: &Option<String>| p.as_ref().is_none_or(|p| !p.is_empty() && p.len() <= 120);
    let short = |s: &str| !s.trim().is_empty() && s.chars().count() <= 200;
    let out = match kind {
        "note" => {
            let n: Note = parse_args(body)?;
            if !known(&n.project) {
                return Err(bad());
            }
            if n.text.chars().count() > LONGEST {
                return Err(AppError::invalid("메모는 10만 자까지 저장할 수 있습니다."));
            }
            serde_json::to_value(n)
        }
        "check" => {
            let c: Check = parse_args(body)?;
            if !short(&c.title) || !known(&c.project) {
                return Err(bad());
            }
            if let Some(due) = &c.due {
                days::check(due)?;
            }
            serde_json::to_value(c)
        }
        "habit" => {
            let h: habits::Habit = parse_args(body)?;
            if !short(&h.title) || !h.weekdays.contains(&true) {
                return Err(AppError::invalid("습관 이름을 입력하고 요일을 하나 이상 선택하세요."));
            }
            serde_json::to_value(h)
        }
        "day" => {
            let d: days::Day = parse_args(body)?;
            if !short(&d.title) || d.zone.as_ref().is_some_and(|z| z.is_empty() || z.len() > 60) {
                return Err(bad());
            }
            days::next(&d, &d.date)?;
            serde_json::to_value(d)
        }
        "event" => {
            let e: Appointment = parse_args(body)?;
            if !short(&e.title) || e.title.chars().any(char::is_control) || e.unix(0).is_none() {
                return Err(AppError::invalid("일정의 이름, 날짜, 시간을 확인하세요."));
            }
            serde_json::to_value(e)
        }
        "alarm" => {
            let a: ol_timer::alarm::Alarm = parse_args(body)?;
            a.check()?;
            serde_json::to_value(a)
        }
        _ => return Err(bad()),
    };
    out.map_err(|_| bad())
}

/// Something the user wrote down here, in local time. Without a time it lasts the whole day.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Appointment {
    title: String,
    day: String,
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    end: Option<String>,
}
impl Appointment {
    /// Start and end in Unix seconds, `offset` minutes ahead of UTC. `None` when day or times make no sense.
    fn unix(&self, offset: i64) -> Option<(i64, i64)> {
        let day = days::Day {
            id: String::new(),
            title: String::new(),
            date: self.day.clone(),
            repeat: "none".into(),
            zone: None,
        };
        days::next(&day, &self.day).ok()?;
        let mut p = self.day.split('-').map(str::parse::<i64>);
        let (y, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
        let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
        let date =
            y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468;
        let clock = |t: &str| {
            let (h, m) = t.split_once(':')?;
            let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
            ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 3600 + m * 60)
        };
        let start = match &self.start {
            Some(t) => clock(t)?,
            None if self.end.is_some() => return None,
            None => 0,
        };
        let end = match &self.end {
            Some(t) => clock(t).filter(|e| *e >= start)?,
            None => start,
        };
        let zero = date * 86_400 - offset * 60;
        Some((zero + start, zero + end))
    }
}

fn list(app: &App, kind: &str) -> AppResult<Vec<(String, Value, String)>> {
    let rows = app.store().items(kind, false)?;
    Ok(rows.into_iter().filter_map(|r| Some((r.id, serde_json::from_str(&r.body).ok()?, r.updated_at))).collect())
}

fn note_is_empty(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["text"].as_str().map(|t| t.trim().is_empty()))
        .unwrap_or(false)
}

fn note_value(row: ol_storage::NoteRow) -> Option<Value> {
    let mut body: Value = serde_json::from_str(&row.body).ok()?;
    let o = body.as_object_mut()?;
    o.insert("id".into(), json!(row.id));
    o.insert("createdAt".into(), json!(row.created_at));
    o.insert("updatedAt".into(), json!(row.updated_at));
    o.entry("pinned").or_insert_with(|| json!(false));
    if let Some(at) = row.deleted_at {
        o.insert("deletedAt".into(), json!(at));
    }
    Some(body)
}

fn note_list(app: &App, query: Option<&str>, deleted: bool) -> AppResult<Vec<Value>> {
    let _ = app.store().purge_expired_notes(NOTE_KEEP_DAYS);
    let mut items: Vec<Value> = app.store().notes(deleted)?.into_iter().filter_map(note_value).collect();
    if !deleted {
        items.sort_by_key(|v| !v["pinned"].as_bool().unwrap_or(false));
    }
    if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
        let texts: Vec<(String, String)> = items
            .iter()
            .map(|v| {
                (v["id"].as_str().unwrap_or_default().to_owned(), v["text"].as_str().unwrap_or_default().to_owned())
            })
            .collect();
        let hits = notes::search(&texts, q);
        items.retain(|v| hits.contains(&v["id"].as_str().unwrap_or_default().to_owned()));
        items.sort_by_key(|v| {
            let id = v["id"].as_str().unwrap_or_default();
            hits.iter().position(|x| x == id)
        });
    }
    Ok(items)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Calendar {
    name: String,
    path: PathBuf,
}

fn schedule(app: &App, connected: &Connected, feeds: &Arc<Feeds>, from: &str, to: &str) -> Value {
    let files: Vec<Calendar> = load(app, CALENDARS);
    let mut events = Vec::new();
    let mut problems = Vec::new();
    for c in &files {
        let small = std::fs::metadata(&c.path).is_ok_and(|m| m.len() <= 5_000_000);
        let text = if small { std::fs::read_to_string(&c.path).ok() } else { None };
        match text.map(|t| ics::events(&t, from, to, |at| app.platform.local_offset(at))) {
            Some(Ok(l)) => events.extend(l),
            _ => problems.push(c.name.clone()),
        }
    }
    match connected.events(from, to) {
        Ok(l) => events.extend(l),
        Err(_) => problems.push("맥 캘린더".to_owned()),
    }
    let (theirs, links, bad) = feeds.events(from, to);
    events.extend(theirs);
    problems.extend(bad);
    for (id, body, _) in list(app, "event").unwrap_or_default() {
        let Ok(e) = serde_json::from_value::<Appointment>(body) else { continue };
        if e.day.as_str() < from || e.day.as_str() > to {
            continue;
        }
        // The offset of that very day, summer time included.
        let Some((guess, _)) = e.unix(0) else { continue };
        let Some((start, end)) = e.unix(i64::from(app.platform.local_offset(guess))) else { continue };
        let all_day = e.start.is_none();
        events.push(ics::Event {
            uid: id,
            title: e.title,
            location: String::new(),
            start_unix: (!all_day).then_some(start),
            end_unix: (!all_day).then_some(end),
            all_day,
            day: e.day,
            partial: false,
        });
    }
    events.sort_by(|a, b| (&a.day, !a.all_day, a.start_unix).cmp(&(&b.day, !b.all_day, b.start_unix)));
    let events: Vec<Value> = events
        .into_iter()
        .map(|e| {
            let own = e.uid.starts_with("event-") || connected.made_here(&e.uid);
            let mut v = json!(e);
            v["own"] = json!(own);
            v
        })
        .collect();
    json!({ "calendars": files.iter().map(|c| &c.name).collect::<Vec<_>>(), "links": links, "events": events, "unreadable": problems })
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Focus), ..spec };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }

    let h = handle.clone();
    r.register(on(read("items.list")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            kind: String,
            today: String,
            query: Option<String>,
            #[serde(default)]
            deleted: bool,
        }
        let Args { kind, today, query, deleted } = parse_args(args)?;
        let f = me(&h);
        if kind == "note" {
            return Ok(json!(note_list(&f.app, query.as_deref(), deleted)?));
        }
        if deleted {
            return Err(AppError::invalid("지원하지 않는 요청입니다."));
        }
        let rows = list(&f.app, &kind)?;
        let mut out: Vec<Value> = Vec::new();
        for (id, mut body, updated) in rows {
            if let Some(o) = body.as_object_mut() {
                o.insert("id".into(), json!(id));
                o.insert("updatedAt".into(), json!(updated));
            }
            match kind.as_str() {
                "day" => {
                    let d: days::Day = parse_args(strip(&body, &id))?;
                    if let Ok((next, left)) = days::next(&d, &today) {
                        body["next"] = json!(next);
                        body["left"] = json!(left);
                    }
                }
                "habit" => {
                    let x: habits::Habit = parse_args(strip(&body, &id))?;
                    body["streak"] = json!(habits::streak(&x, &today));
                    body["week"] = json!(habits::week(&x, &today));
                    body["doneToday"] = json!(x.done.contains(&today));
                }
                _ => {}
            }
            out.push(body);
        }
        if kind == "day" {
            // What is over goes to the end, the rest by nearness.
            out.sort_by_key(|d| {
                let left = d["left"].as_i64().unwrap_or(i64::MAX);
                (left < 0, left.abs())
            });
        }
        Ok(json!(out))
    });

    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(write("items.put")) }, move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            kind: String,
            id: Option<String>,
            body: Value,
        }
        let Args { kind, id, mut body } = parse_args(args)?;
        let f = me(&h);
        let id = id.unwrap_or_else(|| format!("{kind}-{}", ctx.request_id));
        if matches!(kind.as_str(), "day" | "habit") {
            body["id"] = json!(id);
        }
        let body = checked(&kind, body)?;
        f.app.store().put_item(&id, &kind, &body.to_string())?;
        f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": kind }));
        Ok(json!(id))
    });
    let h = handle.clone();
    r.register(on(write("items.delete")), move |ctx, args| {
        let id = parse_args::<ById>(args)?.id;
        let f = me(&h);
        let kind = f.app.store().set_item_deleted(&id, true)?;
        f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": kind }));
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("items.restore")), move |ctx, args| {
        let id = parse_args::<ById>(args)?.id;
        let f = me(&h);
        let kind = f.app.store().set_item_deleted(&id, false)?;
        f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": kind }));
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("items.erase")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            id: String,
            #[serde(default)]
            only_empty: bool,
            #[serde(default)]
            only_deleted: bool,
        }
        let Args { id, only_empty, only_deleted } = parse_args(args)?;
        if !only_empty && !only_deleted {
            return Err(AppError::invalid("영구 삭제 조건을 확인하세요."));
        }
        let f = me(&h);
        let Some((body, deleted_at)) = f.app.store().note_body(&id)? else {
            return Ok(json!({ "removed": false }));
        };
        if only_deleted && deleted_at.is_none() {
            return Err(AppError::new(ErrorCode::Conflict, "최근 삭제의 메모만 영구 삭제할 수 있습니다."));
        }
        if only_empty && !note_is_empty(&body) {
            return Ok(json!({ "removed": false }));
        }
        let removed = f.app.store().remove_note_permanently(&id, only_deleted)?;
        if removed {
            f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": "note" }));
        }
        Ok(json!({ "removed": removed }))
    });
    let h = handle.clone();
    r.register(on(write("notes.clear_deleted")), move |ctx, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        let removed = f.app.store().clear_deleted_notes()?;
        if removed > 0 {
            f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": "note" }));
        }
        Ok(json!({ "removed": removed }))
    });
    let h = handle.clone();
    r.register(on(write("items.order")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            kind: String,
            ids: Vec<String>,
        }
        let Args { kind, ids } = parse_args(args)?;
        let f = me(&h);
        f.app.store().order_items(&kind, &ids)?;
        f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": kind }));
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("notes.export")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        let all = list(&f.app, "note")?;
        let text: Vec<String> =
            all.iter().map(|(_, b, at)| format!("{}\n\n({at})", b["text"].as_str().unwrap_or_default())).collect();
        let picked = rfd::FileDialog::new().set_title("메모 내보내기").set_file_name("메모.txt").save_file();
        let Some(path) = picked else { return Ok(json!({ "saved": false })) };
        ol_file::output::Place::chosen(&path).write(text.join("\n\n---\n\n").as_bytes())?;
        Ok(json!({ "saved": true, "count": all.len() }))
    });

    r.register(on(read("calc.run")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            text: String,
        }
        let text = parse_args::<Args>(args)?.text;
        if let Ok((v, from, to)) = units::parse(&text) {
            let out = units::convert(v, from, to)?;
            let sign = |id: &str| units::list().iter().find(|u| u.id == id).map_or_else(|| id.to_owned(), |u| u.symbol.to_string());
            return Ok(json!({ "value": calc::show(out), "unit": sign(to), "from": format!("{} {}", calc::show(v), sign(from)) }));
        }
        Ok(json!({ "value": calc::show(calc::evaluate(&text)?), "unit": null, "from": null }))
    });

    let h = handle.clone();
    r.register(on(read("focus.today")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            today: String,
            tomorrow: String,
            /// The last day whose appointments are wanted, instead of tomorrow. At most a month ahead.
            until: Option<String>,
        }
        let Args { today, tomorrow, until } = parse_args(args)?;
        let last = until.unwrap_or(tomorrow);
        if !(0..=31).contains(&days::between(&today, &last)?) {
            return Err(AppError::invalid("기간이 올바르지 않습니다."));
        }
        let f = me(&h);
        let connected = h.state::<Arc<Connected>>().inner().clone();
        let feeds = h.state::<Arc<Feeds>>().inner().clone();
        let offset = f.app.platform.local_offset(unix());
        let usage = {
            let s = f.state();
            s.usage.on.then(|| {
                // Count up to this moment, not to the last change.
                let mut l = s.ledger.clone();
                l.touch(unix());
                let mut d = l.day(&today, offset);
                d.apps.sort_by_key(|(_, seconds)| std::cmp::Reverse(*seconds));
                d
            })
        };
        let names: HashMap<String, String> = if usage.is_some() {
            f.app.platform.list_apps().unwrap_or_default().into_iter().map(|a| (a.id, a.name)).collect()
        } else {
            HashMap::new()
        };
        let usage = usage.map(|d| {
            let apps: Vec<Value> = d
                .apps
                .iter()
                .map(|(id, s)| json!({ "id": id, "name": names.get(id).unwrap_or(id), "seconds": s }))
                .collect();
            json!({ "apps": apps, "total": d.total, "longestBreak": d.longest_break, "hours": d.hours })
        });
        let layout: Value =
            f.app.store().setting(LAYOUT)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        let s = f.state();
        Ok(json!({
            "layout": layout,
            "battery": f.app.platform.battery(),
            "schedule": schedule(&f.app, &connected, &feeds, &today, &last),
            "agenda": connected.view(),
            "usage": usage,
            "usageOn": s.usage.on,
            "excluded": s.usage.excluded,
            "usageKeep": s.usage.keep,
            "guard": s.guard,
            "held": held_view(s.held.as_ref()),
        }))
    });
    let h = handle.clone();
    r.register(on(write("focus.layout")), move |_, args| {
        #[derive(Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Place {
            id: String,
            /// How many columns and rows it takes.
            size: Size,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            widgets: Vec<Place>,
        }
        let w = parse_args::<Args>(args)?.widgets;
        let unique: std::collections::HashSet<_> = w.iter().map(|p| &p.id).collect();
        if w.len() > 40 || unique.len() != w.len() || w.iter().any(|p| p.id.len() > 40) {
            return Err(AppError::invalid("카드 배치를 저장하지 못했습니다."));
        }
        let f = me(&h);
        save(&f.app, LAYOUT, &w)?;
        chosen(&f.app);
        Ok(Value::Null)
    });

    let h = handle.clone();
    // A new appointment goes to the calendar of the system when that is connected, and stays here otherwise.
    r.register(on(write("agenda.add")), move |ctx, args| {
        let mut body = args;
        if let Some(o) = body.as_object_mut() {
            o.retain(|_, v| !v.is_null());
        }
        let body = checked("event", body)?;
        let f = me(&h);
        let connected = h.state::<Arc<Connected>>();
        if !connected.has_calendar() {
            let id = format!("event-{}", ctx.request_id);
            f.app.store().put_item(&id, "event", &body.to_string())?;
            f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": "event" }));
            return Ok(json!({ "id": id, "calendar": false }));
        }
        let a: Appointment = parse_args(body)?;
        let offset = |at| i64::from(f.app.platform.local_offset(at));
        let odd = || AppError::invalid("일정의 이름, 날짜, 시간을 확인하세요.");
        let (guess, _) = a.unix(0).ok_or_else(odd)?;
        let (start, end) = a.unix(offset(guess)).ok_or_else(odd)?;
        // The calendar shows nothing for an appointment without a length, so one without an end lasts an hour.
        let end = if a.start.is_some() && a.end.is_none() { start + 3600 } else { end };
        let id = connected.add(a.title.trim(), a.start.is_none(), start, end)?;
        f.app.bus.publish("agenda.changed", Some(ctx.request_id), connected.view());
        Ok(json!({ "id": id, "calendar": true }))
    });
    let h = handle.clone();
    r.register(on(write("agenda.remove")), move |ctx, args| {
        let id = parse_args::<ById>(args)?.id;
        let f = me(&h);
        if id.starts_with(crate::agenda::MARK) {
            let connected = h.state::<Arc<Connected>>();
            connected.remove(&id)?;
            f.app.bus.publish("agenda.changed", Some(ctx.request_id), connected.view());
        } else {
            let kind = f.app.store().set_item_deleted(&id, true)?;
            f.app.bus.publish("items.changed", Some(ctx.request_id), json!({ "kind": kind }));
        }
        Ok(Value::Null)
    });

    let h = handle.clone();
    r.register(on(write("calendar.add")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        let picked = rfd::FileDialog::new().set_title("일정 파일(.ics) 선택").add_filter("일정", &["ics"]).pick_file();
        let Some(path) = picked else { return Ok(json!({ "added": false })) };
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut all: Vec<Calendar> = load(&f.app, CALENDARS);
        all.retain(|c| c.path != path);
        all.push(Calendar { name, path });
        save(&f.app, CALENDARS, &all)?;
        chosen(&f.app);
        Ok(json!({ "added": true }))
    });
    let h = handle.clone();
    r.register(on(write("calendar.remove")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            index: usize,
        }
        let i = parse_args::<Args>(args)?.index;
        let f = me(&h);
        let mut all: Vec<Calendar> = load(&f.app, CALENDARS);
        if i < all.len() {
            all.remove(i);
        }
        save(&f.app, CALENDARS, &all)?;
        chosen(&f.app);
        Ok(Value::Null)
    });

    // Google Calendar and others, read from the private address they give out.
    let h = handle.clone();
    r.register(on(write("calendar.link")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            address: String,
        }
        let v = h.state::<Arc<Feeds>>().link(ctx.request_id, &parse_args::<Args>(args)?.address)?;
        chosen(&me(&h).app);
        Ok(v)
    });
    let h = handle.clone();
    r.register(on(write("calendar.unlink")), move |_, args| {
        h.state::<Arc<Feeds>>().unlink(&parse_args::<ById>(args)?.id)?;
        chosen(&me(&h).app);
        Ok(Value::Null)
    });

    // Weather: nothing is asked for until the user names a place; then at most every half hour.
    let h = handle.clone();
    r.register(on(write("weather.place")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// Empty switches weather off and forgets the place.
            name: String,
        }
        let name = parse_args::<Args>(args)?.name;
        let f = me(&h);
        if name.trim().is_empty() {
            save(&f.app, WEATHER, &Option::<(weather::Place, Option<weather::Weather>)>::None)?;
            chosen(&f.app);
            return Ok(Value::Null);
        }
        let place = weather::find(&name, |url| f.app.platform.fetch(url))?;
        let w = weather::read_forecast(&place, &f.app.platform.fetch(&weather::forecast_url(&place))?, unix())?;
        save(&f.app, WEATHER, &Some((place, Some(w.clone()))))?;
        chosen(&f.app);
        Ok(json!({ "weather": w, "old": false }))
    });
    let h = handle.clone();
    r.register(on(read("weather.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        let saved: Option<(weather::Place, Option<weather::Weather>)> = load(&f.app, WEATHER);
        let Some((mut place, mut last)) = saved else { return Ok(Value::Null) };
        // An earlier version may have taken a village of the same name for the city.
        if let Some(right) = ol_focus::cities::known(&place.name).filter(|p| *p != place) {
            (place, last) = (right, None);
        }
        if let Some(w) = last.as_ref().filter(|w| unix() - w.at_unix < 1800) {
            return Ok(json!({ "weather": w, "old": false }));
        }
        let fresh = f
            .app
            .platform
            .fetch(&weather::forecast_url(&place))
            .and_then(|b| weather::read_forecast(&place, &b, unix()));
        match (fresh, last) {
            (Ok(w), _) => {
                save(&f.app, WEATHER, &Some((place, Some(w.clone()))))?;
                Ok(json!({ "weather": w, "old": false }))
            }
            // Offline: the last answer, plainly marked as such.
            (Err(_), Some(w)) => Ok(json!({ "weather": w, "old": true })),
            (Err(e), None) => Err(e),
        }
    });

    // ---- the pause before distracting apps
    let h = handle.clone();
    r.register(on(write("guard.set")), move |_, args| {
        let g: GuardPrefs = parse_args(args)?;
        if g.apps.len() > 50 || !(1..=240).contains(&g.minutes) {
            return Err(AppError::invalid("앱은 50개까지, 시간은 1분에서 4시간까지 정할 수 있습니다."));
        }
        if let Some((_, name)) = g.apps.iter().find(|(id, _)| NEVER_STOPPED.contains(&id.as_str())) {
            return Err(AppError::invalid(format!("{name} 앱은 급할 때 필요할 수 있어 추가할 수 없습니다.")));
        }
        let f = me(&h);
        save(&f.app, GUARD, &g)?;
        let mut s = f.state();
        s.guard = g.clone();
        s.allowed.clear();
        Ok(json!(g))
    });
    let h = handle.clone();
    r.register(on(write("guard.answer")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
        enum Args {
            Code { code: String },
            Anyway {},
            Leave {},
        }
        let a: Args = parse_args(args)?;
        let f = me(&h);
        let held = {
            let mut s = f.state();
            let held =
                s.held.clone().ok_or_else(|| AppError::new(ErrorCode::NotFound, "확인을 기다리는 앱이 없습니다."))?;
            if let Args::Code { code } = &a {
                if *code != held.code {
                    return Err(AppError::invalid("숫자가 다릅니다. 다시 입력하세요."));
                }
            }
            if !matches!(a, Args::Leave {}) {
                let until = Instant::now() + Duration::from_secs(u64::from(s.guard.minutes) * 60);
                s.allowed.insert(held.app_id.clone(), until);
            }
            s.held = None;
            held
        };
        slide::hide(&h)?;
        if !matches!(a, Args::Leave {}) {
            if let Some(w) = &held.window {
                let _ = f.app.platform.hide_app(w, false);
            }
            f.app.platform.launch_app(&held.app_id)?;
        }
        Ok(Value::Null)
    });

    // ---- time in apps
    let h = handle.clone();
    r.register(on(write("usage.set")), move |_, args| {
        let u: UsagePrefs = parse_args(args)?;
        if u.excluded.len() > 200 || !(1..=3660).contains(&u.keep) {
            return Err(AppError::invalid("제외할 앱이나 보관 기간이 올바르지 않습니다."));
        }
        let f = me(&h);
        save(&f.app, USAGE, &u)?;
        {
            let mut s = f.state();
            s.ledger.excluded = u.excluded.iter().cloned().collect();
            s.usage = u;
        }
        refresh(&h);
        chosen(&f.app);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(read("usage.report")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            days: i64,
        }
        let Args { days } = parse_args(args)?;
        if !(1..=366).contains(&days) {
            return Err(AppError::invalid("기간이 올바르지 않습니다."));
        }
        let f = me(&h);
        let all = f.report(days);
        let names: HashMap<String, String> =
            f.app.platform.list_apps().unwrap_or_default().into_iter().map(|a| (a.id, a.name)).collect();
        let mut apps: HashMap<String, i64> = HashMap::new();
        for (id, seconds) in all.iter().flat_map(|(_, d)| &d.apps) {
            *apps.entry(id.clone()).or_default() += seconds;
        }
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_by_key(|(_, seconds)| std::cmp::Reverse(*seconds));
        let apps: Vec<Value> = apps
            .iter()
            .take(12)
            .map(|(id, s)| json!({ "id": id, "name": names.get(id).unwrap_or(id), "seconds": s }))
            .collect();
        let rows: Vec<Value> = all
            .iter()
            .map(|(day, d)| json!({ "day": day, "total": d.total, "longestBreak": d.longest_break, "hours": d.hours }))
            .collect();
        Ok(json!({ "days": rows, "apps": apps }))
    });
    let h = handle.clone();
    r.register(on(write("usage.clear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = me(&h);
        save(&f.app, PAST, &BTreeMap::<String, Past>::new())?;
        {
            let mut s = f.state();
            s.ledger = Ledger::default();
            let excluded = s.usage.excluded.clone();
            s.ledger.excluded = excluded.into_iter().collect();
        }
        f.keep();
        refresh(&h);
        Ok(Value::Null)
    });
}

/// Without what the list adds, so the stored form can be read back strictly.
fn strip(body: &Value, id: &str) -> Value {
    let mut b = body.clone();
    if let Some(o) = b.as_object_mut() {
        o.remove("updatedAt");
        o.insert("id".into(), json!(id));
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_keep_a_year() {
        let u: UsagePrefs = serde_json::from_str(r#"{"on":true,"excluded":["a"]}"#).unwrap();
        assert!(u.on && u.keep == 366 && UsagePrefs::default().keep == 366);
    }

    #[test]
    fn appointments_in_local_time() {
        let at = |day: &str, start: Option<&str>, end: Option<&str>| {
            Appointment { title: "x".into(), day: day.into(), start: start.map(Into::into), end: end.map(Into::into) }
                .unix(540)
        };
        assert_eq!(at("2026-12-25", Some("09:30"), Some("10:00")), Some((1_798_158_600, 1_798_160_400)));
        assert_eq!(at("1970-01-01", Some("09:00"), None), Some((0, 0)));
        assert_eq!(at("2028-02-29", None, None).map(|(a, _)| (a + 32_400) % 86_400), Some(0));
        for (day, start, end) in [
            ("2026-02-30", None, None),
            ("2026-12-25", Some("24:00"), None),
            ("2026-12-25", Some("10:00"), Some("09:00")),
            ("2026-12-25", None, Some("09:00")),
            ("x", None, None),
        ] {
            assert_eq!(at(day, start, end), None);
        }
    }
    #[test]
    fn only_well_formed_items_are_kept() {
        assert!(checked("note", json!({ "text": "안녕" })).is_ok());
        assert!(checked("check", json!({ "title": "우유", "done": false })).is_ok());
        assert!(
            checked("day", json!({ "id": "a", "title": "생일", "date": "2026-02-29", "repeat": "yearly" })).is_err()
        );
        assert!(checked("day", json!({ "id": "a", "title": "생일", "date": "2028-02-29", "repeat": "yearly" })).is_ok());
        for (k, v) in [
            ("note", json!({ "text": "a", "extra": 1 })),
            ("check", json!({ "title": "  ", "done": false })),
            ("script", json!({})),
            ("note", json!({ "text": "가".repeat(LONGEST + 1) })),
        ] {
            assert!(checked(k, v).is_err(), "{k}");
        }
    }

    #[test]
    fn codes_are_four_digits_and_change() {
        let a: std::collections::HashSet<String> = (0..20).map(|_| code()).collect();
        assert!(a.len() > 10 && a.iter().all(|c| c.len() == 4 && c.bytes().all(|b| b.is_ascii_digit())));
    }

    #[test]
    fn pinned_note_is_optional_and_backward_compatible() {
        let plain = checked("note", json!({ "text": "안녕" })).unwrap();
        assert!(plain.get("pinned").is_none());
        let pinned = checked("note", json!({ "text": "고정", "pinned": true })).unwrap();
        assert_eq!(pinned["pinned"], json!(true));
        let row = ol_storage::NoteRow {
            id: "note-1".into(),
            body: r#"{"text":"예전 메모"}"#.into(),
            created_at: "2026-12-01T00:00:00Z".into(),
            updated_at: "2026-12-02T00:00:00Z".into(),
            deleted_at: None,
        };
        let v = note_value(row).unwrap();
        assert_eq!(v["pinned"], json!(false));
        assert_eq!(v["createdAt"], json!("2026-12-01T00:00:00Z"));
        assert_eq!(v["updatedAt"], json!("2026-12-02T00:00:00Z"));
        assert!(v.get("deletedAt").is_none());
        assert!(note_is_empty(r#"{"text":"  \n\t "}"#));
        assert!(!note_is_empty(r#"{"text":"내용"}"#));
    }
}
