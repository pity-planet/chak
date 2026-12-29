//! The keys for the brightness, made as fine as those for the sound. Windows keeps them to itself and moves the light by a
//! tenth. What it tells is that the light has changed, and right after a key its own sign comes up. Both together are a
//! key, and then the light goes to our next mark instead. A change without the sign was made somewhere else, such as with
//! the slider of Windows, and is left alone.

use std::time::{Duration, Instant};

/// The marks of the scale, as on the Mac.
const MARKS: u32 = 16;
/// The sign comes some milliseconds after the change, seldom before it.
const PAIR: Duration = Duration::from_millis(60);
/// So long Windows may write an older level once more after a key.
const GUARD: Duration = Duration::from_millis(350);
/// A key that is held, or a very quick finger. After some of them each goes two marks.
const QUICK: Duration = Duration::from_millis(240);
const MANY: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// The light has to go there, in hundredths.
    Set(u32),
    /// A key did this.
    Show { level: u32, end: bool },
    /// Somebody else did this.
    Other(u32),
}
#[derive(Debug, Default)]
pub struct Steps {
    /// The mark a key has led to, and what was set for it.
    mark: Option<(u32, u32)>,
    until: Option<Instant>,
    again: u8,
    /// A change of which it is not known yet who made it: from, to, when.
    moved: Option<(u32, u32, Instant)>,
    /// A sign without a change yet.
    sign: Option<Instant>,
    /// The last key: when, which way, and how many followed each other quickly.
    last: Option<(Instant, bool, u32)>,
    /// Whether a sign has ever been seen here. On a Windows that has another one every large change counts as a key.
    knows: bool,
}
fn light(mark: u32) -> u32 {
    (mark * 100 + MARKS / 2) / MARKS
}
/// The next mark that way. From between two marks to the next, and not past it.
fn next(level: u32, up: bool, by: u32) -> u32 {
    let at = f64::from(level) * f64::from(MARKS) / 100.0;
    let one = if up { (at + 0.25).floor() + 1.0 } else { ((at - 0.25).ceil() - 1.0).max(0.0) } as u32;
    if up {
        (one + by - 1).min(MARKS)
    } else {
        one.saturating_sub(by - 1)
    }
}

