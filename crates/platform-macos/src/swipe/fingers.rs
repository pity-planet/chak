//! What the fingers on the trackpad mean here, and which of the events the system makes of them are ours. Nothing in
//! this file talks to macOS: places and times go in and what to do comes out, so that all of it can be tried with
//! fingers that were recorded.

use std::collections::VecDeque;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swipe {
    /// In from beyond the left side of the trackpad, and from the right.
    FromLeft,
    FromRight,
    Down,
    /// Two taps on a corner, and a finger that rests on one.
    Corner(usize),
    Rest(usize),
    /// One finger along the left or right side: so many tenths of a millimetre up since it began. Told again and again
    /// until it ends.
    Slide {
        right: bool,
        up: i32,
    },
    SlideEnd,
}

/// What fingers mean here. The system keeps the rest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wanted {
    /// In from beyond the left or right side.
    pub outside: bool,
    /// Of these the left or the right one means nothing now, and stays with the system.
    pub not_from: [bool; 2],
    /// Three down.
    pub down: bool,
    pub corners: [bool; 4],
    pub rests: [bool; 4],
    /// One along the left or right side.
    pub sides: bool,
}

/// One finger: which one, and where on the trackpad, in millimetres from its upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finger {
    pub id: usize,
    pub x: f64,
    pub y: f64,
}

/// A trackpad: its size in millimetres, and whether it makes a click of a tap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pad {
    pub w: f64,
    pub h: f64,
    pub clicks: bool,
}

/// What else goes on while fingers touch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Beside {
    /// A key of the keyboard went down within the last half second: what touches may be the palm.
    pub typed: bool,
    /// A button is held down.
    pub pressed: bool,
    /// How long ago one went down last.
    pub clicked: Option<Duration>,
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A finger that comes from outside is first felt this near to the side: its tip is down as a whole after some 5 mm,
/// and from one report to the next it goes up to 6 more. Two that are put down side by side are 20 apart and never fit
/// in. In a very quick sweep the next finger gets further before it is felt; but at the report before that it was still
/// at the edge.
const RIM: f64 = 14.0;
const EDGE: f64 = 4.0;
/// So far in they have to go together, and each of them at least so far.
const INWARDS: f64 = 8.0;
const EACH: f64 = 2.4;
/// Counted from the first finger. A palm that is pushed in takes longer.
const SWEEP: Duration = ms(1100);
/// The system opens Notification Center for a stroke from the side however slow it is. So long it is kept from that: a
/// hand that means this app shall never get the other one.
const CREEP: Duration = ms(3000);
/// Each finger counted from its own landing: a quick stroke is under way before the last one is down. The system answers
/// to 5 to 7 mm.
const DOWNWARDS: f64 = 8.0;
/// Three that belong together come together, and go at once. One that joins a scroll does neither.
const TOGETHER: Duration = ms(150);
/// After so many millimetres it is clear where three are going.
const STARTS: f64 = 3.0;
const STROKE: Duration = ms(500);
/// One that only brushes the pad as a scroll or the pointer sets off is gone after 30 to 70 ms, and the others stay. So
/// fingers have to be down together for this long, two from outside and three. A quicker stroke counts when it ends,
/// which for all its fingers is the same moment.
const SURE_OF_TWO: Duration = ms(30);
const SURE_OF_THREE: Duration = ms(100);
const LEAVING: Duration = ms(40);
/// How much further one way than the other, so that a slanted stroke means nothing.
const CLEARLY: f64 = 1.7;

/// A corner, about as large as a finger that aims for it needs.
const CORNER: (f64, f64) = (20.0, 17.0);
/// A tap is short and stays where it is; the second one follows soon.
const TAP: Duration = ms(300);
const STILL: f64 = 4.0;
const GAP: Duration = ms(430);
/// After a function further taps belong to it. After this long without a word the fingers may be others.
const QUIET: Duration = ms(400);
/// A finger that leaves is sometimes felt once more for a moment. Nobody taps again this fast.
const FLICKER: Duration = ms(25);
/// The click of a tap comes together with its end. A button that goes down earlier is a press.
const EARLY: Duration = ms(30);
const LATE: Duration = ms(80);

