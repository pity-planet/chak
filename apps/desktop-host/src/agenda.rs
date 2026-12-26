//! The calendar and the reminders of the system on the "today" page. Off until the person connects them here, and then
//! the system asks as well. What is read is shown and nothing of it is kept.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use crate::focus::day_text;
use ol_core::agenda::{Access, Agenda, Appointment, Reminder, What};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_focus::ics;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const PREFS: &str = "focus_agenda";
/// Marks what comes from the calendar of the system.
pub const MARK: &str = "mac-";
/// So many of the appointments made here can be taken out again.
const REMEMBERED: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    calendar: bool,
    reminders: bool,
    /// Identifiers of the appointments made here: only those may be removed here.
    made: Vec<String>,
}
impl Prefs {
    fn wants(&mut self, what: What) -> &mut bool {
        match what {
            What::Calendar => &mut self.calendar,
            What::Reminders => &mut self.reminders,
        }
    }
}

pub struct Connected {
    app: Arc<App>,
    os: Option<Arc<dyn Agenda>>,
    prefs: Mutex<Prefs>,
    asking: Mutex<Vec<What>>,
    watching: AtomicBool,
    news: AtomicU64,
}

impl Connected {
    pub fn new(app: &Arc<App>) -> Self {
        // A demo or a test never comes near the person's own calendar.
        #[cfg(feature = "selftest")]
        let os = if app.demo { Some(fake::shared() as Arc<dyn Agenda>) } else { app.platform.agenda() };
        #[cfg(not(feature = "selftest"))]
        let os = if app.demo { None } else { app.platform.agenda() };
        Self::with(app, os)
    }
    fn with(app: &Arc<App>, os: Option<Arc<dyn Agenda>>) -> Self {
        let prefs = app.store().setting(PREFS).ok().flatten().and_then(|s| serde_json::from_str(&s).ok());
        Self {
            app: app.clone(),
            os,
            prefs: Mutex::new(prefs.unwrap_or_default()),
            asking: Mutex::default(),
            watching: AtomicBool::new(false),
            news: AtomicU64::new(0),
        }
    }
    fn prefs(&self) -> MutexGuard<'_, Prefs> {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn asking(&self) -> MutexGuard<'_, Vec<What>> {
        self.asking.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change(&self, f: impl FnOnce(&mut Prefs)) -> AppResult<()> {
        let mut now = self.prefs();
        let mut next = now.clone();
        f(&mut next);
        let text = serde_json::to_string(&next).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        self.app.store().set_setting(PREFS, &text)?;
        *now = next;
        Ok(())
    }
    /// The system's list, when the person has connected it and the system agrees.
    fn on(&self, what: What) -> Option<&Arc<dyn Agenda>> {
        let wanted = *self.prefs().wants(what);
        self.os.as_ref().filter(|os| wanted && os.access(what) == Access::Granted)
    }
    fn need(&self, what: What) -> AppResult<&Arc<dyn Agenda>> {
        let off = || AppError::new(ErrorCode::Conflict, "먼저 연결하세요.");
        self.on(what).ok_or_else(off)
    }
    fn state(&self, what: What) -> Value {
        let Some(os) = &self.os else { return Value::Null };
        let wanted = *self.prefs().wants(what);
        json!(match os.access(what) {
            _ if self.asking().contains(&what) => "asking",
            _ if !wanted => "off",
            Access::Granted => "on",
            Access::Refused => "refused",
            Access::Open => "off",
        })
    }
    pub fn view(&self) -> Value {
        json!({ "calendar": self.state(What::Calendar), "reminders": self.state(What::Reminders) })
    }

    /// The appointments of some days in the form of those from a file, one for each day they last. `Err` when the
    /// calendar is connected and does not answer.
    pub fn events(&self, from: &str, to: &str) -> AppResult<Vec<ics::Event>> {
        let Some(os) = self.on(What::Calendar) else { return Ok(Vec::new()) };
        let (Some(start), Some(end)) = (self.midnight(from), self.midnight(to)) else { return Ok(Vec::new()) };
        // The last day in whole. Twenty-five hours reach into the next one only where the clocks change.
        let found = os.appointments(start, end + 86_400)?;
        Ok(found.iter().flat_map(|a| self.days_of(a, from, to)).collect())
    }
    fn midnight(&self, day: &str) -> Option<i64> {
        crate::focus::at_local(&self.app, day, None)
    }
    fn days_of(&self, a: &Appointment, from: &str, to: &str) -> Vec<ics::Event> {
        let last = day_text(&self.app, (a.end_unix - 1).max(a.start_unix));
        let first = day_text(&self.app, a.start_unix);
        let mut out = Vec::new();
        let mut at = a.start_unix;
        // Long ones began before what is shown.
        if first.as_str() < from {
            at = self.midnight(from).unwrap_or(at);
        }
        while out.len() < 40 {
            let day = day_text(&self.app, at);
            if day > last || day.as_str() > to {
                break;
            }
            if day.as_str() >= from {
                // On the days after the first there is no hour at which it begins.
                let whole = a.all_day || day != first;
                out.push(ics::Event {
                    uid: format!("{MARK}{}", a.id),
                    title: a.title.clone(),
                    location: a.location.clone(),
                    start_unix: (!whole).then_some(a.start_unix),
                    end_unix: (!whole).then_some(a.end_unix),
                    all_day: whole,
                    day: day.clone(),
                    partial: false,
                });
            }
            // Noon of the next day, whatever the clocks do in between.
            at = self.midnight(&day).unwrap_or(at) + 36 * 3600;
        }
        out
    }
    pub fn made_here(&self, uid: &str) -> bool {
        uid.strip_prefix(MARK).is_some_and(|id| self.prefs().made.iter().any(|m| m == id))
    }
    pub fn has_calendar(&self) -> bool {
        self.on(What::Calendar).is_some()
    }

    /// Puts an appointment into the calendar of the system.
    pub fn add(&self, title: &str, all_day: bool, start_unix: i64, end_unix: i64) -> AppResult<String> {
        let a = Appointment {
            id: String::new(),
            title: title.to_owned(),
            location: String::new(),
            start_unix,
            end_unix,
            all_day,
        };
        let id = self.need(What::Calendar)?.add_appointment(&a)?;
        self.change(|p| {
            p.made.push(id.clone());
            let extra = p.made.len().saturating_sub(REMEMBERED);
            p.made.drain(..extra);
        })?;
        Ok(format!("{MARK}{id}"))
    }
    pub fn remove(&self, uid: &str) -> AppResult<()> {
        let id = uid.strip_prefix(MARK).unwrap_or(uid);
        if !self.made_here(uid) {
            return Err(AppError::new(ErrorCode::Conflict, "캘린더 앱에서 삭제하세요."));
        }
        self.need(What::Calendar)?.remove_appointment(id)?;
        self.change(|p| p.made.retain(|m| m != id))
    }
}

fn me(app: &AppHandle) -> Arc<Connected> {
    app.state::<Arc<Connected>>().inner().clone()
}

/// Hears from the system when something changed, once anything is connected. Nothing is looked up at intervals.
pub fn watch(app: &AppHandle) {
    let c = me(app);
    let any = {
        let p = c.prefs();
        p.calendar || p.reminders
    };
    let Some(os) = c.os.clone().filter(|_| any && !c.watching.swap(true, Ordering::SeqCst)) else { return };
    os.watch(Arc::new(move || {
        // One change is told several times in a row.
        let turn = c.news.fetch_add(1, Ordering::SeqCst) + 1;
        let c = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            if c.news.load(Ordering::SeqCst) == turn {
                c.app.bus.publish("agenda.changed", None, c.view());
            }
        });
    }));
}

