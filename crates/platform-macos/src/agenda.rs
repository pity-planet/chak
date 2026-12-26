//! The person's calendar and reminders, through EventKit. macOS asks the person itself, and only after they wanted it.

use block2::RcBlock;
use objc2::available;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_event_kit::{
    EKAuthorizationStatus, EKCalendar, EKEntityType, EKEvent, EKEventStore, EKEventStoreChangedNotification,
    EKReminder, EKSpan,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateComponentUndefined, NSDateComponents, NSError, NSNotification, NSNotificationCenter,
    NSString,
};
use ol_core::agenda::{Access, Agenda, Appointment, Reminder, What};
use ol_core::{AppError, AppResult, ErrorCode};
use std::ptr::NonNull;
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The store of EventKit. It may be used from any thread, by one at a time.
struct Store(Option<Retained<EKEventStore>>);
// SAFETY: EventKit does not bind its store to a thread; the lock around it keeps two from using it at once.
unsafe impl Send for Store {}

pub struct MacAgenda(Mutex<Store>);

impl Default for MacAgenda {
    fn default() -> Self {
        Self(Mutex::new(Store(None)))
    }
}

fn entity(what: What) -> EKEntityType {
    match what {
        What::Calendar => EKEntityType::Event,
        What::Reminders => EKEntityType::Reminder,
    }
}

fn status(what: What) -> Access {
    // SAFETY: a status query without a prompt.
    match unsafe { EKEventStore::authorizationStatusForEntityType(entity(what)) } {
        EKAuthorizationStatus::NotDetermined => Access::Open,
        EKAuthorizationStatus::FullAccess => Access::Granted,
        // Writing only is not enough to show anything.
        _ => Access::Refused,
    }
}

fn failed(what: &str, e: &NSError) -> AppError {
    // Its text may hold names of the person's own things, so only the number is kept.
    eprintln!("eventkit: {what} {}", e.code());
    AppError::internal(format!("{what} 못했습니다."))
}
fn gone() -> AppError {
    AppError::new(ErrorCode::NotFound, "이미 없는 항목입니다.")
}
fn date(unix: i64) -> Retained<NSDate> {
    NSDate::dateWithTimeIntervalSince1970(unix as f64)
}
fn text(s: &NSString) -> String {
    s.to_string()
}

/// Day and time out of the parts of a date, which may lack any of them.
fn when(c: &NSDateComponents) -> (Option<String>, Option<String>) {
    let known = |n: isize| (n != NSDateComponentUndefined).then_some(n);
    let day = (|| Some(format!("{:04}-{:02}-{:02}", known(c.year())?, known(c.month())?, known(c.day())?)))();
    let time = (|| Some(format!("{:02}:{:02}", known(c.hour())?, known(c.minute()).unwrap_or(0))))();
    let time = time.filter(|_| day.is_some());
    (day, time)
}

/// The parts of a date out of day and time.
fn parts(day: &str, time: Option<&str>) -> Option<Retained<NSDateComponents>> {
    let mut d = day.split('-').map(str::parse::<isize>);
    let (y, m, n) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let c = NSDateComponents::new();
    c.setYear(y);
    c.setMonth(m);
    c.setDay(n);
    if let Some(t) = time {
        let (h, m) = t.split_once(':')?;
        c.setHour(h.parse().ok()?);
        c.setMinute(m.parse().ok()?);
    }
    Some(c)
}

impl MacAgenda {
    fn lock(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The store, made when it is first needed: making one already wakes the calendar service.
    fn with<T>(&self, what: What, f: impl FnOnce(&EKEventStore) -> AppResult<T>) -> AppResult<T> {
        if status(what) != Access::Granted {
            let name = if what == What::Calendar { "캘린더" } else { "미리 알림" };
            return Err(AppError::new(ErrorCode::PermissionDenied, format!("{name} 접근이 허용되지 않았습니다.")));
        }
        let mut s = self.lock();
        // SAFETY: plain construction.
        f(s.0.get_or_insert_with(|| unsafe { EKEventStore::new() }))
    }
    fn item(store: &EKEventStore, id: &str) -> AppResult<Retained<EKReminder>> {
        // SAFETY: a lookup by a string.
        let item = unsafe { store.calendarItemWithIdentifier(&NSString::from_str(id)) }.ok_or_else(gone)?;
        item.downcast::<EKReminder>().map_err(|_| gone())
    }
}

impl Agenda for MacAgenda {
    fn access(&self, what: What) -> Access {
        status(what)
    }