/// A finger that rests stays where it landed. Of 24 that touched for longer in the recording one was as still as this,
/// and that not on a corner.
const RESTS: Duration = ms(450);
const RESTING: f64 = 3.0;
/// The very side of the pad, and how far a finger may lean inwards until its slide has begun.
const SIDE: f64 = 6.0;
const LEAN: f64 = 10.0;
/// So far along the side, and so much more along than across, before it is a slide; and not dawdling.
const ALONG: f64 = 8.0;
const UPRIGHT: f64 = 2.5;
const SETS_OFF: Duration = ms(1000);

/// A finger from its landing on.
#[derive(Debug, Clone, Copy)]
struct Track {
    id: usize,
    /// Where it was first felt, and where it was last.
    first: (f64, f64),
    last: (f64, f64),
    /// How far right it was one report before it was felt, if it moved with the others.
    before: f64,
    down: bool,
}
impl Track {
    /// `step` is what the others have gone since the last report.
    fn new(f: &Finger, step: f64) -> Self {
        let at = (f.x, f.y);
        Self { id: f.id, first: at, last: at, before: f.x - step.clamp(-20.0, 20.0), down: true }
    }
}
fn mean(ways: &[(f64, f64)]) -> (f64, f64) {
    let n = ways.len().max(1) as f64;
    (ways.iter().map(|w| w.0).sum::<f64>() / n, ways.iter().map(|w| w.1).sum::<f64>() / n)
}

/// Makes at most one swipe of everything between the first finger down and the last one up.
#[derive(Debug, Default)]
struct Strokes {
    tracks: Vec<Track>,
    /// Most fingers at a time.
    most: usize,
    /// When the first one came, when the last one did, and since when there are too few.
    began: Duration,
    full: Duration,
    few: Option<Duration>,
    /// What it is if it ends now.
    ready: Option<Swipe>,
    /// It was one of ours.
    done: bool,
    /// It was none and will be none.
    over: bool,
}