fn connect(app: &AppHandle, what: What, on: bool) -> AppResult<Value> {
    let c = me(app);
    let Some(os) = c.os.clone() else {
        return Err(AppError::unsupported("이 컴퓨터에서는 연결할 수 없습니다."));
    };
    if on && os.access(what) == Access::Open {
        {
            let mut asking = c.asking();
            if asking.contains(&what) {
                drop(asking);
                return Ok(c.view());
            }
            asking.push(what);
        }
        let (h, heard) = (app.clone(), c.clone());
        os.ask(
            what,
            Box::new(move |_| {
                heard.asking().retain(|w| *w != what);
                // A refusal is kept as a wish too: then the page can say so and lead to the settings.
                if let Err(e) = heard.change(|p| *p.wants(what) = true) {
                    eprintln!("agenda: {}", e.code.as_str());
                }
                watch(&h);
                heard.app.bus.publish("agenda.changed", None, heard.view());
            }),
        );
    } else {
        c.change(|p| *p.wants(what) = on)?;
        watch(app);
        c.app.bus.publish("agenda.changed", None, c.view());
    }
    Ok(c.view())
}

fn title(s: &str) -> AppResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 200 || s.chars().any(char::is_control) {
        return Err(AppError::invalid("이름을 200자 이내로 입력하세요."));
    }
    Ok(s.to_owned())
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Focus), ..spec };
    let h = handle.clone();
    r.register(on(write("agenda.connect")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            what: What,
            on: bool,
        }
        let a: Args = parse_args(args)?;
        connect(&h, a.what, a.on)
    });

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }
    let changed = |h: &AppHandle| {
        let c = me(h);
        c.app.bus.publish("agenda.changed", None, c.view());
    };
    let h = handle.clone();
    r.register(on(read("reminders.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let c = me(&h);
        let Some(os) = c.on(What::Reminders) else { return Ok(json!([])) };
        let mut all = os.reminders()?;
        // The nearest first, those without a day at the end.
        let key = |r: &Reminder| (r.day.is_none(), r.day.clone(), r.time.clone());
        all.sort_by_key(key);
        all.truncate(200);
        Ok(json!(all))
    });
    let h = handle.clone();
    r.register(on(write("reminders.add")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            title: String,
            day: Option<String>,
            time: Option<String>,
        }
        let a: Args = parse_args(args)?;
        let c = me(&h);
        if a.day.as_ref().is_some_and(|d| crate::focus::at_local(&c.app, d, a.time.as_deref()).is_none()) {
            return Err(AppError::invalid("날짜와 시간을 확인하세요."));
        }
        let time = a.time.filter(|_| a.day.is_some());
        let r = Reminder { id: String::new(), title: title(&a.title)?, day: a.day, time };
        let id = c.need(What::Reminders)?.add_reminder(&r)?;
        changed(&h);
        Ok(json!(id))
    });
    let h = handle.clone();
    r.register(on(write("reminders.tick")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            done: bool,
        }
        let a: Args = parse_args(args)?;
        me(&h).need(What::Reminders)?.tick_reminder(&a.id, a.done)?;
        changed(&h);
        Ok(Value::Null)
    });
    let h = handle.clone();
    // Only to take back what was just added here.
    r.register(on(write("reminders.remove")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        me(&h).need(What::Reminders)?.remove_reminder(&id)?;
        changed(&h);
        Ok(Value::Null)
    });
}

