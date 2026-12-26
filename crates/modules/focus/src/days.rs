use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Day {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub date: String,
    pub repeat: String,
    /// IANA name of the place whose calendar counts; without one, that of this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Date(pub i64, pub i64, pub i64);
pub(crate) fn last(y: i64, m: i64) -> i64 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn jan(y: i64) -> i64 {
    let n = y - 1;
    n * 365 + n / 4 - n / 100 + n / 400 - 719162
}
impl Date {
    pub fn parse(s: &str) -> AppResult<Self> {
        if s.len() != 10
            || s.bytes().enumerate().any(|(i, c)| if i == 4 || i == 7 { c != b'-' } else { !c.is_ascii_digit() })
        {
            return Err(invalid());
        }
        let mut p = s.split('-').map(|v| v.parse().unwrap_or_default());
        let mut take = || p.next().unwrap_or_default();
        let d = Self(take(), take(), take());
        if (1900..=2200).contains(&d.0) && (1..=12).contains(&d.1) && (1..=last(d.0, d.1)).contains(&d.2) {
            Ok(d)
        } else {
            Err(invalid())
        }
    }
    pub fn num(self) -> i64 {
        jan(self.0) + (1..self.1).map(|m| last(self.0, m)).sum::<i64>() + self.2 - 1
    }
    pub fn at(n: i64) -> Self {
        let mut y = 1970 + n * 400 / 146097;
        while jan(y) > n {
            y -= 1
        }
        while jan(y + 1) <= n {
            y += 1
        }
        let mut m = 1;
        let mut d = n - jan(y) + 1;
        while d > last(y, m) {
            d -= last(y, m);
            m += 1
        }
        Self(y, m, d)
    }
    pub fn text(self) -> String {
        format!("{:04}-{:02}-{:02}", self.0, self.1, self.2)
    }
}
/// "YYYY-MM-DD" of a day counted from 1970-01-01.
pub fn text(day: i64) -> String {
    Date::at(day).text()
}
/// Refuses a day that does not exist.
pub fn check(day: &str) -> AppResult<()> {
    Date::parse(day).map(|_| ())
}
/// Days from one day to another.
pub fn between(from: &str, to: &str) -> AppResult<i64> {
    Ok(Date::parse(to)?.num() - Date::parse(from)?.num())
}
pub(crate) fn weekday(n: i64) -> usize {
    (n + 3).rem_euclid(7) as usize
}
pub fn next(day: &Day, today: &str) -> AppResult<(String, i64)> {
    let a = Date::parse(&day.date)?;
    let t = Date::parse(today)?;
    let mut d = a;
    match day.repeat.as_str() {
        "none" => {}
        "weekly" => {
            if a < t {
                d = Date::at(t.num() + (a.num() - t.num()).rem_euclid(7))
            }
        }
        "monthly" | "yearly" => {
            if a < t {
                let yearly = day.repeat == "yearly";
                let mut i = t.0 * 12 + if yearly { a.1 } else { t.1 } - 1;
                loop {
                    let (y, m) = (i / 12, i % 12 + 1);
                    d = Date(y, m, a.2.min(last(y, m)));
                    if d >= t {
                        break;
                    }
                    i += if yearly { 12 } else { 1 }
                }
            }
        }
        _ => return Err(invalid()),
    }
    if d.0 > 2200 {
        return Err(invalid());
    }
    Ok((d.text(), d.num() - t.num()))
}