impl Strokes {
    fn follow(&mut self, at: Duration, now: &[Finger]) {
        if self.tracks.is_empty() {
            self.began = at;
        }
        let find = |t: &Track| now.iter().find(|f| t.down && f.id == t.id);
        let steps: Vec<f64> = self.tracks.iter().filter_map(|t| find(t).map(|f| f.x - t.last.0)).collect();
        let step = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
        let mut came = false;
        for t in &mut self.tracks {
            match now.iter().find(|f| f.id == t.id) {
                Some(f) if t.down => t.last = (f.x, f.y),
                Some(f) => {
                    *t = Track::new(f, step);
                    came = true;
                }
                None => t.down = false,
            }
        }
        for f in now {
            if !self.tracks.iter().any(|t| t.id == f.id) {
                self.tracks.push(Track::new(f, step));
                came = true;
            }
        }
        if came {
            self.full = at;
        }
        self.most = self.most.max(now.len());
    }
    /// The side everything that touches came in from.
    fn outside(&self, pad: Pad) -> Option<Swipe> {
        // A fourth finger makes it the system's own.
        if self.tracks.is_empty() || self.most > 3 {
            None
        } else if self.tracks.iter().all(|t| t.first.0 <= RIM || t.before <= EDGE) {
            Some(Swipe::FromLeft)
        } else if self.tracks.iter().all(|t| t.first.0 >= pad.w - RIM || t.before >= pad.w - EDGE) {
            Some(Swipe::FromRight)
        } else {
            None
        }
    }
    /// The same, where it means something.
    fn meant(&self, pad: Pad, wanted: Wanted) -> Option<Swipe> {
        self.outside(pad).filter(|s| wanted.outside && !wanted.not_from[usize::from(*s == Swipe::FromRight)])
    }
    fn three_at_once(&self) -> bool {
        self.most == 3 && self.tracks.len() == 3 && self.full.saturating_sub(self.began) <= TOGETHER
    }
    /// How far each finger has gone. With `gone` also those that have left, up to the place where they did.
    fn ways(&self, gone: bool) -> Vec<(f64, f64)> {
        let way = |t: &Track| (t.last.0 - t.first.0, t.last.1 - t.first.1);
        self.tracks.iter().filter(|t| gone || t.down).map(way).collect()
    }
    fn inwards(&self, at: Duration, pad: Pad) -> Option<Swipe> {
        let side = self.outside(pad)?;
        let ways = self.ways(false);
        let (x, y) = mean(&ways);
        let inwards = if side == Swipe::FromLeft { x } else { -x };
        // All of them the same way; a pinch moves the middle too.
        let each = ways.iter().all(|w| w.0 * x.signum() >= EACH);
        let straight = x.abs() > y.abs() * CLEARLY;
        let quick = at.saturating_sub(self.began) <= SWEEP;
        (ways.len() >= 2 && quick && inwards >= INWARDS && straight && each).then_some(side)
    }
    fn downwards(&self, at: Duration, pressed: bool) -> Option<Swipe> {
        let ways = self.ways(true);
        let (x, y) = mean(&ways);
        let each = ways.iter().all(|w| w.1 > y * 0.4);
        let straight = y > x.abs() * CLEARLY;
        let quick = at.saturating_sub(self.full) <= STROKE;
        // With a button down something is being dragged, also with three fingers.
        (self.three_at_once() && quick && !pressed && y >= DOWNWARDS && straight && each).then_some(Swipe::Down)
    }
    fn feed(&mut self, at: Duration, now: &[Finger], wanted: Wanted, pad: Pad, beside: Beside) -> Option<Swipe> {
        if now.is_empty() {
            let old = std::mem::take(self);
            let at_once = old.few.is_none_or(|f| at.saturating_sub(f) <= LEAVING);
            return old.ready.filter(|_| at_once && !old.done && !old.over && !beside.typed);
        }
        self.follow(at, now);
        if self.done || self.over {
            return None;
        }
        let outside = self.meant(pad, wanted).is_some();
        let (enough, sure) = if outside { (2, SURE_OF_TWO) } else { (3, SURE_OF_THREE) };
        // One of three quick fingers is often gone when the others are felt for the last time: that still counts.
        if now.len() >= enough || self.few.is_none() {
            self.ready = match (outside, wanted.down) {
                // A third one that comes in behind two, or leaves again, takes nothing back.
                (true, _) => self.inwards(at, pad).or(self.ready),
                (false, true) => self.downwards(at, beside.pressed),
                (false, false) => None,
            };
        }
        if now.len() < enough {
            self.few.get_or_insert(at);
            return None;
        }
        self.few = None;
        if at.saturating_sub(self.full) < sure {
            return None;
        }
        let swipe = self.ready?;
        (self.done, self.over) = (!beside.typed, beside.typed);
        self.done.then_some(swipe)
    }
    /// Whether these are the fingers that were there before, still in their places.
    fn rest(&self, now: &[Finger]) -> bool {
        let still = |t: &Track, (x, y): (f64, f64)| (t.last.0 - x).hypot(t.last.1 - y) <= STILL;
        now.iter().all(|f| self.tracks.iter().any(|t| t.down && t.id == f.id && still(t, (f.x, f.y))))
    }