/// A calendar that exists only here, for tests.
#[cfg(any(test, feature = "selftest"))]
pub mod fake {
    use super::*;
    #[derive(Default)]
    pub struct State {
        pub refuse: bool,
        pub answered: Vec<(What, Access)>,
        pub appointments: Vec<Appointment>,
        pub reminders: Vec<(Reminder, bool)>,
        next: u32,
        listeners: Vec<Arc<dyn Fn() + Send + Sync>>,
    }
    #[derive(Default)]
    pub struct Fake(Mutex<State>);
    impl Fake {
        pub fn state(&self) -> MutexGuard<'_, State> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }
        /// As if something had been changed in another app.
        pub fn tell(&self) {
            let all = self.state().listeners.clone();
            all.iter().for_each(|l| l());
        }
        fn id(&self) -> String {
            let mut s = self.state();
            s.next += 1;
            format!("fake {}/x", s.next)
        }
    }
    #[cfg(feature = "selftest")]
    pub fn shared() -> Arc<Fake> {
        static ONE: std::sync::OnceLock<Arc<Fake>> = std::sync::OnceLock::new();
        ONE.get_or_init(Arc::default).clone()
    }

    fn gone() -> AppError {
        AppError::new(ErrorCode::NotFound, "이미 없는 항목입니다.")
    }
    impl Agenda for Fake {
        fn access(&self, what: What) -> Access {
            self.state().answered.iter().find(|a| a.0 == what).map_or(Access::Open, |a| a.1)
        }
        fn ask(&self, what: What, done: Box<dyn FnOnce(Access) + Send>) {
            let answer = if self.state().refuse { Access::Refused } else { Access::Granted };
            self.state().answered.push((what, answer));
            done(answer);
        }
        fn appointments(&self, from: i64, to: i64) -> AppResult<Vec<Appointment>> {
            let s = self.state();
            Ok(s.appointments.iter().filter(|a| a.start_unix < to && a.end_unix >= from).cloned().collect())
        }
        fn add_appointment(&self, a: &Appointment) -> AppResult<String> {
            let id = self.id();
            self.state().appointments.push(Appointment { id: id.clone(), ..a.clone() });
            self.tell();
            Ok(id)
        }
        fn remove_appointment(&self, id: &str) -> AppResult<()> {
            let mut s = self.state();
            let before = s.appointments.len();
            s.appointments.retain(|a| a.id != id);
            if s.appointments.len() == before {
                return Err(gone());
            }
            drop(s);
            self.tell();
            Ok(())
        }
        fn reminders(&self) -> AppResult<Vec<Reminder>> {
            Ok(self.state().reminders.iter().filter(|r| !r.1).map(|r| r.0.clone()).collect())
        }
        fn add_reminder(&self, r: &Reminder) -> AppResult<String> {
            let id = self.id();
            self.state().reminders.push((Reminder { id: id.clone(), ..r.clone() }, false));
            Ok(id)
        }
        fn tick_reminder(&self, id: &str, done: bool) -> AppResult<()> {
            self.state().reminders.iter_mut().find(|r| r.0.id == id).ok_or_else(gone)?.1 = done;
            Ok(())
        }
        fn remove_reminder(&self, id: &str) -> AppResult<()> {
            self.state().reminders.retain(|r| r.0.id != id);
            Ok(())
        }
        fn watch(&self, listener: Arc<dyn Fn() + Send + Sync>) {
            self.state().listeners.push(listener);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Seoul;
    impl ol_core::PlatformAdapter for Seoul {
        fn os_name(&self) -> &'static str {
            "test"
        }
        fn capabilities(&self) -> Vec<ol_core::CapabilityInfo> {
            Vec::new()
        }
        fn local_offset(&self, _: i64) -> i32 {
            540
        }
    }
    fn connected(prefs: &str) -> (Connected, Arc<fake::Fake>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = ol_storage::Store::open(dir.path()).unwrap();
        store.set_setting(PREFS, prefs).unwrap();
        let app = Arc::new(App::new(store, Arc::new(Seoul), true, false).unwrap());
        let os = Arc::new(fake::Fake::default());
        (Connected::with(&app, Some(os.clone())), os, dir)
    }
    /// Friday, 25 December 2026, 00:00 in Seoul.
    const FRIDAY: i64 = 1_798_124_400;
    fn made(id: &str, from: i64, to: i64, all_day: bool) -> Appointment {
        Appointment {
            id: id.into(),
            title: id.into(),
            location: String::new(),
            start_unix: from,
            end_unix: to,
            all_day,
        }
    }

