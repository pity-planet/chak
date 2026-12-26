//! The calendar and the reminders the operating system keeps for the person. Nothing here is asked for before the person
//! wanted it, and a test never reads the real ones: it puts a fake behind this trait.

use crate::AppResult;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Calendar,
    Reminders,
}

/// What the system says about our right to it. Asking for this never shows a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// The person has not been asked yet.
    Open,
    Granted,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appointment {
    pub id: String,
    pub title: String,
    pub location: String,
    pub start_unix: i64,
    pub end_unix: i64,
    pub all_day: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub title: String,
    /// Local calendar day, "YYYY-MM-DD".
    pub day: Option<String>,
    /// "HH:MM", when it is due at a time of that day.
    pub time: Option<String>,
}

/// Every method may be called from any thread and may take a moment.
pub trait Agenda: Send + Sync {
    fn access(&self, what: What) -> Access;
    /// Lets the system ask the person. Comes back at once; `done` hears the answer.
    fn ask(&self, what: What, done: Box<dyn FnOnce(Access) + Send>);
    /// What touches the time from `from` to `to`, in Unix seconds.
    fn appointments(&self, from: i64, to: i64) -> AppResult<Vec<Appointment>>;
    /// Goes to the calendar the person has chosen for new ones. Returns its identifier.
    fn add_appointment(&self, a: &Appointment) -> AppResult<String>;
    fn remove_appointment(&self, id: &str) -> AppResult<()>;
    /// All that are not done.
    fn reminders(&self) -> AppResult<Vec<Reminder>>;
    fn add_reminder(&self, r: &Reminder) -> AppResult<String>;
    fn tick_reminder(&self, id: &str, done: bool) -> AppResult<()>;
    fn remove_reminder(&self, id: &str) -> AppResult<()>;
    /// Hears that something changed, here or in another app.
    fn watch(&self, listener: Arc<dyn Fn() + Send + Sync>);
}
