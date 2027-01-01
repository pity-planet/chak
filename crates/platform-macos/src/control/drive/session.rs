//! A heartbeat cannot revive a closed session, even if input is still arriving.
use std::time::{Duration, Instant};

pub(super) struct Session<T> {
    value: Option<T>,
    last: Instant,
}
impl<T> Session<T> {
    pub fn new(value: T, now: Instant) -> Self {
        Self { value: Some(value), last: now }
    }
    pub fn close(&mut self) {
        self.value.take();
    }
    pub fn get(&mut self, now: Instant, allowed: bool, pulse: bool) -> Option<&mut T> {
        if !allowed || now.saturating_duration_since(self.last) >= Duration::from_secs(1) {
            self.close();
        }
        if pulse {
            self.last = now;
        }
        self.value.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::drive::keys::{Action, Held};
    use std::cell::RefCell;
    struct Receiver<'a>(Held, &'a RefCell<Vec<Action>>);
    impl Drop for Receiver<'_> {
        fn drop(&mut self) {
            self.1.replace(self.0.release());
        }
    }
    #[test]
    fn unwinding_releases_the_guard() {
        let sent = RefCell::new(vec![]);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut held = Held::default();
            held.media(0xcd);
            let _session = Session::new(Receiver(held, &sent), Instant::now());
            std::panic::resume_unwind(Box::new(()));
        }));
        assert!(result.is_err());
        assert_eq!(*sent.borrow(), [Action::Media(16, false)]);
    }
    #[test]
    fn exits_release_once_and_late_pulses_do_not_reopen() {
        for exit in 0..4 {
            let sent = RefCell::new(vec![]);
            let t = Instant::now();
            let mut held = Held::default();
            held.keys([2, 0, 4, 0, 0, 0, 0, 0]);
            held.buttons(7, 0., 0., 0, 0);
            held.media(0xe2);
            let mut session = Session::new(Receiver(held, &sent), t);
            let t = t + Duration::from_millis(900);
            assert!(session.get(t, true, true).is_some());
            assert!(session.get(t + Duration::from_millis(990), true, false).is_some());
            match exit {
                0 => session.close(),
                1 => assert!(session.get(t + Duration::from_secs(1), true, true).is_none()),
                2 => assert!(session.get(t, false, false).is_none()),
                _ => {}
            }
            if exit != 3 {
                assert!(session.get(t, true, true).is_none());
            }
            drop(session);
            assert_eq!(sent.borrow().len(), 6);
        }
    }
}