    /// Whether this is one of ours or may still become one, so that what the system makes of it has to wait.
    fn may_be_ours(&self, at: Duration, wanted: Wanted, pad: Pad) -> bool {
        let within = |since: Duration, long: Duration| at.saturating_sub(since) <= long;
        let (x, y) = mean(&self.ways(true));
        let elsewhere = x.hypot(y) > STARTS && y < x.abs();
        !self.tracks.is_empty()
            && !self.over
            && (self.done
                || (within(self.began, SWEEP) && self.meant(pad, wanted).is_some())
                || (wanted.down && within(self.full, STROKE) && self.three_at_once() && !elsewhere))
    }
    /// Two that came in from a side that means something: the stroke the system knows from there is kept from it, also
    /// when they are too slow for ours.
    fn keeps_edge(&self, at: Duration, wanted: Wanted, pad: Pad) -> bool {
        !self.over && self.most >= 2 && at.saturating_sub(self.began) <= CREEP && self.meant(pad, wanted).is_some()
    }
    /// Whether something that begins now is ours. The fingers have gone a few millimetres by then, so it is known where
    /// to: up and down along the side is a scroll like any other, and three that go up are Mission Control.
    fn claims(&self, at: Duration, wanted: Wanted, pad: Pad, upright: bool) -> bool {
        // A scroll is never that of three fingers, whatever the third one does: `upright` says it is a stroke.
        if self.done || !self.may_be_ours(at, wanted, pad) {
            return self.done;
        }
        if self.meant(pad, wanted).is_some() {
            let ways = self.ways(false);
            let (x, y) = mean(&ways);
            return ways.len() >= 2 && (x.abs() >= y.abs() || x.hypot(y) < 2.0);
        }
        let (x, y) = mean(&self.ways(true));
        upright && y > x.abs()
    }
}

/// How far something is that the system makes of fingers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// No fingers behind it: a wheel.
    Wheel,
    /// It may begin, begins, goes on, ends, or comes to nothing.
    May,
    Begin,
    Go,
    End,
    Cancel,
    /// What a scroll does by itself once the fingers have left, and the end of that.
    Drift,
    Still,
}
impl Step {
    pub fn of_scroll(phase: i64, drift: i64) -> Self {
        match (phase, drift) {
            (0, 0) => Self::Wheel,
            (0, 3) => Self::Still,
            (0, _) => Self::Drift,
            (4, _) => Self::End,
            _ => Self::of_stroke(phase),
        }
    }
    /// Strokes of the system have no drift: with the fingers they are over.
    pub fn of_stroke(phase: i64) -> Self {
        match phase {
            128 => Self::May,
            1 => Self::Begin,
            4 | 8 => Self::Cancel,
            _ => Self::Go,
        }
    }
}

/// One thing the system makes of fingers, from its beginning to its end. Whose it is is decided when it begins.
#[derive(Debug, Default)]
struct Sequence {
    ours: Option<bool>,
    may: bool,
    ended: bool,
    heard: Duration,
}
impl Sequence {
    fn hear(&mut self, at: Duration, step: Step, claims: impl FnOnce(Step) -> bool) -> bool {
        let ours = match step {
            Step::Wheel => return false,
            // Whoever was told that something may begin also hears what became of it.
            Step::Begin if self.may && self.ours == Some(false) => false,
            Step::May | Step::Begin => claims(step),
            _ => self.ours == Some(true),
        };
        *self = match step {
            Step::Cancel | Step::Still => Self::default(),
            _ => {
                let ended = step == Step::End || step == Step::Drift;
                Self { ours: Some(ours), may: step == Step::May, ended, heard: at }
            }
        };
        ours
    }
    /// Whether more of ours is to come. A scroll goes on by itself a moment after the fingers left, or not at all.
    fn is_open(&self, at: Duration) -> bool {
        let long = if self.ended { ms(150) } else { ms(5000) };
        self.ours == Some(true) && at.saturating_sub(self.heard) <= long
    }
}

/// A touch on a corner that may be a tap.
#[derive(Debug, Clone, Copy)]
struct Start {
    finger: Finger,
    corner: usize,
    at: Duration,
    /// When a button went down under it.
    pressed: Option<Duration>,
    /// One did, but that was the click of the tap before, which came late.
    late: bool,
}
/// What a touch says about the clicks that wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tapped {
    Nothing,
    /// They have nothing to do with a corner.
    Free,
    /// They belong to a function that has run already.
    Extra,
    Twice(usize),
}
/// Whose a button is that goes down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Theirs,
    /// It will be clear in a moment.
    Open,
    Ours,
}

/// Two taps of one finger on the same corner.
#[derive(Debug, Default)]
struct Taps {
    touching: bool,
    /// When the last touch ended.
    up: Option<Duration>,
    start: Option<Start>,
    /// The first of two: its corner, when it ended, and whether its click is still to come.
    first: Option<(usize, Duration, bool)>,
    /// Until then all taps belong to the function that was run.
    rest: Duration,
}