    fn ask(&self, what: What, done: Box<dyn FnOnce(Access) + Send>) {
        if status(what) != Access::Open {
            done(status(what));
            return;
        }
        // A store of its own: one made before the answer would go on seeing nothing.
        // SAFETY: plain construction.
        let store = unsafe { EKEventStore::new() };
        let keep = store.clone();
        let done = Mutex::new(Some(done));
        let heard = RcBlock::new(move |_: Bool, _: *mut NSError| {
            // The store has to live until the person has answered.
            let _ = &keep;
            if let Some(done) = done.lock().unwrap_or_else(PoisonError::into_inner).take() {
                done(status(what));
            }
        });
        let heard = RcBlock::as_ptr(&heard);
        // SAFETY: the block is copied by the framework and takes what the header says.
        unsafe {
            if available!(macos = 14.0) {
                match what {
                    What::Calendar => store.requestFullAccessToEventsWithCompletion(heard),
                    What::Reminders => store.requestFullAccessToRemindersWithCompletion(heard),
                }
            } else {
                #[allow(deprecated)]
                store.requestAccessToEntityType_completion(entity(what), heard);
            }
        }
    }

    fn appointments(&self, from: i64, to: i64) -> AppResult<Vec<Appointment>> {
        self.with(What::Calendar, |store| {
            // SAFETY: documented calls with live objects; without calendars all of them are meant.
            unsafe {
                let within = store.predicateForEventsWithStartDate_endDate_calendars(&date(from), &date(to), None);
                let found: Retained<NSArray<EKEvent>> = store.eventsMatchingPredicate(&within);
                Ok(found
                    .iter()
                    .map(|e| Appointment {
                        id: e.calendarItemIdentifier().to_string(),
                        title: text(&e.title()),
                        location: e.location().map(|l| text(&l)).unwrap_or_default(),
                        start_unix: e.startDate().timeIntervalSince1970() as i64,
                        end_unix: e.endDate().timeIntervalSince1970() as i64,
                        all_day: e.isAllDay(),
                    })
                    .collect())
            }
        })
    }

    fn add_appointment(&self, a: &Appointment) -> AppResult<String> {
        self.with(What::Calendar, |store| {
            // SAFETY: documented calls with live objects.
            unsafe {
                let home: Retained<EKCalendar> = store
                    .defaultCalendarForNewEvents()
                    .ok_or_else(|| AppError::new(ErrorCode::NotFound, "새 일정을 추가할 캘린더가 없습니다."))?;
                let e = EKEvent::eventWithEventStore(store);
                e.setTitle(Some(&NSString::from_str(&a.title)));
                e.setStartDate(Some(&date(a.start_unix)));
                e.setEndDate(Some(&date(a.end_unix)));
                e.setAllDay(a.all_day);
                e.setCalendar(Some(&home));
                store
                    .saveEvent_span_commit_error(&e, EKSpan::ThisEvent, true)
                    .map_err(|e| failed("일정을 추가하지", &e))?;
                Ok(e.calendarItemIdentifier().to_string())
            }
        })
    }

    fn remove_appointment(&self, id: &str) -> AppResult<()> {
        self.with(What::Calendar, |store| {
            // SAFETY: documented calls with live objects.
            unsafe {
                let e = store.calendarItemWithIdentifier(&NSString::from_str(id)).ok_or_else(gone)?;
                let e = e.downcast::<EKEvent>().map_err(|_| gone())?;
                store
                    .removeEvent_span_commit_error(&e, EKSpan::ThisEvent, true)
                    .map_err(|e| failed("일정을 삭제하지", &e))
            }
        })
    }

