use super::{days::*, *};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Habit {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub weekdays: [bool; 7],
    #[serde(default)]
    pub done: std::collections::BTreeSet<String>,
}
pub fn streak(h: &Habit, today: &str) -> u32 {
    let Ok(t) = Date::parse(today) else { return 0 };
    if !h.weekdays.contains(&true) {
        return 0;
    }
    let mut count = 0;
    for n in (Date(1900, 1, 1).num()..=t.num()).rev() {
        if h.weekdays[weekday(n)] {
            if h.done.contains(&Date::at(n).text()) {
                count += 1
            } else if n != t.num() {
                break;
            }
        }
    }
    count
}
pub fn week(h: &Habit, today: &str) -> [Option<bool>; 7] {
    let Ok(t) = Date::parse(today) else { return [None; 7] };
    let mon = t.num() - weekday(t.num()) as i64;
    std::array::from_fn(|i| h.weekdays[i].then(|| h.done.contains(&Date::at(mon + i as i64).text())))
}