impl Taps {
    fn corner(f: &Finger, pad: Pad) -> Option<usize> {
        let (right, low) = (f.x >= pad.w - CORNER.0, f.y >= pad.h - CORNER.1);
        ((right || f.x <= CORNER.0) && (low || f.y <= CORNER.1)).then_some(usize::from(right) + 2 * usize::from(low))
    }
    fn feed(&mut self, at: Duration, now: &[Finger], enabled: [bool; 4], pad: Pad, beside: Beside) -> Tapped {
        if now.is_empty() {
            return self.lift(at, pad, beside);
        }
        if !std::mem::replace(&mut self.touching, true) {
            let fresh = !beside.typed && self.up.is_none_or(|u| at.saturating_sub(u) >= FLICKER);
            let corner = match now {
                [f] if fresh => Self::corner(f, pad).filter(|c| enabled[*c]).map(|c| (*f, c)),
                _ => None,
            };
            self.start = corner.map(|(finger, corner)| Start { finger, corner, at, pressed: None, late: false });
            let second = self.first.is_some_and(|f| Some(f.0) == corner.map(|c| c.1) && at.saturating_sub(f.1) <= GAP);
            if !second {
                self.first = None;
                return Tapped::Free;
            }
        }
        let far = |a: &Finger, b: &Finger| (a.x - b.x).hypot(a.y - b.y);
        let stays = |s: Start| matches!(now, [f] if f.id == s.finger.id && far(f, &s.finger) <= STILL);
        if self.start.is_some_and(|s| !stays(s)) {
            self.cancel();
        }
        Tapped::Nothing
    }
    fn lift(&mut self, at: Duration, pad: Pad, beside: Beside) -> Tapped {
        if std::mem::take(&mut self.touching) {
            self.up = Some(at);
        }
        self.settle(at);
        let Some(s) = self.start.take() else { return Tapped::Nothing };
        // Pressing is not tapping. Only with the end of the touch a button may have gone down, as the click of the tap.
        let end = if pad.clicks { EARLY } else { Duration::ZERO };
        let late = s.late || self.first.is_some_and(|f| f.2);
        let pressed = !late && beside.clicked.is_some_and(|c| c > end && c <= at.saturating_sub(s.at));
        if beside.typed || pressed {
            self.first = None;
            return Tapped::Free;
        }
        if s.at < self.rest {
            // Its click may still be on the way.
            self.rest = self.rest.max(at + LATE);
            return Tapped::Extra;
        }
        if self.first.take().is_some() {
            self.rest = at + QUIET;
            return Tapped::Twice(s.corner);
        }
        self.first = Some((s.corner, at, pad.clicks && s.pressed.is_none()));
        Tapped::Nothing
    }
    fn cancel(&mut self) {
        self.start = None;
        self.first = None;
    }
    /// What time alone makes clear: a touch was too long for a tap, a button is really held, no second tap came.
    fn settle(&mut self, at: Duration) {
        let past = |since: Duration, long: Duration| at.saturating_sub(since) > long;
        if self.start.is_some_and(|s| past(s.at, TAP) || s.pressed.is_some_and(|p| past(p, EARLY))) {
            self.cancel();
        }
        if self.start.is_none() && self.first.is_some_and(|f| past(f.1, GAP)) {
            self.first = None;
        }
    }
    /// A button of the pad goes down.
    fn press(&mut self, at: Duration) -> Whose {
        self.settle(at);
        let owed = self.first.as_mut().map(|f| std::mem::take(&mut f.2)).unwrap_or_default();
        match &mut self.start {
            // The click of the tap before comes late, or this one's comes early. Or somebody presses.
            Some(s) if owed => {
                s.late = true;
                Whose::Open
            }
            Some(s) => {
                s.pressed.get_or_insert(at);
                Whose::Open
            }
            None if self.touching => Whose::Theirs,
            // Nobody touches the pad, so it comes from the tap just before.
            None if self.first.is_some() => Whose::Open,
            None if at < self.rest => Whose::Ours,
            None => Whose::Theirs,
        }
    }
    fn is_open(&self) -> bool {
        self.start.is_some() || self.first.is_some()
    }
}

