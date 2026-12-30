//! UTC day, CPU milliseconds, link starts after rest, milliseconds without connectivity.
use crate::card::home;
use std::{
    os::windows::io::AsRawHandle,
    process::Child,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    Foundation::{FILETIME, HANDLE},
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

fn cpu(child: Option<&Child>) -> u64 {
    let (mut start, mut exit, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: every handle is borrowed from a live Child or the calling process.
    unsafe {
        let process = child.map_or_else(|| GetCurrentProcess(), |c| HANDLE(c.as_raw_handle()));
        if GetProcessTimes(process, &mut start, &mut exit, &mut kernel, &mut user).is_err() {
            return 0;
        }
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime);
    (ticks(kernel) + ticks(user)) / 10000
}
#[derive(Default)]
pub struct Meter {
    closed: u64,
    previous: u64,
    last: Duration,
    offline: Duration,
    wakes: u64,
}
impl Meter {
    pub fn finish_link(&mut self, child: &Child) {
        self.closed += cpu(Some(child));
    }
    pub fn woke(&mut self) {
        self.wakes += 1;
    }
    pub fn sample(&mut self, radio: &Child, link: Option<&Child>, now: Duration, down: bool) {
        let gap = now - self.last;
        if down && gap < Duration::from_secs(5) {
            self.offline += gap;
        }
        if self.last.as_secs() / 60 != now.as_secs() / 60 {
            self.flush(radio, link);
        }
        self.last = now;
    }
    pub fn flush(&mut self, radio: &Child, link: Option<&Child>) {
        let day = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86400;
        let path = home().join("air-day.txt");
        let mut totals = [day, 0, 0, 0];
        if let Ok(old) = std::fs::read_to_string(&path) {
            let fields: Vec<u64> = old.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if fields.len() == 4 && fields[0] == day {
                totals.copy_from_slice(&fields);
            }
        }
        let ms = cpu(None) + cpu(Some(radio)) + link.map_or(0, |l| cpu(Some(l))) + self.closed;
        totals[1] = totals[1].saturating_add(ms.saturating_sub(self.previous));
        totals[2] = totals[2].saturating_add(self.wakes);
        totals[3] = totals[3].saturating_add(self.offline.as_millis() as u64);
        if std::fs::write(path, format!("{} {} {} {}\n", day, totals[1], totals[2], totals[3])).is_ok() {
            self.previous = ms;
            self.offline = Duration::ZERO;
            self.wakes = 0;
        }
    }
}
