//! Countdown, stopwatch and Pomodoro. Time is taken from a clock that keeps running while the computer sleeps, so a
//! ten-minute timer ends ten real minutes later and changing the wall clock does nothing to it.

pub mod alarm;

use ol_core::{AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub trait Clock: Send + Sync {
    /// Seconds since some fixed moment, including time asleep. Never goes back.
    fn seconds(&self) -> f64;
}

pub struct SystemClock;
impl Clock for SystemClock {
    #[cfg(unix)]
    fn seconds(&self) -> f64 {
        #[cfg(target_os = "linux")]
        const ID: libc::clockid_t = libc::CLOCK_BOOTTIME;
        #[cfg(not(target_os = "linux"))]
        const ID: libc::clockid_t = libc::CLOCK_MONOTONIC;
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: a valid clock number and out-pointer.
        unsafe { libc::clock_gettime(ID, &mut t) };
        t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
    }
    #[cfg(not(unix))]
    fn seconds(&self) -> f64 {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Plan {
    Countdown {
        seconds: f64,
    },
    Stopwatch,
    /// Time to rest, for as long as one likes.
    Break {
        seconds: f64,
    },
    /// Work and rest take turns; there is no rest after the last round.
    Pomodoro {
        work_seconds: f64,
        rest_seconds: f64,
        rounds: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Running,
    Paused,
    Complete,
}

/// Everything a display needs to draw the timer by itself until the next event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub plan: Option<Plan>,
    pub phase: Phase,
    pub elapsed: f64,
    /// `None` for a stopwatch.
    pub remaining: Option<f64>,
    pub resting: bool,
    /// 1-based Pomodoro round.
    pub round: u32,
    pub revision: u64,
}

struct State {
    plan: Option<Plan>,
    phase: Phase,
    /// Seconds counted before the current run.
    counted: f64,
    since: f64,
    revision: u64,
    /// Pomodoro segment last announced.
    segment: usize,
    closed: bool,
}

fn segments(plan: Plan) -> Vec<(bool, f64)> {
    match plan {
        Plan::Countdown { seconds } => vec![(false, seconds)],
        Plan::Break { seconds } => vec![(true, seconds)],
        Plan::Stopwatch => Vec::new(),
        Plan::Pomodoro { work_seconds, rest_seconds, rounds } => (0..rounds)
            .flat_map(|r| {
                [(false, work_seconds), (true, rest_seconds)].into_iter().take(if r + 1 == rounds { 1 } else { 2 })
            })
            .collect(),
    }
}

fn valid(plan: Plan) -> AppResult<()> {
    let ok = |s: f64| s.is_finite() && (1.0..=86_400.0).contains(&s);
    let good = match plan {
        Plan::Countdown { seconds } | Plan::Break { seconds } => ok(seconds),
        Plan::Stopwatch => true,
        Plan::Pomodoro { work_seconds, rest_seconds, rounds } => {
            ok(work_seconds) && ok(rest_seconds) && (1..=12).contains(&rounds)
        }
    };
    if good {
        Ok(())
    } else {
        Err(AppError::invalid("시간은 24시간, 반복은 12번까지 정할 수 있습니다."))
    }
}

struct Shared {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    wake: Condvar,
    listener: Box<dyn Fn(&View) + Send + Sync>,
}

pub struct Timer(Arc<Shared>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn elapsed(&self, s: &State) -> f64 {
        s.counted + if s.phase == Phase::Running { (self.clock.seconds() - s.since).max(0.0) } else { 0.0 }
    }

    /// Where the elapsed time falls: segment index and time left in it; `None` once everything is over.
    fn position(plan: Plan, elapsed: f64) -> Option<(usize, bool, f64)> {
        let mut left = elapsed;
        for (i, (rest, length)) in segments(plan).into_iter().enumerate() {
            if left < length {
                return Some((i, rest, length - left));
            }
            left -= length;
        }
        None
    }

    fn view(&self, s: &State) -> View {
        let elapsed = self.elapsed(s);
        let at = s.plan.filter(|p| *p != Plan::Stopwatch).map(|p| Self::position(p, elapsed));
        let (segment, resting, remaining) = match at {
            None => (0, false, None),
            Some(None) => (s.plan.map_or(0, |p| segments(p).len().saturating_sub(1)), false, Some(0.0)),
            Some(Some((i, rest, left))) => (i, rest, Some(left)),
        };
        View {
            plan: s.plan,
            phase: s.phase,
            elapsed,
            remaining,
            resting,
            round: u32::try_from(segment / 2).unwrap_or(0) + 1,
            revision: s.revision,
        }
    }

    /// Moves on when time has passed a boundary, however late we look. Returns what to announce.
    fn settle(&self, s: &mut State) -> Option<View> {
        let plan = s.plan.filter(|p| s.phase == Phase::Running && *p != Plan::Stopwatch)?;
        match Self::position(plan, self.elapsed(s)) {
            None => {
                s.counted = segments(plan).iter().map(|x| x.1).sum();
                s.phase = Phase::Complete;
            }
            Some((i, ..)) if i != s.segment => s.segment = i,
            Some(_) => return None,
        }
        s.revision += 1;
        Some(self.view(s))
    }

    fn watch(&self) {
        let mut s = self.lock();
        while !s.closed {
            if let Some(v) = self.settle(&mut s) {
                drop(s);
                (self.listener)(&v);
                s = self.lock();
                continue;
            }
            let left = match (s.phase, s.plan) {
                (Phase::Running, Some(p)) => Self::position(p, self.elapsed(&s)).map(|x| x.2),
                _ => None,
            };
            s = match left {
                // Waiting does not count time asleep, so look again at least every 20 seconds.
                Some(left) => {
                    let wait = Duration::from_secs_f64(left.clamp(0.005, 20.0));
                    self.wake.wait_timeout(s, wait).unwrap_or_else(PoisonError::into_inner).0
                }
                None => self.wake.wait(s).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }
}

impl Timer {
    /// `listener` hears every change of state: started, paused, next round, finished. Not every second.
    pub fn new(clock: Arc<dyn Clock>, listener: impl Fn(&View) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            clock,
            state: Mutex::new(State {
                plan: None,
                phase: Phase::Idle,
                counted: 0.0,
                since: 0.0,
                revision: 0,
                segment: 0,
                closed: false,
            }),
            wake: Condvar::new(),
            listener: Box::new(listener),
        });
        let watcher = shared.clone();
        std::thread::spawn(move || watcher.watch());
        Self(shared)
    }

    pub fn wake(&self) {
        let _guard = self.0.lock();
        self.0.wake.notify_all();
    }

    fn settled(&self) -> MutexGuard<'_, State> {
        let mut s = self.0.lock();
        while let Some(v) = self.0.settle(&mut s) {
            drop(s);
            (self.0.listener)(&v);
            s = self.0.lock();
        }
        s
    }

    fn change(&self, f: impl FnOnce(&Shared, &mut State) -> AppResult<()>) -> AppResult<View> {
        let v = {
            let mut s = self.settled();
            f(&self.0, &mut s)?;
            s.revision += 1;
            self.0.view(&s)
        };
        self.0.wake.notify_all();
        (self.0.listener)(&v);
        Ok(v)
    }

    pub fn view(&self) -> View {
        self.0.view(&self.settled())
    }
    pub fn start(&self, plan: Plan) -> AppResult<View> {
        valid(plan)?;
        self.change(|c, s| {
            s.plan = Some(plan);
            s.phase = Phase::Running;
            s.counted = 0.0;
            s.segment = 0;
            s.since = c.clock.seconds();
            Ok(())
        })
    }
    /// Goes on where an earlier run of the app left off. One that ended in the meantime is told at once.
    pub fn take_up(&self, plan: Plan, elapsed: f64, running: bool) -> AppResult<View> {
        valid(plan)?;
        if !(0.0..=10.0 * 86_400.0).contains(&elapsed) {
            return Err(AppError::invalid("이어 갈 수 없는 타이머입니다."));
        }
        self.change(|c, s| {
            s.plan = Some(plan);
            s.phase = if running { Phase::Running } else { Phase::Paused };
            s.counted = elapsed;
            s.segment = Shared::position(plan, elapsed).map_or(0, |p| p.0);
            s.since = c.clock.seconds();
            Ok(())
        })
    }
    pub fn pause(&self) -> AppResult<View> {
        self.change(|c, s| {
            if s.phase != Phase::Running {
                return Err(AppError::new(ErrorCode::Conflict, "진행 중인 타이머가 없습니다."));
            }
            s.counted = c.elapsed(s);
            s.phase = Phase::Paused;
            Ok(())
        })
    }
    pub fn resume(&self) -> AppResult<View> {
        self.change(|c, s| {
            if s.phase != Phase::Paused {
                return Err(AppError::new(ErrorCode::Conflict, "일시 정지한 타이머가 없습니다."));
            }
            s.since = c.clock.seconds();
            s.phase = Phase::Running;
            Ok(())
        })
    }
    pub fn reset(&self) -> AppResult<View> {
        self.change(|_, s| {
            s.plan = None;
            s.phase = Phase::Idle;
            s.counted = 0.0;
            s.segment = 0;
            Ok(())
        })
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Mutex<f64>);
    impl Clock for Fake {
        fn seconds(&self) -> f64 {
            *self.0.lock().unwrap()
        }
    }
    impl Fake {
        fn pass(&self, s: f64) {
            *self.0.lock().unwrap() += s;
        }
    }
    fn timer() -> (Timer, Arc<Fake>) {
        let c = Arc::new(Fake::default());
        (Timer::new(c.clone(), |_| {}), c)
    }

    #[test]
    fn pausing_stops_the_count_and_resuming_continues_it() {
        let (t, c) = timer();
        t.start(Plan::Countdown { seconds: 60.0 }).unwrap();
        c.pass(20.0);
        assert_eq!(t.pause().unwrap().remaining, Some(40.0));
        c.pass(500.0);
        assert_eq!(t.view().remaining, Some(40.0));
        assert!(t.pause().is_err());
        t.resume().unwrap();
        c.pass(10.0);
        assert_eq!((t.view().remaining, t.view().elapsed), (Some(30.0), 30.0));
        assert_eq!(t.reset().unwrap().phase, Phase::Idle);
        assert!(t.resume().is_err());
    }

    #[test]
    fn waking_or_reading_or_changing_delivers_the_end() {
        for action in 0..3 {
            let c = Arc::new(Fake::default());
            let (tx, rx) = std::sync::mpsc::channel();
            let t = Timer::new(c.clone(), move |v| tx.send((v.phase, v.resting)).unwrap());
            t.start(Plan::Break { seconds: 300.0 }).unwrap();
            assert_eq!(rx.recv().unwrap(), (Phase::Running, true));
            c.pass(480.0);
            match action {
                0 => t.wake(),
                1 => assert!(!t.view().resting),
                _ => assert!(t.pause().is_err()),
            }
            assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), (Phase::Complete, false));
            t.view();
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn a_break_is_rest_until_it_is_over() {
        let (t, c) = timer();
        assert!(t.start(Plan::Break { seconds: 300.0 }).unwrap().resting);
        c.pass(299.0);
        assert!(t.view().resting);
        c.pass(1.0);
        let v = t.view();
        assert_eq!((v.phase, v.resting), (Phase::Complete, false));
    }

    #[test]
    fn a_timer_that_ended_during_sleep_is_complete_on_waking() {
        let (t, c) = timer();
        t.start(Plan::Countdown { seconds: 600.0 }).unwrap();
        c.pass(8.0 * 3600.0);
        let v = t.view();
        assert_eq!((v.phase, v.remaining, v.elapsed), (Phase::Complete, Some(0.0), 600.0));
    }

    #[test]
    fn a_timer_can_be_taken_up_in_the_middle() {
        let (t, c) = timer();
        let v = t.take_up(Plan::Countdown { seconds: 600.0 }, 200.0, true).unwrap();
        assert_eq!((v.phase, v.remaining), (Phase::Running, Some(400.0)));
        c.pass(100.0);
        assert_eq!(t.view().remaining, Some(300.0));
        let rounds = Plan::Pomodoro { work_seconds: 1500.0, rest_seconds: 300.0, rounds: 2 };
        let v = t.take_up(rounds, 1600.0, false).unwrap();
        assert_eq!((v.phase, v.resting, v.remaining), (Phase::Paused, true, Some(200.0)));
        assert!(t.take_up(rounds, -1.0, true).is_err() && t.take_up(rounds, f64::NAN, true).is_err());
        t.take_up(Plan::Break { seconds: 60.0 }, 90.0, true).unwrap();
        assert_eq!(t.view().phase, Phase::Complete);
    }

    #[test]
    fn stopwatch_never_ends() {
        let (t, c) = timer();
        t.start(Plan::Stopwatch).unwrap();
        c.pass(100_000.0);
        let v = t.view();
        assert_eq!((v.phase, v.remaining, v.elapsed), (Phase::Running, None, 100_000.0));
    }

    #[test]
    fn pomodoro_takes_turns_and_skips_the_last_rest() {
        let (t, c) = timer();
        t.start(Plan::Pomodoro { work_seconds: 1500.0, rest_seconds: 300.0, rounds: 2 }).unwrap();
        let at = |t: &Timer| (t.view().round, t.view().resting, t.view().remaining);
        assert_eq!(at(&t), (1, false, Some(1500.0)));
        c.pass(1500.0);
        assert_eq!(at(&t), (1, true, Some(300.0)));
        c.pass(310.0);
        assert_eq!(at(&t), (2, false, Some(1490.0)));
        c.pass(1490.0);
        assert_eq!((t.view().phase, t.view().round), (Phase::Complete, 2));
    }

    #[test]
    fn nonsense_is_refused() {
        let (t, _) = timer();
        for p in [
            Plan::Countdown { seconds: 0.0 },
            Plan::Countdown { seconds: f64::NAN },
            Plan::Pomodoro { work_seconds: 60.0, rest_seconds: 60.0, rounds: 0 },
        ] {
            assert!(t.start(p).is_err());
        }
        assert_eq!(t.view().phase, Phase::Idle);
    }

    #[test]
    fn the_real_clock_announces_the_end_by_itself() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let t = Timer::new(Arc::new(SystemClock), move |v| log.lock().unwrap().push(v.phase));
        t.start(Plan::Countdown { seconds: 1.0 }).unwrap();
        std::thread::sleep(Duration::from_millis(1300));
        assert_eq!(*seen.lock().unwrap(), [Phase::Running, Phase::Complete]);
    }
}
