//! Alarms: a time of the day, on certain weekdays or once. When the next one is due is worked out from local time each
//! time it is asked, so a changed clock, another time zone or the end of summer time cannot leave an old answer behind.

use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};

const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alarm {
    /// `HH:MM`
    pub time: String,
    #[serde(default)]
    pub label: String,
    /// Monday first. None chosen: once, at the next such time.
    pub weekdays: [bool; 7],
    pub on: bool,
    /// "YYYY-MM-DD": once, on that day and no other. Means nothing beside weekdays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

/// Days since 1970 of a "YYYY-MM-DD" that exists.
fn day_number(s: &str) -> Option<i64> {
    let mut p = s.split('-');
    let mut take = |len: usize| {
        let t = p.next().filter(|t| t.len() == len && t.bytes().all(|b| b.is_ascii_digit()))?;
        t.parse::<i64>().ok()
    };
    let (year, month, day) = (take(4)?, take(2)?, take(2)?);
    if p.next().is_some() || !(1970..=2200).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    (day <= last).then_some(y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468)
}

impl Alarm {
    fn minutes(&self) -> Option<i64> {
        let (h, m) = self.time.split_once(':')?;
        let two =
            |s: &str| (s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<i64>().ok()).flatten();
        let (h, m) = (two(h)?, two(m)?);
        ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
    }
    pub fn check(&self) -> AppResult<()> {
        let short = self.label.chars().count() <= 60 && !self.label.chars().any(char::is_control);
        let day = self.date.as_deref().is_none_or(|d| self.once() && day_number(d).is_some());
        if self.minutes().is_some() && short && day {
            Ok(())
        } else {
            Err(AppError::invalid("알람 시간을 확인하고, 이름은 60자 이내로 입력하세요."))
        }
    }
    pub fn once(&self) -> bool {
        !self.weekdays.contains(&true)
    }
    /// The first time it is due after `after`, in Unix seconds. `offset` tells how many minutes local time is ahead of
    /// UTC at a moment. Nothing while it is off.
    pub fn next(&self, after: i64, offset: &dyn Fn(i64) -> i64) -> Option<i64> {
        let minutes = self.minutes().filter(|_| self.on)?;
        let only = match self.date.as_deref().filter(|_| self.once()) {
            Some(d) => Some(day_number(d)?),
            None => None,
        };
        let today = (after + offset(after) * 60).div_euclid(DAY);
        // Eight days, because today's time may already be over.
        let days = only.map_or(today..=today + 8, |d| d..=d);
        days.into_iter().find_map(|day| {
            // The first of January 1970 was a Thursday.
            let weekday = (day + 3).rem_euclid(7) as usize;
            if !self.once() && !self.weekdays[weekday] {
                return None;
            }
            let local = day * DAY + minutes * 60;
            // The offset of that moment, not of this one: they differ when summer time begins or ends in between.
            let guess = local - offset(after) * 60;
            let mut at = local - offset(guess) * 60;
            if at + offset(at) * 60 != local {
                // The clocks skip that time: later than asked, never earlier.
                at = at.max(guess);
            }
            (at > after).then_some(at)
        })
    }
    /// The last time it was due after `seen` and not later than `now`.
    pub fn passed(&self, seen: i64, now: i64, offset: &dyn Fn(i64) -> i64) -> Option<i64> {
        let mut last = None;
        let mut at = seen;
        while let Some(t) = self.next(at, offset).filter(|t| *t <= now) {
            last = Some(t);
            at = t;
            if self.once() {
                break;
            }
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Seoul, without summer time.
    fn seoul(_: i64) -> i64 {
        540
    }
    fn alarm(time: &str, days: &[usize]) -> Alarm {
        let weekdays = std::array::from_fn(|i| days.contains(&i));
        Alarm { time: time.into(), label: String::new(), weekdays, on: true, date: None }
    }
    /// Friday, 25 December 2026, 07:00 in Seoul.
    const FRIDAY_7: i64 = 1_798_149_600;

    #[test]
    fn once_means_the_next_such_time_today_or_tomorrow() {
        assert_eq!(alarm("07:30", &[]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 1800));
        assert_eq!(alarm("06:30", &[]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + DAY - 1800));
        // Exactly now is over.
        assert_eq!(alarm("07:00", &[]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + DAY));
    }
    #[test]
    fn weekdays_count_from_monday() {
        assert_eq!(alarm("07:30", &[4]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 1800));
        assert_eq!(alarm("06:30", &[4]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 7 * DAY - 1800));
        assert_eq!(alarm("07:30", &[0]).next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 3 * DAY + 1800));
    }
    #[test]
    fn it_rings_at_the_same_local_time_after_the_clocks_change() {
        // Berlin goes from +60 to +120 on 28 March 2027 at 01:00 UTC.
        let change = 1_806_195_600;
        let berlin = move |t: i64| if t < change { 60 } else { 120 };
        // Saturday 20:00 local time, asked for 07:00: Sunday 05:00 UTC, not 06:00.
        let evening = change - 6 * 3600;
        assert_eq!(alarm("07:00", &[]).next(evening, &berlin), Some(change + 4 * 3600));
    }
    #[test]
    fn a_time_the_clocks_skip_comes_later_and_one_they_repeat_comes_once() {
        // Berlin has no 02:30 on 28 March 2027: it rings at 03:30, not at 01:30.
        let change = 1_806_195_600;
        let berlin = move |t: i64| if t < change { 60 } else { 120 };
        assert_eq!(alarm("02:30", &[]).next(change - 6 * 3600, &berlin), Some(change + 1800));
        // On 31 October it has two of them, one hour apart.
        let back = 1_824_944_400;
        let berlin = move |t: i64| if t < back { 120 } else { 60 };
        let first = alarm("02:30", &[]).next(back - 6 * 3600, &berlin).unwrap();
        assert_eq!(first, back - 1800);
        assert_eq!(alarm("02:30", &[]).next(first, &berlin), Some(first + 25 * 3600));
    }
    #[test]
    fn what_came_and_went_during_sleep_is_found_once() {
        let a = alarm("07:30", &[0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(a.passed(FRIDAY_7, FRIDAY_7 + 60, &seoul), None);
        assert_eq!(a.passed(FRIDAY_7, FRIDAY_7 + 3 * DAY, &seoul), Some(FRIDAY_7 + 2 * DAY + 1800));
        assert_eq!(a.passed(FRIDAY_7 + 1800, FRIDAY_7 + 1900, &seoul), None);
        let once = alarm("07:30", &[]);
        assert_eq!(once.passed(FRIDAY_7, FRIDAY_7 + 3 * DAY, &seoul), Some(FRIDAY_7 + 1800));
    }
    #[test]
    fn off_never_rings_and_nonsense_is_refused() {
        assert_eq!(Alarm { on: false, ..alarm("07:30", &[]) }.next(FRIDAY_7, &seoul), None);
        for t in ["24:00", "7:30", "07:60", "0730", "", "-1:00", "07:3a"] {
            assert!(alarm(t, &[]).check().is_err(), "{t}");
        }
        assert!(Alarm { label: "가".repeat(61), ..alarm("07:30", &[]) }.check().is_err());
        assert!(alarm("00:00", &[]).check().is_ok());
    }

    #[test]
    fn monday_midnight_belongs_to_the_new_week_only_once() {
        let monday = FRIDAY_7 + 3 * DAY - 7 * 3600;
        let a = alarm("00:00", &[0]);
        assert_eq!(a.passed(monday - 1, monday, &seoul), Some(monday));
        assert_eq!(a.passed(monday, monday + 1, &seoul), None);
        assert_eq!(a.passed(monday, monday - 1, &seoul), None);
        assert_eq!(a.next(monday, &seoul), Some(monday + 7 * DAY));
    }

    #[test]
    fn one_day_means_that_day_only() {
        let on = |date: &str, time: &str| Alarm { date: Some(date.into()), ..alarm(time, &[]) };
        // Asked on Friday the 25th: Monday, although the same time comes tomorrow.
        assert_eq!(on("2026-12-28", "07:30").next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 3 * DAY + 1800));
        assert_eq!(on("2026-12-25", "06:30").next(FRIDAY_7, &seoul), None);
        let far = on("2027-03-01", "07:00");
        assert_eq!(far.next(FRIDAY_7, &seoul), Some(FRIDAY_7 + 66 * DAY));
        assert_eq!(far.passed(FRIDAY_7, FRIDAY_7 + 67 * DAY, &seoul), Some(FRIDAY_7 + 66 * DAY));
        assert!(on("2028-02-29", "07:00").check().is_ok());
        for d in ["2027-02-29", "2027-13-01", "27-01-01", "", "2027-01-01-01"] {
            assert!(on(d, "07:00").check().is_err(), "{d}");
        }
        // A day and weekdays do not go together.
        assert!(Alarm { date: Some("2026-12-28".into()), ..alarm("07:30", &[0]) }.check().is_err());
        // What was kept before there were days is still read, and written the same.
        let old = r#"{"time":"07:30","label":"","weekdays":[false,false,false,false,false,false,false],"on":true}"#;
        assert_eq!(serde_json::to_string(&serde_json::from_str::<Alarm>(old).unwrap()).unwrap(), old);
    }

    #[test]
    fn alarm_fields_require_two_digits() {
        for time in ["+7:00", "07:-0", "07:+5"] {
            assert!(alarm(time, &[]).check().is_err(), "{time}");
        }
    }
}