impl Steps {
    /// The light has changed. What this app has set itself is known already.
    pub fn level(&mut self, before: u32, now: u32, at: Instant) -> Vec<Act> {
        if self.mark.is_some_and(|m| m.1 == now) && self.moved.is_none() {
            return Vec::new();
        }
        self.moved = Some((before, now, at));
        match self.sign.take() {
            Some(s) if at.duration_since(s) < PAIR => self.key(at),
            _ => Vec::new(),
        }
    }
    /// The sign of Windows has come up.
    pub fn sign(&mut self, at: Instant) -> Vec<Act> {
        self.knows = true;
        if self.moved.is_some() {
            return self.key(at);
        }
        self.sign = Some(at);
        Vec::new()
    }
    fn key(&mut self, at: Instant) -> Vec<Act> {
        let Some((before, now, _)) = self.moved.take() else { return Vec::new() };
        let up = now > before;
        let many = match self.last {
            Some((then, way, n)) if way == up && at.duration_since(then) < QUICK => n + 1,
            _ => 0,
        };
        self.last = Some((at, up, many));
        // From our own mark if the light still was there, whatever is written back meanwhile.
        let guarded = self.until.is_some_and(|u| at < u);
        let from = match self.mark {
            Some((_, set)) if guarded || set.abs_diff(before) <= 1 => set,
            _ => before,
        };
        let mark = next(from, up, if many >= MANY { 2 } else { 1 });
        let set = light(mark);
        (self.mark, self.until, self.again) = (Some((mark, set)), Some(at + GUARD), 3);
        let end = set == from;
        vec![Act::Show { level: set, end }, Act::Set(set)]
    }
    /// So long it can be waited for the other half.
    pub fn wait(&self, at: Instant) -> Option<Duration> {
        let since = self.moved.map(|m| m.2).or(self.sign)?;
        Some(PAIR.saturating_sub(at.duration_since(since)).max(Duration::from_millis(1)))
    }
    /// The other half has not come.
    pub fn late(&mut self, at: Instant) -> Vec<Act> {
        if self.sign.is_some_and(|s| at.duration_since(s) >= PAIR) {
            self.sign = None;
        }
        let Some((before, now, then)) = self.moved else { return Vec::new() };
        if at.duration_since(then) < PAIR {
            return Vec::new();
        }
        self.moved = None;
        if let Some((_, set)) = self.mark.filter(|_| self.until.is_some_and(|u| then < u)) {
            if self.again == 0 || set == now {
                return Vec::new();
            }
            self.again -= 1;
            return vec![Act::Set(set)];
        }
        self.mark = None;
        if !self.knows && before.abs_diff(now) >= 4 {
            return vec![Act::Show { level: now, end: now == 0 || now == 100 }];
        }
        vec![Act::Other(now)]
    }
    /// This app has set another level somewhere else.
    pub fn forget(&mut self) {
        (self.mark, self.moved, self.until) = (None, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A light with keys as Windows has them, and this app beside it.
    struct Desk {
        steps: Steps,
        level: u32,
        at: Instant,
    }
    impl Desk {
        fn new(level: u32) -> Self {
            Self { steps: Steps::default(), level, at: Instant::now() }
        }
        fn does(&mut self, acts: Vec<Act>) -> Option<(u32, bool)> {
            let mut shown = None;
            for a in acts {
                match a {
                    Act::Set(l) => {
                        let before = std::mem::replace(&mut self.level, l);
                        assert!(before == l || self.steps.level(before, l, self.at).is_empty());
                    }
                    Act::Show { level, end } => shown = Some((level, end)),
                    Act::Other(_) => {}
                }
            }
            shown
        }
        fn moves(&mut self, to: u32) -> Vec<Act> {
            let before = std::mem::replace(&mut self.level, to);
            if before == to {
                Vec::new()
            } else {
                self.steps.level(before, to, self.at)
            }
        }
        fn rests(&mut self, ms: u64) -> Vec<Act> {
            self.at += Duration::from_millis(ms);
            self.steps.late(self.at)
        }
        fn key(&mut self, up: bool, gap: u64) -> Option<(u32, bool)> {
            let to = if up { (self.level + 10).min(100) } else { self.level.saturating_sub(10) };
            let a = self.moves(to);
            assert!(a.is_empty());
            self.at += Duration::from_millis(6);
            let acts = self.steps.sign(self.at);
            let shown = self.does(acts);
            let late = self.rests(gap - 6);
            self.does(late);
            shown
        }
    }

    #[test]
    fn sixteen_steps_up_and_down_and_back() {
        let mut d = Desk::new(0);
        let up: Vec<u32> = (0..16).map(|_| d.key(true, 400).unwrap().0).collect();
        assert_eq!(up, [6, 13, 19, 25, 31, 38, 44, 50, 56, 63, 69, 75, 81, 88, 94, 100]);
        // Quickly up and down in turn: each goes one step from where it is.
        let turns: Vec<u32> = [false, false, true, false, true, true, false].map(|u| d.key(u, 120).unwrap().0).into();
        assert_eq!((turns, d.level), (vec![94, 88, 94, 88, 94, 100, 94], 94));
    }
    #[test]
    fn quick_presses_are_steps_and_a_held_key_gets_faster() {
        let mut d = Desk::new(100);
        let all: Vec<u32> = (0..12).map(|_| d.key(false, 150).unwrap().0).collect();
        assert_eq!(all, [94, 88, 81, 75, 69, 63, 56, 50, 38, 25, 13, 0]);
        assert_eq!(d.level, 0);
    }
    #[test]
    fn what_is_written_back_is_put_right_and_the_slider_is_left_alone() {
        let mut d = Desk::new(50);
        assert_eq!(d.key(true, 100), Some((56, false)));
        // Windows writes its own tenth once more.
        assert!(d.moves(60).is_empty());
        let late = d.rests(70);
        assert_eq!(late, [Act::Set(56)]);
        d.does(late);
        assert_eq!(d.level, 56);
        // Much later somebody pulls at the slider.
        d.rests(900);
        assert!(d.moves(80).is_empty());
        assert_eq!(d.rests(70), [Act::Other(80)]);
        // And a key goes on from there.
        assert_eq!(d.key(true, 400), Some((88, false)));
    }
    #[test]
    fn the_sign_may_come_first_or_be_unknown_here() {
        let mut s = Steps::default();
        let t = Instant::now();
        assert_eq!(s.level(40, 50, t), []);
        assert_eq!(s.late(t + PAIR), [Act::Show { level: 50, end: false }]);
        assert_eq!(s.sign(t + PAIR * 9), []);
        let acts = s.level(50, 60, t + PAIR * 9 + Duration::from_millis(4));
        assert_eq!(acts, [Act::Show { level: 56, end: false }, Act::Set(56)]);
    }
}