/// One finger that does nothing on a corner, or goes along a side. Told of every report, as the taps are.
#[derive(Debug, Default)]
struct Lone {
    touching: bool,
    up: Option<Duration>,
    /// Where and when it landed, as long as it may still rest or slide.
    rest: Option<(Finger, usize, Duration)>,
    side: Option<(Finger, bool, Duration)>,
    /// The slide that is going on: on which side, and where it began.
    slides: Option<(bool, f64)>,
}
impl Lone {
    fn feed(&mut self, at: Duration, now: &[Finger], wanted: Wanted, pad: Pad, beside: Beside) -> Option<Swipe> {
        let landed = !std::mem::replace(&mut self.touching, !now.is_empty()) && !now.is_empty();
        let [f] = now else {
            if now.is_empty() {
                self.up = Some(at);
            }
            (self.rest, self.side) = (None, None);
            return self.slides.take().map(|_| Swipe::SlideEnd);
        };
        if landed && !beside.typed && self.up.is_none_or(|u| at.saturating_sub(u) >= FLICKER) {
            self.rest = Taps::corner(f, pad).filter(|c| wanted.rests[*c]).map(|c| (*f, c, at));
            let right = f.x >= pad.w - SIDE;
            self.side = (wanted.sides && (right || f.x <= SIDE)).then_some((*f, right, at));
        }
        if self.rest.is_some_and(|(s, ..)| s.id != f.id || (s.x - f.x).hypot(s.y - f.y) > RESTING) {
            self.rest = None;
        }
        if let Some((right, from)) = self.slides {
            return Some(Swipe::Slide { right, up: ((from - f.y) * 10.0).round() as i32 });
        }
        let (s, right, since) = self.side?;
        let (across, along) = ((f.x - s.x).abs(), (f.y - s.y).abs());
        let inside = if right { pad.w - f.x } else { f.x };
        let late = at.saturating_sub(since) > SETS_OFF;
        if s.id != f.id || inside > LEAN || late || beside.pressed || beside.typed {
            self.side = None;
        } else if along >= ALONG && along > across * UPRIGHT {
            (self.side, self.rest, self.slides) = (None, None, Some((right, f.y)));
            return Some(Swipe::Slide { right, up: 0 });
        }
        None
    }
    /// A finger that rests says nothing any more, so time has to be asked.
    fn rested(&mut self, at: Duration, beside: Beside) -> Option<Swipe> {
        let (_, corner, since) = self.rest?;
        let long = at.saturating_sub(since);
        if long < RESTS {
            return None;
        }
        self.rest = None;
        // Pressing is not resting, and what lies there while somebody types is the palm.
        let pressed = beside.pressed || beside.clicked.is_some_and(|c| c <= long);
        (!pressed && !beside.typed).then_some(Swipe::Rest(corner))
    }
}

/// Where a button that went down has gone. It comes up the same way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Went {
    #[default]
    On,
    Waits,
    Gone,
}
/// What to do with a click.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Pass,
    Keep,
    /// First these, then this one.
    After(Vec<T>),
}

