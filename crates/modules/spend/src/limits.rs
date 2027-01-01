//! How much of a plan is used: of its five hours and of its week. Only what the assistants themselves were told by
//! their servers counts; nothing is worked out from tokens.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Seconds.
const FIVE: i64 = 5 * 3600;
const WEEK: i64 = 7 * 86_400;
/// A figure older than this is shown with its age.
const FRESH: i64 = 15 * 60;
/// Resets that are this close belong to the same window.
const SAME: i64 = 120;

/// One window as it was at `at`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub used: f64,
    pub resets_at: Option<i64>,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub five: Option<Window>,
    pub week: Option<Window>,
}

/// What can be said about a window now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Standing {
    pub used: f64,
    /// `None` when the window has started anew since, or nobody said when it will.
    pub resets_at: Option<i64>,
    pub over: bool,
    /// Seconds since the figure came, when that is worth telling.
    pub age: Option<i64>,
}

impl Window {
    fn new(used: f64, resets_at: Option<i64>, at: i64) -> Option<Self> {
        used.is_finite().then(|| Self { used: used.clamp(0.0, 100.0), resets_at, at })
    }
    /// Without a word about the reset, a window cannot last longer than its length.
    fn end(&self, length: i64) -> i64 {
        self.resets_at.unwrap_or(self.at + length)
    }
    /// `used_at`: when the assistant is known to have answered last. After a reset that means a new window with an
    /// unknown figure, so nothing is said.
    fn standing(&self, length: i64, now: i64, used_at: Option<i64>) -> Option<Standing> {
        let end = self.end(length);
        if now >= end {
            let begun = used_at.is_some_and(|u| u >= end);
            return (!begun).then_some(Standing { used: 0.0, resets_at: None, over: true, age: None });
        }
        let age = Some(now - self.at).filter(|a| *a > FRESH);
        Some(Standing { used: self.used, resets_at: self.resets_at, over: false, age })
    }
}

impl Limits {
    pub fn is_empty(&self) -> bool {
        self.five.is_none() && self.week.is_none()
    }
    /// The five hours and the week as they stand now.
    pub fn standing(&self, now: i64, used_at: Option<i64>) -> [Option<Standing>; 2] {
        [(self.five, FIVE), (self.week, WEEK)].map(|(w, length)| w?.standing(length, now, used_at))
    }
    /// The newer figure of each window.
    pub fn newest(self, other: Self) -> Self {
        let pick = |a: Option<Window>, b: Option<Window>| match (a, b) {
            (Some(a), Some(b)) => Some(if b.at > a.at { b } else { a }),
            (a, b) => a.or(b),
        };
        Self { five: pick(self.five, other.five), week: pick(self.week, other.week) }
    }
    /// Takes in what a status line told. Several sessions may be open, and one that has been idle still tells its old
    /// figure: in the same window less than before is not news, unless what is known has become old itself.
    pub fn hear(self, news: Self) -> Self {
        let pick = |old: Option<Window>, new: Option<Window>| match (old, new) {
            (Some(o), Some(n)) => {
                let same = match (o.resets_at, n.resets_at) {
                    (Some(a), Some(b)) => (a - b).abs() <= SAME,
                    (a, b) => a == b,
                };
                Some(if same && n.used < o.used && n.at - o.at <= FRESH { o } else { n })
            }
            (o, n) => n.or(o),
        };
        Self { five: pick(self.five, news.five), week: pick(self.week, news.week) }
    }
    pub fn same_figures(&self, other: &Self) -> bool {
        let bare = |l: &Self| [l.five, l.week].map(|w| w.map(|w| (w.used, w.resets_at)));
        bare(self) == bare(other)
    }

    /// From `rate_limits` in what Claude Code hands to its status line. Everything else in there is left alone.
    pub fn from_status_line(message: &Value, at: i64) -> Self {
        let window = |name: &str| {
            let w = message.get("rate_limits")?.get(name)?;
            let resets = w.get("resets_at").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)));
            Window::new(w.get("used_percentage")?.as_f64()?, resets, at)
        };
        Self { five: window("five_hour"), week: window("seven_day") }
    }
}

#[derive(Deserialize)]
pub(crate) struct Codex {
    /// Plans carry other limits beside the one of the plan itself.
    #[serde(default)]
    limit_id: Option<String>,
    #[serde(default)]
    primary: Option<CodexWindow>,
    #[serde(default)]
    secondary: Option<CodexWindow>,
}
#[derive(Deserialize)]
struct CodexWindow {
    used_percent: f64,
    #[serde(default)]
    window_minutes: Option<i64>,
    #[serde(default)]
    resets_at: Option<i64>,
}
impl Codex {
    /// Which window is which is told by its length only. Older versions wrote a minute less.
    pub(crate) fn limits(self, at: i64) -> Option<Limits> {
        if self.limit_id.is_some_and(|id| id != "codex") {
            return None;
        }
        let mut l = Limits::default();
        for w in [self.primary, self.secondary].into_iter().flatten() {
            let place = match w.window_minutes {
                Some(299..=300) => &mut l.five,
                Some(10_079..=10_080) => &mut l.week,
                _ => continue,
            };
            *place = Window::new(w.used_percent, w.resets_at, at);
        }
        (!l.is_empty()).then_some(l)
    }
}

