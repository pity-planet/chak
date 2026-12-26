//! Expand recurrences in wall time, then convert each occurrence independently.
use super::{days::*, *};
use std::collections::{HashMap, HashSet};
const DAY: i64 = 86400;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub uid: String,
    pub title: String,
    pub location: String,
    pub start_unix: Option<i64>,
    pub end_unix: Option<i64>,
    pub all_day: bool,
    pub day: String,
    pub partial: bool,
}

#[derive(Default)]
struct Props(Vec<(String, String, String)>);
impl Props {
    fn get(&self, key: &str) -> &str {
        self.0.iter().find(|p| p.0 == key).map_or("", |p| &p.2)
    }
    fn zone(&self, key: &str) -> &str {
        self.0.iter().find(|p| p.0 == key).map_or("", |p| &p.1)
    }
}
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(v) => out.push(v),
                None => out.push(c),
            }
        } else {
            out.push(c)
        }
    }
    out
}
fn number(s: &str) -> AppResult<i64> {
    s.parse().map_err(|_| invalid())
}
fn wall(s: &str) -> AppResult<i64> {
    let s = s.strip_suffix('Z').unwrap_or(s);
    if !matches!(s.len(), 8 | 15)
        || !s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'T' } else { b.is_ascii_digit() })
    {
        return Err(invalid());
    }
    let n = Date::parse(&format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..8]))?.num() * DAY;
    if s.len() == 8 {
        return Ok(n);
    }
    let (h, m, t) = (number(&s[9..11])?, number(&s[11..13])?, number(&s[13..])?);
    if h > 23 || m > 59 || t > 59 {
        return Err(invalid());
    }
    Ok(n + h * 3600 + m * 60 + t)
}
fn duration(s: &str) -> AppResult<i64> {
    let mut rest = s.strip_prefix('P').ok_or_else(invalid)?;
    let mut sum = 0i64;
    while !rest.is_empty() {
        if let Some(t) = rest.strip_prefix('T') {
            rest = t;
            continue;
        }
        let i = rest.find(|c: char| !c.is_ascii_digit()).ok_or_else(invalid)?;
        let scale = match rest.as_bytes().get(i) {
            Some(b'W') => 7 * DAY,
            Some(b'D') => DAY,
            Some(b'H') => 3600,
            Some(b'M') => 60,
            Some(b'S') => 1,
            _ => return Err(invalid()),
        };
        sum = number(&rest[..i])?.checked_mul(scale).and_then(|v| v.checked_add(sum)).ok_or_else(invalid)?;
        rest = &rest[i + 1..]
    }
    if sum > 0 && sum <= DAY * 110000 {
        Ok(sum)
    } else {
        Err(invalid())
    }
}
fn dow(s: &str) -> Option<usize> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|v| *v == s)
}
fn offset(s: &str) -> AppResult<i64> {
    let digits =
        s.get(1..).filter(|s| matches!(s.len(), 4 | 6) && s.bytes().all(|c| c.is_ascii_digit())).ok_or_else(invalid)?;
    let secs = number(&digits[..2])? * 3600
        + number(&digits[2..4])? * 60
        + if digits.len() == 6 { number(&digits[4..])? } else { 0 };
    Ok(if s.starts_with('-') { -secs } else { secs })
}
#[derive(Default)]
struct Zone {
    before: i64,
    changes: Vec<(i64, i64)>,
    partial: bool,
}
impl Zone {
    fn add(&mut self, p: &Props) -> AppResult<()> {
        let start = wall(p.get("DTSTART"))?;
        let to = offset(p.get("TZOFFSETTO"))?;
        if self.changes.is_empty() && !p.get("TZOFFSETFROM").is_empty() {
            self.before = offset(p.get("TZOFFSETFROM"))?
        }
        self.changes.push((start, to));
        for (_, _, r) in p.0.iter().filter(|p| p.0 == "RDATE") {
            for d in r.split(',') {
                self.changes.push((wall(d)?, to))
            }
        }
        let rule = p.get("RRULE");
        if rule.is_empty() {
            return Ok(());
        }
        let Date(year, mut m, mut d) = Date::at(start.div_euclid(DAY));
        let mut by = None;
        let mut until = i64::MAX;
        for part in rule.split(';') {
            match part.split_once('=') {
                Some(("FREQ", "YEARLY") | ("INTERVAL", "1")) => {}
                Some(("BYMONTH", v)) => m = number(v)?,
                Some(("BYMONTHDAY", v)) => d = number(v)?,
                Some(("UNTIL", v)) => until = wall(v)?,
                Some(("BYDAY", v)) if v.is_ascii() && v.len() >= 2 => {
                    let (n, w) = v.split_at(v.len() - 2);
                    by = Some((if n.is_empty() { 1 } else { number(n)? }, dow(w).ok_or_else(invalid)? as i64))
                }
                _ => self.partial = true,
            }
        }
        if !(1..=12).contains(&m) || !(-31..=31).contains(&d) {
            return Err(invalid());
        }
        for y in year..=2200 {
            let len = last(y, m);
            let day = if let Some((k, w)) = by {
                if !(-5..=5).contains(&k) || k == 0 {
                    return Err(invalid());
                }
                let anchor = if k > 0 { 1 } else { len };
                let diff = w - weekday(Date(y, m, anchor).num()) as i64;
                if k > 0 {
                    1 + diff.rem_euclid(7) + 7 * (k - 1)
                } else {
                    len - (-diff).rem_euclid(7) + 7 * (k + 1)
                }
            } else if d < 0 {
                len + d + 1
            } else {
                d
            };
            let at = Date(y, m, day).num() * DAY + start.rem_euclid(DAY);
            if (1..=len).contains(&day) && at > start && at <= until {
                self.changes.push((at, to))
            }
        }
        Ok(())
    }
}
type Zones = HashMap<String, Zone>;
fn read(text: &str) -> AppResult<(Vec<Props>, Zones)> {
    if text.len() > 5_000_000 {
        return Err(invalid());
    }
    let mut lines: Vec<String> = vec![];
    for line in text.lines() {
        if let Some(t) = line.strip_prefix([' ', '\t']) {
            lines.last_mut().ok_or_else(invalid)?.push_str(t)
        } else if !line.is_empty() {
            lines.push(line.into())
        }
    }
    let mut events = vec![];
    let mut zones = Zones::new();
    let mut zone = Zone::default();
    let mut id = String::new();
    let mut component = String::new();
    let mut props = Props::default();
    let mut nested = 0;
    for line in lines {
        let Some((head, value)) = line.split_once(':') else { continue };
        let mut fields = head.split(';');
        let key = fields.next().unwrap_or_default().to_ascii_uppercase();
        if key == "BEGIN" {
            if !component.is_empty() {
                nested += 1;
                continue;
            }
            match value {
                "VEVENT" | "STANDARD" | "DAYLIGHT" => component = value.into(),
                "VTIMEZONE" => {
                    id.clear();
                    zone = Zone::default()
                }
                _ => {}
            }
            continue;
        }
        if key == "END" {
            if nested > 0 {
                nested -= 1;
                continue;
            }
            if value == "VTIMEZONE" {
                zone.changes.sort_unstable();
                zones.insert(std::mem::take(&mut id), std::mem::take(&mut zone));
            } else if value == component {
                if value == "VEVENT" {
                    if events.len() >= 20000 {
                        return Err(invalid());
                    }
                    events.push(std::mem::take(&mut props))
                } else {
                    zone.add(&props)?;
                    props = Props::default()
                }
                component.clear()
            }
            continue;
        }
        if nested > 0 {
            continue;
        }
        if component.is_empty() {
            if key == "TZID" {
                id = value.into()
            }
            continue;
        }
        let tz = fields
            .find_map(|f| {
                f.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("TZID")).map(|(_, v)| v.trim_matches('"'))
            })
            .unwrap_or_default();
        props.0.push((key, tz.into(), value.into()))
    }
    Ok((events, zones))
}
struct Clock<'a> {
    zones: &'a Zones,
    local: &'a dyn Fn(i64) -> i32,
}
impl Clock<'_> {
    fn shift(&self, t: i64) -> i64 {
        i64::from((self.local)(t)) * 60
    }
    fn unix(&self, t: i64, z: &str) -> i64 {
        if z == "UTC" {
            return t;
        }
        if let Some(zone) = self.zones.get(z) {
            let i = zone.changes.partition_point(|(at, _)| *at <= t);
            return t - i.checked_sub(1).and_then(|j| zone.changes.get(j)).map_or(zone.before, |p| p.1);
        }
        let guess = t - self.shift(t);
        t - self.shift(guess)
    }
}
fn tz<'a>(v: &str, z: &'a str) -> &'a str {
    if v.ends_with('Z') || v.len() == 8 {
        "UTC"
    } else {
        z
    }
}
#[derive(Default)]
struct Rule<'a> {
    freq: &'a str,
    interval: i64,
    count: i64,
    until: i64,
    week: Vec<usize>,
    month: Vec<i64>,
    partial: bool,
}
impl<'a> Rule<'a> {
    fn parse(s: &'a str, z: &str, c: &Clock) -> AppResult<Self> {
        let mut r = Self { interval: 1, count: i64::MAX, until: i64::MAX, ..Self::default() };
        if s.is_empty() {
            r.count = 1;
            return Ok(r);
        }
        for part in s.split(';') {
            match part.split_once('=') {
                Some(("FREQ", v @ ("DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY"))) => r.freq = v,
                Some(("INTERVAL", v)) => r.interval = number(v)?,
                Some(("COUNT", v)) => r.count = number(v)?,
                Some(("UNTIL", v)) => r.until = c.unix(wall(v)? + if v.len() == 8 { DAY - 1 } else { 0 }, tz(v, z)),
                Some(("BYDAY", v)) => {
                    for w in v.split(',') {
                        if let Some(i) = dow(w) {
                            r.week.push(i)
                        } else {
                            r.partial = true
                        }
                    }
                }
                Some(("BYMONTHDAY", v)) => {
                    for d in v.split(',') {
                        let i = number(d)?;
                        if i == 0 || !(-31..=31).contains(&i) {
                            return Err(invalid());
                        }
                        r.month.push(i)
                    }
                }
                _ => r.partial = true,
            }
        }
        r.partial |= r.freq.is_empty() || (!r.week.is_empty() && r.freq != "WEEKLY");
        if r.interval < 1 || r.count < 1 {
            return Err(invalid());
        }
        Ok(r)
    }
    fn matches(&self, a: Date, n: i64) -> bool {
        let start = a.num();
        if start == n {
            return true;
        }
        let d = Date::at(n);
        if !self.month.is_empty() && !self.month.iter().any(|&v| v == d.2 || v == d.2 - last(d.0, d.1) - 1) {
            return false;
        }
        match self.freq {
            "DAILY" => (n - start) % self.interval == 0,
            "WEEKLY" => {
                (n - start + weekday(start) as i64) / 7 % self.interval == 0
                    && if self.week.is_empty() { weekday(n) == weekday(start) } else { self.week.contains(&weekday(n)) }
            }
            "MONTHLY" => ((d.0 - a.0) * 12 + d.1 - a.1) % self.interval == 0 && (!self.month.is_empty() || d.2 == a.2),
            "YEARLY" => (d.0 - a.0) % self.interval == 0 && (!self.month.is_empty() || (a.1, a.2) == (d.1, d.2)),
            _ => false,
        }
    }
}
/// Inclusive range of local calendar days.
pub fn events(
    text: &str,
    from_day: &str,
    to_day: &str,
    local_offset_minutes: impl Fn(i64) -> i32,
) -> AppResult<Vec<Event>> {
    let (from, to) = (Date::parse(from_day)?.num(), Date::parse(to_day)?.num());
    if from > to {
        return Err(invalid());
    }
    let (items, zones) = read(text)?;
    let c = Clock { zones: &zones, local: &local_offset_minutes };
    let mut replaced = HashSet::new();
    let mut cancelled = HashSet::new();
    for p in &items {
        let id = p.get("RECURRENCE-ID");
        if !id.is_empty() {
            replaced.insert((p.get("UID"), c.unix(wall(id)?, tz(id, p.zone("RECURRENCE-ID")))));
        } else if p.get("STATUS") == "CANCELLED" && !p.get("UID").is_empty() {
            cancelled.insert(p.get("UID"));
        }
    }
    let mut out = vec![];
    for p in &items {
        let uid = p.get("UID");
        if cancelled.contains(uid) || p.get("STATUS") == "CANCELLED" {
            continue;
        }
        let s = p.get("DTSTART");
        let start = wall(s)?;
        let all = s.len() == 8;
        let zone = tz(s, p.zone("DTSTART"));
        let end = p.get("DTEND");
        let dur = p.get("DURATION");
        let len = if !end.is_empty() {
            c.unix(wall(end)?, tz(end, p.zone("DTEND"))) - c.unix(start, zone)
        } else if !dur.is_empty() {
            duration(dur)?
        } else if all {
            DAY
        } else {
            0
        };
        if len < 0 {
            return Err(invalid());
        }
        let mut excluded = HashSet::new();
        for (_, z, values) in p.0.iter().filter(|v| v.0 == "EXDATE") {
            for v in values.split(',') {
                excluded.insert(c.unix(wall(v)?, tz(v, if z.is_empty() { zone } else { z })));
            }
        }
        let mut rule = Rule::parse(p.get("RRULE"), zone, &c)?;
        rule.partial |= (!zone.is_empty() && zone != "UTC" && zones.get(zone).is_none_or(|v| v.partial))
            || !p.get("RDATE").is_empty()
            || !p.get("EXRULE").is_empty();
        if rule.partial || !p.get("RECURRENCE-ID").is_empty() {
            rule.count = 1
        }
        let first = start.div_euclid(DAY);
        let a = Date::at(first);
        // Jump over complete intervals before the window for simple daily rules.
        let skip = (from - 2 - first).max(0);
        let begin = if rule.count == i64::MAX {
            first + skip
        } else if rule.freq == "DAILY" && rule.month.is_empty() && rule.count > 1 {
            let elapsed = skip / rule.interval;
            if elapsed >= rule.count {
                continue;
            }
            rule.count -= elapsed;
            first + elapsed * rule.interval
        } else {
            first
        };
        for n in begin..=(to + 2).min(Date(2200, 12, 31).num()) {
            if !rule.matches(a, n) {
                continue;
            }
            let unix = c.unix(n * DAY + start.rem_euclid(DAY), zone);
            if unix > rule.until {
                break;
            }
            let day = if all { n } else { (unix + c.shift(unix)).div_euclid(DAY) };
            if (from..=to).contains(&day)
                && !excluded.contains(&unix)
                && (!p.get("RECURRENCE-ID").is_empty() || !replaced.contains(&(uid, unix)))
            {
                if out.len() >= 2000 {
                    return Err(invalid());
                }
                out.push(Event {
                    uid: uid.into(),
                    title: unescape(p.get("SUMMARY")),
                    location: unescape(p.get("LOCATION")),
                    start_unix: (!all).then_some(unix),
                    end_unix: (!all).then_some(unix + len),
                    all_day: all,
                    day: Date::at(day).text(),
                    partial: rule.partial,
                })
            }
            rule.count -= 1;
            if rule.count == 0 {
                break;
            }
        }
    }
    out.sort_by(|a, b| (&a.day, a.start_unix).cmp(&(&b.day, b.start_unix)));
    Ok(out)
}
