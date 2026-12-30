//! All times are supplied by the caller. A quiet radio is still a borrowed card.
use std::time::Duration;

#[derive(PartialEq, Eq, Debug)]
pub enum Mode {
    Hidden,
    Listen,
    Ready,
    NoScanner,
}

pub fn mode(visible: bool, listening: bool, busy: bool, quiet: Duration, saving: bool) -> Mode {
    if !visible {
        return Mode::Hidden;
    }
    if !listening {
        return Mode::NoScanner;
    }
    if !busy && quiet.as_secs() >= if saving { 30 } else { 60 } {
        Mode::Listen
    } else {
        Mode::Ready
    }
}

#[derive(Default)]
pub struct Recovery {
    failures: Vec<Duration>,
    retry: Duration,
    pub stopped: bool,
}
impl Recovery {
    pub fn fail_many(&mut self, now: Duration, count: usize) -> bool {
        // A terminal link error represents three child failures reported together.
        (0..count.min(3)).any(|_| self.fail(now))
    }
    fn fail(&mut self, now: Duration) -> bool {
        if self.stopped {
            return false;
        }
        self.failures.retain(|t| now.saturating_sub(*t).as_secs() < 600);
        self.failures.push(now);
        self.retry = now + Duration::from_secs(if self.failures.len() == 1 { 15 } else { 60 });
        self.stopped = self.failures.len() >= 3;
        self.stopped
    }
    pub fn due(&self, now: Duration) -> bool {
        !self.stopped && now >= self.retry
    }
    pub fn ready(&self, now: Duration, wifi: bool, settling: bool) -> bool {
        wifi && !settling && self.due(now)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Health {
    Resume,
    Changing,
    Offline,
    Restore,
    Healthy,
}
pub fn health(gap: Duration, changing: bool, offline: Duration) -> Health {
    if gap.as_secs() >= 15 {
        Health::Resume
    } else if offline.as_secs() >= 40 {
        Health::Restore
    } else if changing {
        Health::Changing
    } else if !offline.is_zero() {
        Health::Offline
    } else {
        Health::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sec(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    #[test]
    fn idle_and_transfers() {
        assert_eq!(mode(true, true, false, sec(59), false), Mode::Ready);
        assert_eq!(mode(true, true, false, sec(60), false), Mode::Listen);
        assert_eq!(mode(true, true, false, sec(30), true), Mode::Listen);
        assert_eq!(mode(true, true, true, sec(600), true), Mode::Ready);
        assert_eq!(mode(true, false, false, sec(600), true), Mode::NoScanner);
        assert_eq!(mode(false, false, false, sec(600), false), Mode::Hidden);
    }
    #[test]
    fn share_or_scanner_loss_ends_rest() {
        for saving in [false, true] {
            assert_eq!(mode(true, true, false, sec(120), saving), Mode::Listen);
            assert_eq!(mode(true, true, false, sec(0), saving), Mode::Ready);
            assert_eq!(mode(true, false, false, sec(120), saving), Mode::NoScanner);
        }
    }
    #[test]
    fn link_failure_batch() {
        let mut r = Recovery::default();
        assert!(r.fail_many(sec(30), 3));
        assert!(!r.fail(sec(31)));
    }
    #[test]
    fn rolling_window_and_one_notice() {
        let mut r = Recovery::default();
        assert!(!r.ready(sec(0), false, false));
        assert!(!r.ready(sec(0), true, true));
        assert!(r.ready(sec(0), true, false));
        assert!(!r.fail(sec(0)));
        assert!(!r.ready(sec(14), true, false));
        assert!(r.ready(sec(15), true, false));
        assert!(!r.fail(sec(40)));
        assert!(!r.ready(sec(99), true, false));
        assert!(!r.fail(sec(600)));
        assert!(r.fail(sec(620)));
        assert!(!r.fail(sec(630)));
        assert!(!r.ready(sec(2000), true, false));
    }
    #[test]
    fn resume_precedes_stale_outage() {
        assert_eq!(health(sec(120), false, sec(120)), Health::Resume);
        assert_eq!(health(sec(1), true, sec(10)), Health::Changing);
        assert_eq!(health(sec(1), false, sec(39)), Health::Offline);
        assert_eq!(health(sec(1), false, sec(40)), Health::Restore);
    }
}
