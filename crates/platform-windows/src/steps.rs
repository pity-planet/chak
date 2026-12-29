//! The keys for the brightness. Windows keeps them to itself, moves the light by a tenth, and only tells that it has
//! changed. Right after a key its own sign comes up. Both together are a key, which gets our sign; a change without it was
//! made somewhere else, such as with the slider of Windows, which shows by itself what it does.
//!
//! The light stays where Windows puts it. To lead it to finer steps from here was tried: Windows goes on from its own
//! count when keys follow each other quickly, and the light flickered between the two.

use std::time::{Duration, Instant};

/// The sign comes some milliseconds after the change, seldom before it.
const PAIR: Duration = Duration::from_millis(60);
/// So soon after a key the next change is one as well, and its sign is not waited for.
const GOES_ON: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// A key has led there, in hundredths.
    Show(u32),
    /// Somebody else has.
    Other(u32),
}
#[derive(Debug, Default)]
pub struct Steps {
    /// A change of which it is not known yet who made it: from, to, when.
    moved: Option<(u32, u32, Instant)>,
    /// A sign without a change yet.
    sign: Option<Instant>,
    /// When the last key was.
    last: Option<Instant>,
    /// Whether a sign has ever been seen here. On a Windows that has another one every large change counts as a key.
    knows: bool,
}
impl Steps {
    pub fn level(&mut self, before: u32, now: u32, at: Instant) -> Option<Act> {
        let goes_on = self.last.is_some_and(|l| at.duration_since(l) < GOES_ON);
        if goes_on || self.sign.take().is_some_and(|s| at.duration_since(s) < PAIR) {
            (self.last, self.moved) = (Some(at), None);
            return Some(Act::Show(now));
        }
        self.moved = Some((before, now, at));
        None
    }
    /// The sign of Windows has come up.
    pub fn sign(&mut self, at: Instant) -> Option<Act> {
        self.knows = true;
        let Some((_, now, _)) = self.moved.take() else {
            self.sign = Some(at);
            return None;
        };
        self.last = Some(at);
        Some(Act::Show(now))
    }
    /// So long it can be waited for the other half.
    pub fn wait(&self, at: Instant) -> Option<Duration> {
        let since = self.moved?.2;
        Some(PAIR.saturating_sub(at.duration_since(since)).max(Duration::from_millis(1)))
    }
    /// The sign has not come.
    pub fn late(&mut self, at: Instant) -> Option<Act> {
        let (before, now, _) = self.moved.take_if(|m| at.duration_since(m.2) >= PAIR)?;
        Some(if !self.knows && before.abs_diff(now) >= 4 { Act::Show(now) } else { Act::Other(now) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_shown_at_once_and_the_slider_not_at_all() {
        let mut s = Steps::default();
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(s.level(60, 70, t), None);
        assert_eq!(s.sign(t + ms(3)), Some(Act::Show(70)));
        // What follows quickly is not waited for, whichever way it goes.
        assert_eq!(s.level(70, 80, t + ms(120)), Some(Act::Show(80)));
        assert_eq!(s.level(80, 70, t + ms(240)), Some(Act::Show(70)));
        // Much later somebody pulls at the slider.
        let later = t + ms(3000);
        assert_eq!(s.level(70, 47, later), None);
        assert_eq!(s.late(later + ms(20)), None);
        assert_eq!(s.late(later + PAIR), Some(Act::Other(47)));
        // The sign may come first.
        assert_eq!(s.sign(later + ms(900)), None);
        assert_eq!(s.level(47, 57, later + ms(904)), Some(Act::Show(57)));
    }
    #[test]
    fn where_windows_has_another_sign_large_changes_count() {
        let mut s = Steps::default();
        let t = Instant::now();
        assert_eq!(s.level(40, 50, t), None);
        assert_eq!(s.late(t + PAIR), Some(Act::Show(50)));
        assert_eq!(s.level(50, 52, t + PAIR * 40), None);
        assert_eq!(s.late(t + PAIR * 41), Some(Act::Other(52)));
    }
}