/// Clicks that wait until it is clear whose they are, in the order they came. What is let go is sent once more and comes
/// by a second time; until it has, nothing may overtake it, or a button would come up before it goes down.
#[derive(Debug)]
struct Line<T> {
    waiting: VecDeque<T>,
    /// So many from the front may go, and so many are on their way.
    free: usize,
    sent: usize,
    sent_at: Duration,
    went: [Went; 2],
    /// When a button last went down that does not go on by itself.
    down_at: Duration,
}
impl<T> Default for Line<T> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            free: 0,
            sent: 0,
            sent_at: Duration::ZERO,
            went: [Went::On; 2],
            down_at: Duration::ZERO,
        }
    }
}
impl<T> Line<T> {
    fn turn(&mut self, to: Went) {
        self.went.iter_mut().filter(|w| **w == Went::Waits).for_each(|w| *w = to);
    }
    fn let_go(&mut self) {
        self.free = self.waiting.len();
        self.turn(Went::On);
    }
    fn drop_all(&mut self) {
        self.waiting.truncate(self.free);
        self.turn(Went::Gone);
    }
    /// Something of nobody here. It goes on at once, behind what came before it.
    fn pass(&mut self, make: impl FnOnce() -> T) -> Answer<T> {
        if self.sent > 0 {
            self.waiting.push_back(make());
            self.let_go();
            return Answer::Keep;
        }
        self.let_go();
        self.free = 0;
        if self.waiting.is_empty() {
            Answer::Pass
        } else {
            Answer::After(self.waiting.drain(..).collect())
        }
    }
    /// What is to be sent now.
    fn next(&mut self, at: Duration) -> Vec<T> {
        if at.saturating_sub(self.sent_at) > ms(100) {
            self.sent = 0;
        }
        if self.sent > 0 || self.free == 0 {
            return Vec::new();
        }
        (self.sent, self.sent_at) = (self.free, at);
        self.waiting.drain(..std::mem::take(&mut self.free)).collect()
    }
    /// Also as long as a button is down whose end would otherwise reach an app that knows nothing of its beginning.
    fn is_busy(&self, at: Duration) -> bool {
        let owes = self.went.iter().any(|w| *w != Went::On) && at.saturating_sub(self.down_at) < ms(2000);
        self.sent > 0 || !self.waiting.is_empty() || owes
    }
}

/// The events that can be held back, apart from clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Scroll,
    /// Strokes for desktops, Mission Control, Notification Center.
    Desktops,
    Edges,
}

/// Everything that is known about the fingers. `T` is a click that can be sent again.
#[derive(Debug)]
pub struct Reader<T> {
    wanted: Wanted,
    pub pad: Pad,
    strokes: Strokes,
    taps: Taps,
    lone: Lone,
    line: Line<T>,
    running: [Sequence; 3],
    beside: Beside,
    heard: Duration,
}