    #[test]
    fn nothing_is_read_before_it_was_wanted_and_allowed() {
        let (c, os, _dir) = connected("{}");
        os.state().appointments.push(made("a", FRIDAY + 3600, FRIDAY + 7200, false));
        os.state().answered.push((What::Calendar, Access::Granted));
        assert_eq!(c.view()["calendar"], "off");
        assert!(c.events("2026-12-25", "2026-12-26").unwrap().is_empty());
        assert_eq!(c.add("x", false, FRIDAY, FRIDAY).unwrap_err().code, ErrorCode::Conflict);
        c.change(|p| p.calendar = true).unwrap();
        assert_eq!(c.view()["calendar"], "on");
        assert_eq!(c.events("2026-12-25", "2026-12-26").unwrap().len(), 1);
        // Taken away in the settings of the system: said, and nothing is read.
        os.state().answered[0].1 = Access::Refused;
        assert_eq!(c.view()["calendar"], "refused");
        assert!(c.events("2026-12-25", "2026-12-26").unwrap().is_empty());
    }

    #[test]
    fn long_appointments_stand_on_each_of_their_days() {
        let (c, os, _dir) = connected(r#"{"calendar":true}"#);
        os.state().answered.push((What::Calendar, Access::Granted));
        let day = 86_400;
        os.state().appointments.extend([
            made("trip", FRIDAY - 2 * day, FRIDAY + 2 * day - 1, true),
            made("night", FRIDAY + 23 * 3600, FRIDAY + 25 * 3600, false),
            // Ends at midnight: not on the next day too.
            made("late", FRIDAY + 23 * 3600, FRIDAY + day, false),
            made("point", FRIDAY + 9 * 3600, FRIDAY + 9 * 3600, false),
        ]);
        let all = c.events("2026-12-25", "2026-12-27").unwrap();
        let of = |id: &str| all.iter().filter(|e| e.title == id).map(|e| (&e.day[8..], e.all_day)).collect::<Vec<_>>();
        assert_eq!(of("trip"), [("25", true), ("26", true)]);
        assert_eq!(of("night"), [("25", false), ("26", true)]);
        assert_eq!(of("late"), [("25", false)]);
        assert_eq!(of("point"), [("25", false)]);
    }

    #[test]
    fn only_what_was_made_here_can_be_removed_here() {
        let (c, os, _dir) = connected(r#"{"calendar":true}"#);
        os.state().answered.push((What::Calendar, Access::Granted));
        os.state().appointments.push(made("a", FRIDAY, FRIDAY, false));
        assert!(c.remove("mac-a").is_err() && !c.made_here("mac-a"));
        let id = c.add("회의", false, FRIDAY, FRIDAY + 3600).unwrap();
        assert!(c.made_here(&id));
        c.remove(&id).unwrap();
        assert_eq!(os.state().appointments.len(), 1);
        assert!(!c.made_here(&id));
    }
}
