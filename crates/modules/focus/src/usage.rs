use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Kind {
    Front(String),
    Idle,
    Active,
    Locked,
    Unlocked,
    Asleep,
    Awake,
    Stopped,
}
pub use Kind::*;
pub type EventKind = Kind;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub at_unix: i64,
    pub kind: Kind,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Ledger {
    pub excluded: BTreeSet<String>,
    events: Vec<Event>,
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Day {
    pub apps: Vec<(String, i64)>,
    pub total: i64,
    pub longest_break: i64,
    /// Seconds in each hour of the day.
    pub hours: [i64; 24],
}
impl Ledger {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn hear(&mut self, e: Event) {
        if self.events.last().is_none_or(|p| p.at_unix <= e.at_unix) {
            self.events.push(e)
        }
    }
    /// The clock was set while `front` was in use. `was` is what it would have shown without that, `now` what it shows.
    /// Time counted so far is kept; the jump itself counts for nothing.
    pub fn clock_set(&mut self, was: i64, now: i64) {
        let front = self.events.iter().rev().find_map(|e| match &e.kind {
            Front(id) => Some(Front(id.clone())),
            _ => None,
        });
        let running = !matches!(self.events.last().map(|e| &e.kind), None | Some(Stopped));
        if running {
            let at = was.max(self.events.last().map_or(was, |e| e.at_unix));
            self.events.push(Event { at_unix: at, kind: Stopped });
        }
        // Set back: what now lies in the future is pressed together, so that later events are not refused.
        for e in self.events.iter_mut().rev().take_while(|e| e.at_unix > now) {
            e.at_unix = now;
        }
        if let Some(kind) = front.filter(|_| running) {
            self.events.push(Event { at_unix: now, kind });
        }
    }
    pub fn exclude(&mut self, ids: &[String]) {
        self.excluded = ids.iter().cloned().collect()
    }
    /// Ends the running interval at a moment without changing what goes on.
    pub fn touch(&mut self, at_unix: i64) {
        let kind = self.events.iter().rev().find_map(|e| match &e.kind {
            Front(id) => Some(Front(id.clone())),
            _ => None,
        });
        if let Some(kind) = kind.filter(|_| !matches!(self.events.last().map(|e| &e.kind), Some(Stopped))) {
            self.hear(Event { at_unix, kind });
        }
    }
    /// Forgets everything before a moment, except what is needed to know how things stood then.
    pub fn prune(&mut self, before: i64) {
        let old = self.events.iter().take_while(|e| e.at_unix < before).count();
        if old < 2 {
            return;
        }
        let mut kept: Vec<Event> = Vec::new();
        for e in self.events.drain(..old) {
            match e.kind {
                Stopped => kept.clear(),
                Front(_) => kept.retain(|k| !matches!(k.kind, Front(_))),
                _ => {}
            }
            kept.push(Event { at_unix: before, ..e });
        }
        self.events.splice(0..0, kept);
    }
    pub fn snapshot(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    pub fn restore(snapshot: &str) -> AppResult<Self> {
        let ledger: Self = serde_json::from_str(snapshot).map_err(|_| invalid())?;
        if !ledger.events.is_sorted_by_key(|e| e.at_unix) {
            return Err(invalid());
        }
        Ok(ledger)
    }
    /// Only intervals closed by an event contribute time.
    pub fn day(&self, date: &str, offset_minutes: i32) -> Day {
        let Ok(d) = days::Date::parse(date) else { return Day::default() };
        let start = d.num() * 86400 - i64::from(offset_minutes) * 60;
        let (mut app, mut flags, mut pause) = (None, 0, 0);
        let mut day = Day::default();
        let mut apps = BTreeMap::new();
        for (e, next) in self.events.iter().zip(self.events.iter().skip(1)) {
            match &e.kind {
                Front(id) => app = Some(id),
                Idle => flags |= 1,
                Active => flags &= !1,
                Locked => flags |= 2,
                Unlocked => flags &= !2,
                Asleep => flags |= 4,
                Awake => flags &= !4,
                Stopped => {
                    app = None;
                    flags = 0;
                    pause = 0
                }
            }
            let a = e.at_unix.max(start);
            let b = next.at_unix.min(start + 86400);
            if b <= a {
                continue;
            }
            if flags != 0 {
                pause += b - a;
                day.longest_break = day.longest_break.max(pause)
            } else {
                pause = 0;
                if let Some(id) = app.filter(|id| !self.excluded.contains(*id)) {
                    *apps.entry(id.clone()).or_default() += b - a;
                    day.total += b - a;
                    let mut at = a;
                    while at < b {
                        let hour = (at - start) / 3600;
                        let end = b.min(start + (hour + 1) * 3600);
                        if let Some(h) = usize::try_from(hour).ok().and_then(|h| day.hours.get_mut(h)) {
                            *h += end - at;
                        }
                        at = end;
                    }
                }
            }
        }
        day.apps = apps.into_iter().collect();
        day
    }
}