impl<T> Reader<T> {
    pub fn new(wanted: Wanted, pad: Pad) -> Self {
        Self {
            wanted,
            pad,
            strokes: Strokes::default(),
            taps: Taps::default(),
            lone: Lone::default(),
            line: Line::default(),
            running: Default::default(),
            beside: Beside::default(),
            heard: Duration::ZERO,
        }
    }
    /// Which sides mean something is asked when the first finger lands.
    pub fn is_free(&self) -> bool {
        self.strokes.tracks.is_empty()
    }
    pub fn not_from(&mut self, sides: [bool; 2]) {
        self.wanted.not_from = sides;
    }
    fn hear(&mut self, at: Duration, now: &[Finger]) -> Option<Swipe> {
        let Self { wanted, pad, beside, .. } = *self;
        let tapped = self.taps.feed(at, now, wanted.corners, pad, beside);
        match tapped {
            Tapped::Nothing => {}
            Tapped::Free => self.line.let_go(),
            Tapped::Extra | Tapped::Twice(_) => self.line.drop_all(),
        }
        let swipe = self.strokes.feed(at, now, wanted, pad, beside);
        let swipe = self.lone.feed(at, now, wanted, pad, beside).or(swipe);
        if let Tapped::Twice(corner) = tapped {
            return Some(Swipe::Corner(corner));
        }
        swipe
    }
    /// All fingers that touch at this moment.
    pub fn touches(&mut self, at: Duration, now: &[Finger], beside: Beside) -> Option<Swipe> {
        // Fingers that rest say nothing for up to half a second. When others are there after that, the end of the touch
        // before got lost.
        let last = std::mem::replace(&mut self.heard, at);
        let lost = at.saturating_sub(last) > QUIET && !self.strokes.rest(now);
        let ended = if lost { self.hear(last, &[]).filter(|s| *s == Swipe::SlideEnd) } else { None };
        self.beside = beside;
        self.hear(at, now).or(ended)
    }
    /// Whether an event the system made of fingers is held back. `way` is the direction it names: 1 sideways, 2 up and
    /// down.
    pub fn system(&mut self, at: Duration, kind: Kind, step: Step, way: Option<i64>) -> bool {
        let Self { wanted, pad, beside, .. } = *self;
        let strokes = &self.strokes;
        self.running[kind as usize].hear(at, step, |step| {
            let ours = if kind == Kind::Edges && strokes.keeps_edge(at, wanted, pad) {
                true
            } else if step == Step::May {
                strokes.tracks.len() >= 2 && strokes.may_be_ours(at, wanted, pad)
            } else {
                strokes.claims(at, wanted, pad, kind != Kind::Scroll && way.is_none_or(|w| w == 2))
            };
            ours && !beside.typed
        })
    }
    /// A button goes down or comes up: 0 the left one, 1 the right one. `touch` says that it is the one of a pad; `make`
    /// copies the event when it has to wait.
    pub fn click(
        &mut self,
        at: Duration,
        button: usize,
        down: bool,
        touch: bool,
        make: impl FnOnce() -> T,
    ) -> Answer<T> {
        if !down {
            match std::mem::take(&mut self.line.went[button]) {
                Went::On => return self.line.pass(make),
                Went::Waits => self.line.waiting.push_back(make()),
                Went::Gone => {}
            }
            return Answer::Keep;
        }
        // Without clicks of taps, whatever goes down on the pad is pressed.
        let whose = match touch {
            true if self.pad.clicks => self.taps.press(at),
            _ => Whose::Theirs,
        };
        match whose {
            Whose::Theirs => {
                if touch {
                    self.taps.cancel();
                }
                self.line.went[button] = Went::On;
                return self.line.pass(make);
            }
            Whose::Open => {
                self.line.went[button] = Went::Waits;
                self.line.waiting.push_back(make());
            }
            Whose::Ours => self.line.went[button] = Went::Gone,
        }
        self.line.down_at = at;
        Answer::Keep
    }
    /// A click that was sent again has come by.
    pub fn came_by(&mut self) {
        self.line.sent = self.line.sent.saturating_sub(1);
    }
    /// Clicks to be sent now, because it has become clear that they are nobody's here.
    pub fn settle(&mut self, at: Duration) -> Vec<T> {
        self.taps.settle(at);
        if !self.taps.is_open() {
            self.line.let_go();
        }
        self.line.next(at)
    }
    /// A finger that has rested on a corner for long enough by now.
    pub fn rested(&mut self, at: Duration, beside: Beside) -> Option<Swipe> {
        self.lone.rested(at, beside)
    }
    /// Whether a finger goes along a side, or may be about to. The pointer then stays where it was.
    pub fn slides(&self) -> bool {
        self.lone.slides.is_some()
    }
    pub fn may_slide(&self) -> bool {
        self.lone.side.is_some() || self.slides()
    }
    /// Everything that still waits, for the end.
    pub fn let_go(&mut self) -> Vec<T> {
        self.line.waiting.drain(..).collect()
    }
    /// Whether events have to be held back now or in a moment. Otherwise they go their way without this app.
    pub fn holds(&self, at: Duration) -> bool {
        let clicks = self.pad.clicks && (self.taps.is_open() || at < self.taps.rest);
        self.line.is_busy(at)
            || self.may_slide()
            || self.running.iter().any(|s| s.is_open(at))
            || (!self.beside.typed
                && (clicks
                    || self.strokes.may_be_ours(at, self.wanted, self.pad)
                    || self.strokes.keeps_edge(at, self.wanted, self.pad)))
    }
    /// How soon to ask again when nothing happens.
    pub fn patience(&self, at: Duration) -> Duration {
        if self.line.is_busy(at) || self.taps.is_open() || self.lone.rest.is_some() {
            ms(15)
        } else if self.holds(at) {
            ms(100)
        } else {
            ms(1000)
        }
    }
    /// The side everything came in from, for a recording.
    pub fn outside(&self) -> Option<Swipe> {
        self.strokes.outside(self.pad)
    }
}