    fn reminders(&self) -> AppResult<Vec<Reminder>> {
        self.with(What::Reminders, |store| {
            let (tell, hear) = mpsc::channel();
            let block = RcBlock::new(move |found: *mut NSArray<EKReminder>| {
                // SAFETY: the framework hands over a live array, or none.
                let list = unsafe { found.as_ref() }.map(|l| {
                    l.iter()
                        .map(|r| {
                            // SAFETY: plain properties of a live object.
                            let (id, title, due) =
                                unsafe { (r.calendarItemIdentifier(), r.title(), r.dueDateComponents()) };
                            let (day, time) = due.map_or((None, None), |c| when(&c));
                            Reminder { id: id.to_string(), title: text(&title), day, time }
                        })
                        .collect::<Vec<_>>()
                });
                let _ = tell.send(list.unwrap_or_default());
            });
            // SAFETY: documented calls; the block is copied by the framework.
            unsafe {
                let open = store.predicateForIncompleteRemindersWithDueDateStarting_ending_calendars(None, None, None);
                store.fetchRemindersMatchingPredicate_completion(&open, &block);
            }
            hear.recv_timeout(Duration::from_secs(8))
                .map_err(|_| AppError::new(ErrorCode::Timeout, "미리 알림이 답하지 않습니다."))
        })
    }

    fn add_reminder(&self, r: &Reminder) -> AppResult<String> {
        self.with(What::Reminders, |store| {
            // SAFETY: documented calls with live objects.
            unsafe {
                let home = store
                    .defaultCalendarForNewReminders()
                    .ok_or_else(|| AppError::new(ErrorCode::NotFound, "새 할 일을 추가할 목록이 없습니다."))?;
                let item = EKReminder::reminderWithEventStore(store);
                item.setTitle(Some(&NSString::from_str(&r.title)));
                if let Some(day) = &r.day {
                    item.setDueDateComponents(parts(day, r.time.as_deref()).as_deref());
                }
                item.setCalendar(Some(&home));
                store.saveReminder_commit_error(&item, true).map_err(|e| failed("할 일을 추가하지", &e))?;
                Ok(item.calendarItemIdentifier().to_string())
            }
        })
    }

    fn tick_reminder(&self, id: &str, done: bool) -> AppResult<()> {
        self.with(What::Reminders, |store| {
            let item = Self::item(store, id)?;
            // SAFETY: documented calls with live objects.
            unsafe {
                item.setCompleted(done);
                store.saveReminder_commit_error(&item, true).map_err(|e| failed("할 일을 바꾸지", &e))
            }
        })
    }

    fn remove_reminder(&self, id: &str) -> AppResult<()> {
        self.with(What::Reminders, |store| {
            let item = Self::item(store, id)?;
            // SAFETY: documented calls with live objects.
            unsafe { store.removeReminder_commit_error(&item, true).map_err(|e| failed("할 일을 삭제하지", &e)) }
        })
    }

    fn watch(&self, listener: Arc<dyn Fn() + Send + Sync>) {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| listener());
        // SAFETY: a framework constant; the observer is meant to stay for as long as the app runs.
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(
                Some(EKEventStoreChangedNotification),
                None,
                None,
                &block,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_times_go_both_ways() {
        for (day, time) in [("2026-12-25", Some("07:05")), ("2027-01-01", None)] {
            let c = parts(day, time).unwrap();
            assert_eq!(when(&c), (Some(day.to_owned()), time.map(str::to_owned)));
        }
        assert!(parts("x", None).is_none() && parts("2026-12-25", Some("7")).is_none());
        // Only a time and no day: nothing that could be shown.
        let c = NSDateComponents::new();
        c.setHour(7);
        assert_eq!(when(&c), (None, None));
    }
}