/// Claude Code notes beside an answer that was refused which limit is used up, also in the desktop app.
#[derive(Deserialize)]
struct Refused {
    timestamp: String,
    #[serde(rename = "quotaLimits")]
    quota: Quota,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quota {
    status: String,
    rate_limit_type: String,
    resets_at: i64,
}
pub(crate) fn refused(line: &str) -> Option<Limits> {
    if !line.contains("\"quotaLimits\"") {
        return None;
    }
    let r: Refused = serde_json::from_str(line).ok()?;
    let w = Window::new(100.0, Some(r.quota.resets_at), crate::unix(&r.timestamp)?);
    match (r.quota.status.as_str(), r.quota.rate_limit_type.as_str()) {
        ("rejected", "five_hour") => Some(Limits { five: w, week: None }),
        ("rejected", "seven_day") => Some(Limits { five: None, week: w }),
        _ => None,
    }
}
/// Work that was under way may still end a moment after a refusal. An answer later than that means the limit no longer
/// holds, for example in another account.
const AFTER: i64 = 120;
pub(crate) fn still_refused(l: Limits, used_at: Option<i64>) -> Limits {
    let holds = |w: &Window| used_at.is_none_or(|u| u <= w.at + AFTER);
    Limits { five: l.five.filter(holds), week: l.week.filter(holds) }
}

/// "2시간 10분 뒤에 초기화됩니다.".
pub fn until(seconds: i64) -> String {
    let m = (seconds + 59).div_euclid(60).max(1);
    let text = match (m / 60, m % 60) {
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    };
    format!("{text} 뒤에 초기화됩니다.")
}
/// "금요일 오후 3시에 초기화됩니다." of a time, by the clock of this computer.
pub fn on_day(at: i64, offset_minutes: i32) -> String {
    // The servers round to a second before or after the full minute.
    let local = (at + 30).div_euclid(60) + i64::from(offset_minutes);
    let (day, minute) = (local.div_euclid(1440), local.rem_euclid(1440));
    // The first of January 1970 was a Thursday.
    let name = ["목", "금", "토", "일", "월", "화", "수"][day.rem_euclid(7) as usize];
    let (h, m) = (minute / 60, minute % 60);
    let half = if h < 12 { "오전" } else { "오후" };
    let h = if h % 12 == 0 { 12 } else { h % 12 };
    let clock = if m == 0 { format!("{h}시") } else { format!("{h}:{m:02}") };
    format!("{name}요일 {half} {clock}에 초기화됩니다.")
}
/// "25분 전 기준".
pub fn since(seconds: i64) -> String {
    match seconds / 60 {
        m @ ..60 => format!("{m}분 전 기준"),
        m @ 60..1440 => format!("{}시간 전 기준", m / 60),
        m => format!("{}일 전 기준", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const NOW: i64 = 1_798_160_400;

    fn codex(v: Value) -> Option<Limits> {
        serde_json::from_value::<Codex>(v).unwrap().limits(NOW)
    }
    fn used(l: &Limits, now: i64) -> [Option<f64>; 2] {
        l.standing(now, None).map(|s| s.map(|s| s.used))
    }

    #[test]
    fn a_window_is_known_by_its_length() {
        let five = json!({ "used_percent": 23.0, "window_minutes": 300, "resets_at": NOW + 60 });
        let week = json!({ "used_percent": 93.0, "window_minutes": 10080, "resets_at": NOW + 600 });
        let l = codex(json!({ "limit_id": "codex", "primary": five, "secondary": week, "plan_type": "plus" })).unwrap();
        assert_eq!(used(&l, NOW), [Some(23.0), Some(93.0)]);
        assert_eq!(codex(json!({ "primary": week, "secondary": five })), Some(l));
        assert_eq!(used(&codex(json!({ "primary": week, "secondary": null })).unwrap(), NOW), [None, Some(93.0)]);
        assert_eq!(used(&codex(json!({ "secondary": five })).unwrap(), NOW), [Some(23.0), None]);
        // Another limit, none at all, one of another length and one of no length say nothing.
        assert_eq!(codex(json!({ "limit_id": "premium", "primary": five })), None);
        assert_eq!(codex(json!({ "limit_id": "codex", "primary": null, "secondary": null })), None);
        assert_eq!(codex(json!({ "primary": { "used_percent": 5, "window_minutes": 43200 } })), None);
        assert_eq!(codex(json!({ "primary": { "used_percent": 5 } })), None);
    }
    #[test]
    fn an_old_figure_is_never_the_present_one() {
        let w = |used, resets_at| Some(Window { used, resets_at, at: NOW });
        let l = Limits { five: w(47.0, Some(NOW + 3600)), week: w(91.0, None) };
        assert_eq!(l.standing(NOW + 900, None)[0].unwrap().age, None);
        assert_eq!(l.standing(NOW + 1500, None)[0].unwrap().age, Some(1500));
        let over = Standing { used: 0.0, resets_at: None, over: true, age: None };
        assert_eq!(l.standing(NOW + 3600, None)[0], Some(over));
        assert_eq!(l.standing(NOW + 3600, None)[1].unwrap().used, 91.0);
        // Nobody said when the week ends, but it cannot be longer than a week.
        assert_eq!(l.standing(NOW + WEEK, None)[1], Some(over));
        // Used again since the reset: how much, nobody told.
        assert_eq!(l.standing(NOW + 4000, Some(NOW + 3700))[0], None);
        assert_eq!(l.standing(NOW + 4000, Some(NOW + 3500))[0], Some(over));
    }
    #[test]
    fn a_status_line_gives_four_numbers() {
        for (key, expected) in [("five_hour", [Some(0.), None]), ("seven_day", [None, Some(0.)])] {
            let partial = json!({"rate_limits":{(key):{"used_percentage":0}}});
            assert_eq!(used(&Limits::from_status_line(&partial, NOW), NOW), expected);
        }
        let whole = json!({ "session_id": "x", "cwd": "/secret", "rate_limits": {
            "five_hour": { "used_percentage": 23.5, "resets_at": NOW + 60 },
            "seven_day": { "used_percentage": 41, "resets_at": NOW + 600 } } });
        let l = Limits::from_status_line(&whole, NOW);
        assert_eq!(l.five, Some(Window { used: 23.5, resets_at: Some(NOW + 60), at: NOW }));
        assert_eq!(l.week.unwrap().used, 41.0);
        assert!(!serde_json::to_string(&l).unwrap().contains("secret"));
        let week = json!({ "rate_limits": { "seven_day": { "used_percentage": 140 }, "five_hour": null } });
        assert_eq!(used(&Limits::from_status_line(&week, NOW), NOW), [None, Some(100.0)]);
        for nothing in [json!({}), json!(null), json!({ "rate_limits": { "five_hour": { "resets_at": 1 } } })] {
            assert!(Limits::from_status_line(&nothing, NOW).is_empty());
        }
    }
    #[test]
    fn an_idle_session_does_not_turn_the_figure_back() {
        let l = |used, resets, at| Limits { five: Some(Window { used, resets_at: Some(resets), at }), week: None };
        let known = l(50.0, NOW + 9000, NOW);
        assert_eq!(known.hear(l(30.0, NOW + 9001, NOW + 60)), known);
        assert_eq!(known.hear(l(60.0, NOW + 9000, NOW + 60)).five.unwrap().used, 60.0);
        // A new window begins low, and a figure that is old itself gives way.
        assert_eq!(known.hear(l(2.0, NOW + 27_000, NOW + 60)).five.unwrap().used, 2.0);
        assert_eq!(known.hear(l(30.0, NOW + 9000, NOW + 1000)).five.unwrap().used, 30.0);
        // What is missing stays as it was.
        assert_eq!(known.hear(Limits::default()), known);
    }
    #[test]
    fn a_refusal_is_a_full_window() {
        let line = |status: &str, kind: &str| {
            json!({ "type": "assistant", "timestamp": "2026-12-25T01:00:00.000Z", "message": { "content": "비밀" },
                "quotaLimits": { "status": status, "resetsAt": NOW + 3600, "rateLimitType": kind, "isUsingOverage": false } })
            .to_string()
        };
        let l = refused(&line("rejected", "five_hour")).unwrap();
        assert_eq!(l, Limits { five: Some(Window { used: 100.0, resets_at: Some(NOW + 3600), at: NOW }), week: None });
        assert!(refused(&line("rejected", "seven_day")).unwrap().week.is_some());
        assert_eq!(
            (refused(&line("allowed", "five_hour")), refused(&line("rejected", "seven_day_opus"))),
            (None, None)
        );
        // Words in a conversation are no figures.
        assert_eq!(refused(r#"{"timestamp":"2026-12-25T01:00:00Z","message":{"content":"\"quotaLimits\""}}"#), None);
        assert_eq!(still_refused(l, Some(NOW + 60)), l);
        assert!(still_refused(l, Some(NOW + 600)).is_empty());
    }
    #[test]
    fn times_people_can_read() {
        assert_eq!(until(7800), "2시간 10분 뒤에 초기화됩니다.");
        assert_eq!(
            [until(7200), until(30), until(0)],
            ["2시간 뒤에 초기화됩니다.", "1분 뒤에 초기화됩니다.", "1분 뒤에 초기화됩니다."]
        );
        // The 25th of December 2026, a Friday, ten in the morning in Seoul.
        assert_eq!(on_day(NOW, 540), "금요일 오전 10시에 초기화됩니다.");
        assert_eq!(on_day(NOW - 1, 540), "금요일 오전 10시에 초기화됩니다.");
        assert_eq!(on_day(NOW + 5 * 3600 + 1200, 540), "금요일 오후 3:20에 초기화됩니다.");
        assert_eq!(on_day(NOW + 14 * 3600, 540), "토요일 오전 12시에 초기화됩니다.");
        assert_eq!([since(1500), since(7300), since(200_000)], ["25분 전 기준", "2시간 전 기준", "2일 전 기준"]);
    }
}
