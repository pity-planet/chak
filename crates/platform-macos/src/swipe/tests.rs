//! Every rule of fingers.rs with made-up fingers, and all of them together with 434 seconds of real ones.

use super::fingers::*;
use super::*;

const PAD: Pad = Pad { w: 118.97, h: 80.44, clicks: true };
const ALL: Wanted =
    Wanted { outside: true, not_from: [false; 2], down: true, corners: [true; 4], rests: [false; 4], sides: false };
const MORE: Wanted = Wanted { rests: [true; 4], sides: true, ..ALL };
const LEFT: Swipe = Swipe::FromLeft;
const RIGHT: Swipe = Swipe::FromRight;

/// A reader driven the way the thread drives it: asked again after every event and whenever its patience ends, and told
/// of clicks and scrolls only while it holds.
struct Desk {
    reader: Reader<u32>,
    now: f64,
    holds: bool,
    key: Option<f64>,
    button: bool,
    clicked: Option<f64>,
    fired: Vec<Swipe>,
    /// Clicks in the order an app gets them.
    app: Vec<u32>,
}
fn at(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1000.0)
}
impl Desk {
    fn new(wanted: Wanted) -> Self {
        Self::on(wanted, PAD)
    }
    fn on(wanted: Wanted, pad: Pad) -> Self {
        let reader = Reader::new(wanted, pad);
        let (fired, app) = (vec![], vec![]);
        Self { reader, now: 0.0, holds: false, key: None, button: false, clicked: None, fired, app }
    }
    fn beside(&self) -> Beside {
        let since = |t: Option<f64>| t.map(|t| (self.now - t).max(0.0));
        Beside {
            typed: since(self.key).is_some_and(|s| s < 500.0),
            pressed: self.button,
            clicked: since(self.clicked).map(at),
        }
    }
    fn look(&mut self) {
        for c in self.reader.settle(at(self.now)) {
            self.app.push(c);
            self.reader.came_by();
        }
        let beside = self.beside();
        self.fired.extend(self.reader.rested(at(self.now), beside));
        self.holds = self.reader.holds(at(self.now));
    }
    fn wait(&mut self, until: f64) {
        loop {
            let next = self.now + self.reader.patience(at(self.now)).as_secs_f64() * 1000.0;
            if next >= until {
                break;
            }
            self.now = next;
            self.look();
        }
        self.now = until;
        self.look();
    }
    fn touch(&mut self, when: f64, fingers: &[(usize, f64, f64)]) {
        self.wait(when);
        let beside = self.beside();
        let now: Vec<Finger> = fingers.iter().map(|&(id, x, y)| Finger { id, x, y }).collect();
        self.fired.extend(self.reader.touches(at(when), &now, beside));
        self.look();
    }
    /// Fingers for a while, a report every 8 ms, and up at the end.
    fn play(&mut self, from: f64, long: f64, f: impl Fn(f64) -> Vec<(usize, f64, f64)>) {
        let mut t = 0.0;
        while t < long {
            self.touch(from + t, &f(t));
            t += 8.0;
        }
        self.touch(from + long, &[]);
    }
    fn scroll(&mut self, when: f64, step: Step) -> bool {
        self.wait(when);
        let held = self.holds && self.reader.system(at(when), Kind::Scroll, step, None);
        self.look();
        held
    }
    fn stroke(&mut self, when: f64, step: Step, way: i64) -> bool {
        self.wait(when);
        let held = self.holds && self.reader.system(at(when), Kind::Desktops, step, Some(way));
        self.look();
        held
    }
    /// A button of the pad or of a mouse; `n` is what the app would see.
    fn click(&mut self, when: f64, down: bool, touch: bool, n: u32) {
        self.wait(when);
        if down {
            self.clicked = Some(when);
        }
        if !self.holds {
            return self.app.push(n);
        }
        match self.reader.click(at(when), 0, down, touch, || n) {
            Answer::Pass => self.app.push(n),
            Answer::Keep => {}
            Answer::After(first) => {
                self.app.extend(first);
                self.app.push(n);
            }
        }
        self.look();
    }
    /// A tap in which the pad sees a click `late` ms after the finger has left, numbered `n` and `n + 1`.
    fn tap(&mut self, from: f64, (x, y): (f64, f64), late: Option<f64>, n: u32) {
        let up = from + 80.0;
        for t in 0..10 {
            self.touch(from + f64::from(t) * 8.0, &[(0, x, y)]);
        }
        if let Some(l) = late.filter(|l| *l < 0.0) {
            self.click(up + l, true, true, n);
        }
        self.touch(up, &[]);
        if let Some(l) = late {
            if l >= 0.0 {
                self.click(up + l, true, true, n);
            }
            self.click(up + l.max(0.0) + 5.0, false, true, n + 1);
        }
    }
}
fn corners() -> [(f64, f64); 4] {
    [(8.0, 7.0), (PAD.w - 8.0, 7.0), (8.0, PAD.h - 7.0), (PAD.w - 8.0, PAD.h - 7.0)]
}
/// `n` fingers under each other that go a straight way, all down from the beginning.
fn go(n: usize, from: (f64, f64), way: (f64, f64), long: f64) -> Vec<Swipe> {
    let mut d = Desk::new(ALL);
    d.play(1000.0, long, |t| {
        let part = t / long;
        (0..n).map(|i| (i, from.0 + way.0 * part, from.1 + 16.0 * i as f64 + way.1 * part)).collect()
    });
    d.fired
}
/// Three fingers side by side that go down.
fn three(y: f64) -> Vec<(usize, f64, f64)> {
    vec![(0, 45.0, y + 4.0), (1, 61.0, y), (2, 77.0, y + 3.0)]
}

// ---- in from outside

#[test]
fn only_what_comes_in_from_the_side_counts() {
    for n in [2, 3] {
        assert_eq!(go(n, (2.0, 20.0), (40.0, 4.0), 200.0), [LEFT]);
        assert_eq!(go(n, (PAD.w - 2.0, 20.0), (-40.0, 0.0), 200.0), [RIGHT]);
        // The same ways from inside the trackpad are none of our business.
        assert!(go(n, (30.0, 20.0), (40.0, 0.0), 200.0).is_empty());
        assert!(go(n, (90.0, 20.0), (-40.0, 0.0), 200.0).is_empty());
    }
    // Along the side, slanted, and from it outwards again.
    assert!(go(2, (3.0, 5.0), (3.0, 50.0), 200.0).is_empty());
    assert!(go(2, (3.0, 5.0), (20.0, 16.0), 200.0).is_empty());
    assert!(go(2, (8.0, 20.0), (-8.0, 0.0), 200.0).is_empty());
    // One finger moves the pointer; four belong to the system.
    assert!(go(1, (2.0, 20.0), (60.0, 0.0), 200.0).is_empty());
    assert!(go(4, (2.0, 10.0), (60.0, 0.0), 200.0).is_empty());
}
#[test]
fn a_finger_that_rested_inside_spoils_it() {
    let mut d = Desk::new(ALL);
    d.play(1000.0, 200.0, |t| vec![(9, 60.0, 75.0), (0, 2.0 + t / 5.0, 20.0), (1, 2.0 + t / 5.0, 40.0)]);
    assert!(d.fired.is_empty());
}
#[test]
fn the_rim_is_fourteen_millimetres_and_a_quick_finger_was_there_before() {
    let sweep = |second: f64| {
        let mut d = Desk::new(ALL);
        // One millimetre in a millisecond. The second finger is felt after a gap of 16 ms.
        for (t, both) in [(0.0, false), (8.0, false), (24.0, true), (32.0, true), (40.0, true), (56.0, true)] {
            let mut now = vec![(0, 3.0 + t, 20.0)];
            if both {
                now.push((1, second + t - 24.0, 40.0));
            }
            d.touch(1000.0 + t, &now);
        }
        d.touch(1064.0, &[]);
        d.fired
    };
    assert_eq!(sweep(13.9), [LEFT]);
    // Two reports ago it was still at the edge; put down there it would have come from nowhere.
    assert_eq!(sweep(19.0), [LEFT]);
    assert!(sweep(24.0).is_empty());
    // At rest nothing carries a finger over the rim.
    let mut d = Desk::new(ALL);
    d.play(1000.0, 300.0, |t| {
        vec![(0, 3.0 + (t - 100.0).max(0.0) / 8.0, 20.0), (1, 15.0 + (t - 100.0).max(0.0) / 8.0, 40.0)]
    });
    assert!(d.fired.is_empty());
}
#[test]
fn a_palm_that_is_pushed_in_slowly_is_no_sweep() {
    assert_eq!(go(2, (3.0, 20.0), (12.0, 0.0), 1000.0), [LEFT]);
    assert!(go(2, (3.0, 20.0), (20.0, 0.0), 3400.0).is_empty());
}
/// Nobody who strokes slowly from the side gets Notification Center instead, even where it is too slow for ours.
#[test]
fn the_system_never_gets_a_stroke_from_a_side_that_means_something() {
    for (long, way, kept) in [(400.0, -40.0, true), (2600.0, -30.0, true)] {
        let mut d = Desk::new(ALL);
        let mut held = Vec::new();
        for i in 0..(long / 8.0) as u32 {
            let t = f64::from(i) * 8.0;
            let x = PAD.w - 3.0 + way * t / long;
            d.touch(1000.0 + t, &[(0, x, 20.0), (1, x, 40.0)]);
            if f64::from(i) * 8.0 * way.abs() / long > 6.0 {
                let step = if held.is_empty() { Step::Begin } else { Step::Go };
                held.push(d.reader.system(at(1001.0 + t), Kind::Edges, step, Some(1)));
            }
        }
        assert!(!held.is_empty() && held.iter().all(|h| *h == kept), "{long} ms");
    }
    // Where it means nothing the system has it.
    let mut d = Desk::new(Wanted { not_from: [false, true], ..ALL });
    d.play(1000.0, 200.0, |t| vec![(0, PAD.w - 3.0 - t / 5.0, 20.0), (1, PAD.w - 3.0 - t / 5.0, 40.0)]);
    assert!(!d.reader.system(at(1201.0), Kind::Edges, Step::Begin, Some(1)));
}
#[test]
fn distances_are_millimetres_whatever_the_size_of_the_pad() {
    for pad in [PAD, Pad { w: 160.0, h: 114.9, ..PAD }] {
        for (mm, fires) in [(8.8, true), (7.0, false)] {
            let mut d = Desk::on(ALL, pad);
            d.play(1000.0, 200.0, |t| three(20.0 + mm * (t / 192.0)));
            assert_eq!(!d.fired.is_empty(), fires, "{mm} mm down on {} mm", pad.h);
        }
        for (mm, fires) in [(8.8, true), (7.0, false)] {
            let mut d = Desk::on(ALL, pad);
            let x = |t: f64| pad.w - 3.0 - mm * (t / 192.0);
            d.play(1000.0, 200.0, |t| vec![(0, x(t), 20.0), (1, x(t), 40.0)]);
            assert_eq!(!d.fired.is_empty(), fires, "{mm} mm in on {} mm", pad.w);
        }
    }
}

// ---- three down

#[test]
fn three_down_is_one_swipe_however_long() {
    let mut d = Desk::new(ALL);
    d.play(1000.0, 400.0, |t| three(5.0 + t / 8.0));
    assert_eq!(d.fired, [Swipe::Down]);
    // Up, to the side, slanted, two, four.
    assert!(go(3, (50.0, 45.0), (0.0, -35.0), 200.0).is_empty());
    assert!(go(3, (40.0, 20.0), (40.0, 0.0), 200.0).is_empty());
    assert!(go(3, (40.0, 5.0), (25.0, 25.0), 200.0).is_empty());
    assert!(go(2, (50.0, 5.0), (0.0, 40.0), 200.0).is_empty());
    assert!(go(4, (50.0, 5.0), (0.0, 20.0), 200.0).is_empty());
}
#[test]
fn three_come_together_and_go_at_once() {
    let late = |ms: f64| {
        let mut d = Desk::new(ALL);
        d.play(1000.0, 500.0, |t| three(5.0 + t / 8.0).into_iter().filter(|f| f.0 < 2 || t >= ms).collect());
        d.fired
    };
    assert_eq!(late(144.0), [Swipe::Down]);
    assert!(late(160.0).is_empty());
    // Half a second is enough for 8 mm, a second is not quick.
    let creep = |mm: f64| {
        let mut d = Desk::new(ALL);
        d.play(1000.0, 3000.0, |t| three(5.0 + mm * t / 1000.0));
        d.fired
    };
    assert_eq!(creep(18.0), [Swipe::Down]);
    assert!(creep(12.0).is_empty());
}
#[test]
fn a_held_button_means_dragging() {
    let mut d = Desk::new(ALL);
    d.button = true;
    d.play(1000.0, 200.0, |t| three(5.0 + t / 8.0));
    assert!(d.fired.is_empty());
}
#[test]
fn a_quick_stroke_counts_when_it_ends_and_a_brush_does_not() {
    // As at 176456 ms: 85 ms with three fingers, then they leave within 20 ms.
    let mut d = Desk::new(ALL);
    let part = |t: f64, n: usize| three(5.0 + t / 6.0).into_iter().take(n).collect::<Vec<_>>();
    for (t, n) in [(0.0, 3), (16.0, 3), (32.0, 3), (48.0, 3), (64.0, 3), (80.0, 2), (96.0, 1)] {
        d.touch(1000.0 + t, &part(t, n));
        assert!(d.fired.is_empty());
    }
    d.touch(1100.0, &[]);
    assert_eq!(d.fired, [Swipe::Down]);
    // The third finger touches for 70 ms as a scroll begins. The scroll stays one, too.
    let mut d = Desk::new(ALL);
    let mut held = 0;
    for i in 0..60 {
        let t = f64::from(i) * 8.0;
        d.touch(1000.0 + t, &part(t, if (40.0..112.0).contains(&t) { 3 } else { 2 }));
        held += u32::from(d.scroll(1003.0 + t, if i == 5 { Step::Begin } else { Step::Go }));
    }
    d.touch(1480.0, &[]);
    assert_eq!((d.fired.len(), held), (0, 0));
}

// ---- while somebody types

#[test]
fn nothing_fires_within_half_a_second_after_a_key() {
    for (before, fires) in [(490.0, false), (0.0, false), (510.0, true)] {
        let mut d = Desk::new(ALL);
        // What counts is the moment of firing: 40 ms from outside, 104 with three, 330 with two taps.
        d.key = Some(1040.0 - before);
        d.play(1000.0, 200.0, |t| vec![(0, 2.0 + t / 3.0, 20.0), (1, 2.0 + t / 3.0, 40.0)]);
        d.key = Some(3104.0 - before);
        d.play(3000.0, 200.0, |t| three(5.0 + t / 8.0));
        d.key = Some(5000.0 - before);
        d.tap(5000.0, corners()[0], None, 0);
        d.tap(5250.0, corners()[0], None, 0);
        assert_eq!(d.fired.len(), if fires { 3 } else { 0 }, "a key {before} ms before");
    }
    // The palm lies on the side and slides in while the keys go on. Nothing is held back either.
    let mut d = Desk::new(ALL);
    for i in 0..80 {
        let t = f64::from(i) * 8.0;
        if i % 15 == 0 {
            d.key = Some(1000.0 + t);
        }
        d.touch(1000.0 + t, &[(0, 2.0 + t / 20.0, 44.0), (1, 3.5 + t / 20.0, 64.0)]);
        assert!(!d.holds && !d.scroll(1004.0 + t, if i == 4 { Step::Begin } else { Step::Go }));
    }
    assert!(d.fired.is_empty());
}

// ---- what the system makes of the fingers

/// A sweep of 160 ms with its scroll as the recording has them: it begins 29 ms after the second finger, ends a moment
/// before the fingers do, and goes on by itself for 413 ms. Says how many events of how many were held back.
fn sweep_with_scroll(d: &mut Desk, from: f64, x: impl Fn(f64) -> f64, y: impl Fn(f64) -> f64, may: bool) -> (u32, u32) {
    let mut held = (0, 0);
    let mut count = |h: bool| held = (held.0 + u32::from(h), held.1 + 1);
    for i in 0..20 {
        let t = f64::from(i) * 8.0;
        d.touch(from + t, &[(0, x(t), 20.0 + y(t)), (1, x(t), 40.0 + y(t))]);
        match i {
            3 if may => count(d.scroll(from + 28.0, Step::May)),
            4 => count(d.scroll(from + 33.0, Step::Begin)),
            6.. if i % 2 == 0 => count(d.scroll(from + t + 1.0, Step::Go)),
            _ => {}
        }
    }
    count(d.scroll(from + 159.0, Step::End));
    d.touch(from + 160.0, &[]);
    for i in 0..24 {
        count(d.scroll(from + 170.0 + 16.0 * f64::from(i), Step::Drift));
    }
    count(d.scroll(from + 572.0, Step::Still));
    held
}
#[test]
fn what_begins_as_ours_stays_ours_to_the_end_of_its_drift() {
    for may in [false, true] {
        let mut d = Desk::new(ALL);
        // One in the middle passes, the sweep is held back as a whole, the next one passes again.
        let (held, _) = sweep_with_scroll(&mut d, 1000.0, |_| 50.0, |t| t / 6.0, may);
        assert_eq!((held, d.fired.len()), (0, 0));
        let (held, all) = sweep_with_scroll(&mut d, 3000.0, |t| 2.0 + t / 3.0, |_| 0.0, may);
        assert_eq!((held, d.fired.as_slice()), (all, [LEFT].as_slice()));
        let (held, _) = sweep_with_scroll(&mut d, 5000.0, |_| 50.0, |t| t / 6.0, may);
        assert_eq!((held, d.fired.len()), (0, 1));
        // The tap that can hold events is gone again as well.
        d.wait(7000.0);
        assert!(!d.holds);
    }
}
#[test]
fn a_scroll_along_the_side_stays_a_scroll() {
    let mut d = Desk::new(ALL);
    let (held, _) = sweep_with_scroll(&mut d, 1000.0, |_| 5.0, |t| t / 5.0, false);
    assert_eq!((held, d.fired.len()), (0, 0));
}
#[test]
fn a_wheel_always_passes_and_so_does_what_began_unseen() {
    let mut d = Desk::new(ALL);
    for i in 0..20 {
        let t = f64::from(i) * 8.0;
        d.touch(1000.0 + t, &[(0, 2.0 + t / 3.0, 20.0), (1, 2.0 + t / 3.0, 40.0)]);
        assert!(!d.scroll(1003.0 + t, Step::Wheel));
        // Nobody saw it begin, so an app may be in the middle of it.
        assert!(!d.scroll(1005.0 + t, Step::Go));
    }
    assert_eq!(d.fired, [LEFT]);
}
#[test]
fn the_phases_are_read_as_the_system_writes_them() {
    use Step::*;
    let read = [(0, 0), (128, 0), (1, 0), (2, 0), (4, 0), (8, 0), (0, 1), (0, 2), (0, 3)];
    assert_eq!(read.map(|(p, m)| Step::of_scroll(p, m)), [Wheel, May, Begin, Go, End, Cancel, Drift, Drift, Still]);
    assert_eq!([1, 2, 4, 8].map(Step::of_stroke), [Begin, Go, Cancel, Cancel]);
}
#[test]
fn three_down_takes_only_the_stroke_that_goes_down() {
    for (way, down, held) in [(2, 1.0, true), (2, -1.0, false), (1, 0.0, false)] {
        let mut d = Desk::new(ALL);
        let mut n = 0;
        for i in 0..25 {
            let t = f64::from(i) * 8.0;
            let side = if way == 1 { t / 8.0 } else { 0.0 };
            let f: Vec<_> = three(40.0 + down * t / 8.0).into_iter().map(|f| (f.0, f.1 + side - 15.0, f.2)).collect();
            d.touch(1000.0 + t, &f);
            // The system says that it begins when it has gone 5 mm.
            if t >= 48.0 {
                n += u32::from(d.stroke(1001.0 + t, if t == 48.0 { Step::Begin } else { Step::Go }, way));
            }
        }
        d.touch(1200.0, &[]);
        // Its last event comes after the fingers have left.
        n += u32::from(d.stroke(1201.0, Step::of_stroke(4), way));
        assert_eq!((n, d.fired.len()), if held { (20, 1) } else { (0, 0) });
        d.wait(1500.0);
        assert!(!d.holds);
    }
}
#[test]
fn events_are_held_only_during_a_movement_and_from_its_first_finger_on() {
    let mut d = Desk::new(ALL);
    // The pointer moves through the middle, two scroll there: this app is not in the way.
    d.play(1000.0, 400.0, |t| vec![(0, 60.0, 20.0 + t / 10.0)]);
    d.touch(2000.0, &[(0, 60.0, 20.0), (1, 80.0, 20.0)]);
    assert!(!d.holds);
    d.touch(2100.0, &[]);
    // From the side it is there with the first finger, long before anything can begin.
    d.touch(3000.0, &[(0, 3.0, 20.0)]);
    assert!(d.holds);
    d.wait(4250.0);
    assert!(!d.holds);
    d.touch(4300.0, &[]);
    // Three fingers: with the last of them. Gone as soon as they go up.
    d.touch(5000.0, &three(50.0)[..2]);
    assert!(!d.holds);
    d.touch(5008.0, &three(50.0));
    assert!(d.holds);
    d.touch(5040.0, &three(46.0));
    d.wait(5160.0);
    assert!(!d.holds);
}

// ---- two taps on a corner

#[test]
fn two_taps_on_the_same_corner_run_its_function_once() {
    for (c, place) in corners().into_iter().enumerate() {
        for late in [None, Some(-2.0), Some(1.0), Some(40.0)] {
            let mut d = Desk::new(ALL);
            d.tap(1000.0, place, late, 10);
            d.tap(1200.0, place, late, 20);
            assert_eq!(d.fired, [Swipe::Corner(c)]);
            // A third one is too much of a good thing.
            d.tap(1400.0, place, late, 30);
            d.wait(3000.0);
            assert_eq!((d.fired.len(), d.app.len()), (1, 0), "click {late:?}");
        }
    }
}
#[test]
fn one_tap_on_a_corner_is_a_click_as_soon_as_no_second_can_follow() {
    for late in [-2.0, 1.0, 40.0] {
        let mut d = Desk::new(ALL);
        d.tap(1000.0, corners()[1], Some(late), 10);
        d.wait(1500.0);
        assert!(d.app.is_empty());
        d.wait(1530.0);
        assert_eq!(d.app, [10, 11]);
        // Afterwards nothing passes through here any more.
        d.wait(1700.0);
        assert!(!d.holds && d.fired.is_empty());
        // At once when the next touch is somewhere else, also on another corner.
        for (from, next) in [(2000.0, (60.0, 40.0)), (4000.0, corners()[2])] {
            d.app.clear();
            d.tap(from, corners()[1], Some(late), 10);
            d.touch(from + 150.0, &[(1, next.0, next.1)]);
            assert_eq!(d.app, [10, 11]);
            d.touch(from + 200.0, &[]);
            d.wait(from + 1000.0);
        }
    }
}
#[test]
fn a_press_reaches_the_app_whole_and_in_order() {
    let mut d = Desk::new(ALL);
    let place = corners()[0];
    let mut press = |from: f64, n: u32| {
        d.touch(from, &[(0, place.0, place.1)]);
        d.touch(from + 40.0, &[(0, place.0, place.1)]);
        d.click(from + 60.0, true, true, n);
        d.touch(from + 80.0, &[(0, place.0, place.1)]);
        d.wait(from + 110.0);
        assert_eq!(d.app.last(), Some(&n));
        d.click(from + 140.0, false, true, n + 1);
        d.touch(from + 180.0, &[]);
        assert_eq!(d.app.last(), Some(&(n + 1)));
    };
    press(1000.0, 1);
    press(1300.0, 3);
    d.wait(2000.0);
    assert_eq!((d.app.as_slice(), d.fired.len()), ([1, 2, 3, 4].as_slice(), 0));
    // Where a tap is no click there is no grip that could hear of the press; the time since it says the same.
    let mut d = Desk::on(Wanted { outside: false, ..ALL }, Pad { clicks: false, ..PAD });
    for from in [1000.0, 1200.0] {
        d.touch(from, &[(0, place.0, place.1)]);
        d.click(from + 60.0, true, true, 1);
        assert!(!d.holds);
        d.touch(from + 100.0, &[]);
    }
    assert!(d.fired.is_empty());
    d.tap(3000.0, place, None, 0);
    d.tap(3200.0, place, None, 0);
    assert_eq!(d.fired, [Swipe::Corner(0)]);
}
#[test]
fn a_mouse_clicks_at_once_whatever_the_pad_does() {
    let mut d = Desk::new(ALL);
    d.tap(1000.0, corners()[0], Some(1.0), 10);
    d.click(1100.0, true, false, 1);
    d.click(1130.0, false, false, 2);
    // Behind the click that waited, which came first.
    assert_eq!(d.app, [10, 11, 1, 2]);
}
#[test]
fn held_moved_crowded_and_late_ones_do_not_count() {
    let (x, y) = corners()[0];
    let pair = |f: &dyn Fn(f64) -> Vec<(usize, f64, f64)>, long: f64, gap: f64| {
        let mut d = Desk::new(ALL);
        d.play(1000.0, long, f);
        d.play(1000.0 + long + gap, long, f);
        d.fired.len()
    };
    let still = |_| vec![(0, x, y)];
    assert_eq!(pair(&still, 80.0, 100.0), 1);
    assert_eq!(pair(&still, 290.0, 420.0), 1);
    assert_eq!(pair(&still, 320.0, 100.0), 0);
    assert_eq!(pair(&still, 80.0, 440.0), 0);
    // Four millimetres either way.
    assert_eq!(pair(&|t| vec![(0, x, y + t / 21.0)], 80.0, 100.0), 1);
    assert_eq!(pair(&|t| vec![(0, x + t / 15.0, y)], 80.0, 100.0), 0);
    assert_eq!(pair(&|t| if t < 30.0 { vec![(0, x, y)] } else { vec![(0, x, y), (1, 60.0, 40.0)] }, 80.0, 100.0), 0);
    // Beside the corner, on two different ones, on one that is switched off.
    assert_eq!(pair(&|_| vec![(0, 21.0, y)], 80.0, 100.0), 0);
    let mut d = Desk::new(ALL);
    d.tap(1000.0, corners()[0], None, 0);
    d.tap(1200.0, corners()[1], None, 0);
    assert!(d.fired.is_empty());
    let mut d = Desk::new(Wanted { corners: [false, true, true, true], ..ALL });
    d.tap(1000.0, corners()[0], Some(1.0), 10);
    d.tap(1200.0, corners()[0], Some(1.0), 20);
    assert_eq!((d.fired.len(), d.app.as_slice()), (0, [10, 11, 20, 21].as_slice()));
}
#[test]
fn a_finger_that_rested_is_no_first_tap() {
    let (x, y) = corners()[3];
    for quiet in [100.0, 466.0, 5000.0] {
        let mut d = Desk::new(ALL);
        for i in 0..60 {
            d.touch(1000.0 + 8.0 * f64::from(i), &[(0, x, y)]);
        }
        d.touch(1480.0 + quiet, &[(0, x, y)]);
        d.touch(1488.0 + quiet, &[]);
        d.tap(1650.0 + quiet, (x, y), None, 0);
        assert!(d.fired.is_empty(), "{quiet} ms without a word");
        d.tap(1850.0 + quiet, (x, y), None, 0);
        assert_eq!(d.fired, [Swipe::Corner(3)]);
    }
}
#[test]
fn a_finger_that_flickers_as_it_leaves_does_not_tap() {
    let (x, y) = corners()[1];
    let mut d = Desk::new(ALL);
    // As at 34210 ms: a scroll ends, 4 ms later one of its fingers is felt for 2 ms more.
    d.play(1000.0, 200.0, |t| vec![(0, x, y + 20.0 - t / 10.0), (1, x - 20.0, y + 20.0 - t / 10.0)]);
    d.touch(1204.0, &[(0, x, y)]);
    d.touch(1206.0, &[]);
    d.tap(1350.0, (x, y), None, 0);
    assert!(d.fired.is_empty());
}
#[test]
fn a_lost_end_costs_nothing() {
    let mut d = Desk::new(ALL);
    d.touch(1000.0, &[(0, 60.0, 40.0)]);
    // Nobody said that it left. Seconds later others are there.
    d.play(9000.0, 200.0, |t| vec![(0, 2.0 + t / 3.0, 20.0), (1, 2.0 + t / 3.0, 40.0)]);
    assert_eq!(d.fired, [LEFT]);
    d.touch(10_000.0, &[(0, 60.0, 40.0)]);
    d.tap(19_000.0, corners()[0], None, 0);
    d.tap(19_200.0, corners()[0], None, 0);
    assert_eq!(d.fired, [LEFT, Swipe::Corner(0)]);
}
/// Whatever happens in whatever order: every click that is not swallowed arrives, in the order it was made, and none
/// comes up that has not gone down.
#[test]
fn clicks_keep_their_order_come_what_may() {
    let mut seed = 7u64;
    let mut dice = move |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for _ in 0..400 {
        let mut d = Desk::new(ALL);
        let (mut t, mut n) = (1000.0, 0u32);
        let mut pressed = false;
        for _ in 0..120 {
            t += dice(60) as f64 + 1.0;
            let place = corners()[dice(2) as usize];
            match dice(6) {
                0 | 1 => d.touch(t, &[(0, place.0, place.1)]),
                2 => d.touch(t, &[]),
                3 => d.touch(t, &[(0, 60.0, 40.0)]),
                // The last digit says what it is: 0 and 1 down and up on the pad, 4 and 5 of a mouse.
                _ => {
                    let from = usize::from(dice(4) == 0);
                    if from == 0 || !pressed {
                        n += 10;
                        if from == 1 {
                            d.click(t, true, false, n + 4);
                            d.click(t + 0.5, false, false, n + 5);
                        } else {
                            let up = u32::from(pressed);
                            pressed = !pressed;
                            d.click(t, up == 0, true, n + up);
                        }
                    }
                }
            }
        }
        d.touch(t + 10.0, &[]);
        d.wait(t + 2000.0);
        assert!(d.app.windows(2).all(|w| w[0] < w[1]), "{:?}", d.app);
        let of_pad: Vec<bool> = d.app.iter().filter(|n| *n % 10 < 2).map(|n| n % 10 == 0).collect();
        assert!(of_pad.iter().enumerate().all(|(i, down)| *down == (i % 2 == 0)), "{:?}", d.app);
    }
}

// ---- one finger that rests on a corner, or goes along a side

#[test]
fn a_finger_that_rests_on_a_corner_runs_its_second_function() {
    for (c, (x, y)) in corners().into_iter().enumerate() {
        let mut d = Desk::new(MORE);
        // It lands and says nothing any more.
        d.touch(1000.0, &[(0, x, y)]);
        d.wait(1440.0);
        assert!(d.fired.is_empty());
        d.wait(1480.0);
        assert_eq!(d.fired, [Swipe::Rest(c)]);
        // Once, and it is no tap afterwards.
        d.wait(3000.0);
        d.touch(3000.0, &[]);
        d.tap(3150.0, (x, y), None, 0);
        assert_eq!(d.fired.len(), 1);
        // Two taps still are two taps.
        d.tap(5000.0, (x, y), None, 0);
        d.tap(5200.0, (x, y), None, 0);
        assert_eq!(d.fired[1..], [Swipe::Corner(c)]);
    }
}
#[test]
fn what_moves_presses_types_or_is_not_alone_does_not_rest() {
    let (x, y) = corners()[0];
    let rest = |change: &dyn Fn(&mut Desk), then: &[(usize, f64, f64)]| {
        let mut d = Desk::new(MORE);
        d.touch(1000.0, &[(0, x, y)]);
        change(&mut d);
        d.touch(1300.0, then);
        d.wait(2500.0);
        d.fired.len()
    };
    let still = [(0, x, y + 1.0)];
    assert_eq!(rest(&|_| {}, &still), 1);
    assert_eq!(rest(&|_| {}, &[(0, x + 3.5, y)]), 0);
    assert_eq!(rest(&|_| {}, &[(0, x, y), (1, 60.0, 40.0)]), 0);
    assert_eq!(rest(&|_| {}, &[]), 0);
    assert_eq!(rest(&|d| d.click(1200.0, true, true, 1), &still), 0);
    assert_eq!(rest(&|d| d.key = Some(1200.0), &still), 0);
}
/// Where the slide is from report to report.
fn slides(d: &Desk) -> Vec<i32> {
    d.fired.iter().filter_map(|s| if let Swipe::Slide { up, .. } = s { Some(*up) } else { None }).collect()
}
#[test]
fn a_finger_along_a_side_slides_without_steps() {
    for (right, x) in [(false, 3.0), (true, PAD.w - 3.0)] {
        for way in [1.0, -1.0] {
            let mut d = Desk::new(MORE);
            d.play(1000.0, 400.0, |t| vec![(0, x, 40.0 - way * t / 16.0)]);
            assert_eq!(d.fired[0], Swipe::Slide { right, up: 0 });
            assert_eq!(d.fired.last(), Some(&Swipe::SlideEnd));
            let up = slides(&d);
            // Half a millimetre with every report, from where it began on.
            assert!(up.windows(2).all(|w| w[1] - w[0] == 5 * way as i32), "{up:?}");
            assert!((160..=170).contains(&(up[up.len() - 1] * way as i32)), "{up:?}");
        }
    }
}
#[test]
fn only_a_lone_finger_on_the_very_side_slides() {
    let run = |f: &dyn Fn(f64) -> Vec<(usize, f64, f64)>, long: f64| {
        let mut d = Desk::new(MORE);
        d.play(1000.0, long, f);
        slides(&d).len()
    };
    assert!(run(&|t| vec![(0, 5.5, 20.0 + t / 10.0)], 400.0) > 0);
    // Seven millimetres in, 7 mm long, slanted, leaning in, with a second finger, dawdling.
    assert_eq!(run(&|t| vec![(0, 7.0, 20.0 + t / 10.0)], 400.0), 0);
    assert_eq!(run(&|t| vec![(0, 3.0, 20.0 + t / 60.0)], 400.0), 0);
    assert_eq!(run(&|t| vec![(0, 3.0 + t / 20.0, 20.0 + t / 10.0)], 400.0), 0);
    assert_eq!(run(&|t| vec![(0, 3.0 + t / 15.0, 20.0 + t / 10.0)], 400.0), 0);
    assert_eq!(run(&|t| vec![(0, 3.0, 20.0 + t / 10.0), (1, 5.0, 40.0 + t / 10.0)], 400.0), 0);
    assert_eq!(run(&|t| vec![(0, 3.0, 20.0 + t / 200.0)], 3000.0), 0);
    let mut d = Desk::new(MORE);
    d.key = Some(1000.0);
    d.play(1050.0, 400.0, |t| vec![(0, 3.0, 20.0 + t / 10.0)]);
    assert!(d.fired.is_empty());
    // A sweep from outside begins there too, and stays one.
    let mut d = Desk::new(MORE);
    d.play(1000.0, 200.0, |t| {
        let mut f = vec![(0, 2.0 + t / 4.0, 20.0)];
        if t > 40.0 {
            f.push((1, 2.0 + (t - 40.0) / 4.0, 40.0));
        }
        f
    });
    assert_eq!(d.fired, [LEFT]);
}

// ---- real fingers

/// Fingers with their places in millimetres.
type Places = Vec<(usize, f64, f64)>;
struct Report {
    at: f64,
    /// Which finger the driver takes it for, and its place.
    named: Places,
}
fn recorded() -> Vec<Report> {
    let mut now = 0.0;
    let lines = include_str!("recorded.txt").lines().filter(|l| !l.starts_with('#'));
    lines
        .map(|l| {
            let mut words = l.split(' ');
            now += words.next().unwrap().parse::<f64>().unwrap();
            let named = words.map(|w| {
                let (name, place) = w.split_once(':').unwrap();
                let (x, y) = place.split_once(',').unwrap();
                let part = |s: &str, side: f64| s.parse::<f64>().unwrap() / 100.0 * side;
                (name.parse().unwrap(), part(x, PAD.w), part(y, PAD.h))
            });
            Report { at: now, named: named.collect() }
        })
        .collect()
}
/// Numbers the fingers by following each from report to report. None goes 12 mm in between, and two are never so near.
fn numbered(all: &[Report]) -> Vec<(f64, Places)> {
    let (mut old, mut next): (Places, usize) = (vec![], 0);
    let mut out = vec![];
    for r in all {
        let mut now: Places = vec![];
        for f in &r.named {
            let far = |o: &(usize, f64, f64)| (o.1 - f.1).hypot(o.2 - f.2);
            let same = old.iter().filter(|o| far(o) < 12.0).min_by(|a, b| far(a).total_cmp(&far(b)));
            let id = same.map_or_else(
                || {
                    next += 1;
                    next
                },
                |o| o.0,
            );
            now.push((id, f.1, f.2));
        }
        old.clone_from(&now);
        out.push((r.at, now));
    }
    out
}
#[test]
fn seven_minutes_of_ordinary_use_run_nothing_and_hold_nothing_up() {
    let mut d = Desk::new(MORE);
    let mut held = 0;
    for (t, now) in numbered(&recorded()) {
        d.touch(t, &now);
        held += u32::from(d.holds);
    }
    assert_eq!(d.fired, []);
    // Only the stroke of three to the side, until it is clear that it does not go down.
    assert!(held < 10, "{held} reports of 4911");
    // The same with the whole hand further to the sides and into the corners. A finger that comes onto the pad in the
    // middle of a touch did come from outside, so such touches are left out.
    for dx in [-60.0, -45.0, -30.0, 20.0, 35.0, 45.0] {
        for dy in [-35.0, -20.0, 0.0, 30.0] {
            let (mut d, mut touch) = (Desk::new(ALL), vec![]);
            for (t, now) in numbered(&recorded()) {
                let now: Vec<_> = now.iter().map(|f| (f.0, f.1 + dx, f.2 + dy)).collect();
                let end = now.is_empty();
                touch.push((t, now));
                if end {
                    let on = |f: &(usize, f64, f64)| (0.0..=PAD.w).contains(&f.1) && (0.0..=PAD.h).contains(&f.2);
                    if touch.iter().all(|r| r.1.iter().all(on)) {
                        touch.iter().for_each(|r| d.touch(r.0, &r.1));
                    }
                    touch.clear();
                }
            }
            assert_eq!(d.fired, [], "moved by {dx}, {dy} mm");
        }
    }
}

/// A stroke of the recording with several fingers: its reports, turned so that the way it goes is the way asked for.
fn turned(from: f64, to: f64, turn: impl Fn((f64, f64)) -> (f64, f64), names: bool) -> Desk {
    let all = recorded();
    let followed = numbered(&all);
    let mut d = Desk::new(ALL);
    for (r, (_, now)) in all.iter().zip(&followed).filter(|(r, _)| (from..to).contains(&r.at)) {
        let now: Vec<_> = now
            .iter()
            .zip(&r.named)
            .map(|(f, n)| {
                let (x, y) = turn((f.1, f.2));
                (if names { n.0 } else { f.0 }, x, y)
            })
            .collect();
        d.touch(r.at, &now);
    }
    d.wait(to + 1000.0);
    d
}
#[test]
fn the_two_real_strokes_of_three_fingers_would_open_it_downwards() {
    // One went up, one to the left.
    let up = turned(176_440.0, 176_640.0, |(x, y)| (x, PAD.h - y), false);
    let left = turned(177_600.0, 177_770.0, |(x, y)| (y, 5.0 + PAD.w * 0.76 - x), false);
    assert_eq!((up.fired, left.fired), (vec![Swipe::Down], vec![Swipe::Down]));
    // As they were they belong to the system.
    assert!(turned(176_440.0, 177_770.0, |p| p, false).fired.is_empty());
}
/// The driver guesses which finger of the hand it sees, and guesses anew when another lands beside it. The recording has
/// that guess, which this file once took for the number of the finger.
#[test]
fn the_name_of_a_finger_is_not_its_number() {
    let all = recorded();
    let followed = numbered(&all);
    let mut renamed = 0;
    for (a, b) in (1..all.len()).map(|i| (i - 1, i)) {
        for (k, f) in followed[b].1.iter().enumerate() {
            let old = followed[a].1.iter().position(|o| o.0 == f.0);
            renamed += usize::from(old.is_some_and(|o| all[a].named[o].0 != all[b].named[k].0));
        }
    }
    // Ten times a finger got another name although it never left.
    assert_eq!(renamed, 10);
    // By that name the stroke upwards is no stroke of three fingers at all, whichever way it is turned.
    let turn = |(x, y): (f64, f64)| (x, PAD.h - y);
    let by = |names: bool| turned(176_440.0, 176_640.0, turn, names).fired;
    assert_eq!((by(false), by(true)), (vec![Swipe::Down], vec![]));
}

// ---- the way to macOS

/// Events are only made here, in memory. None is sent.
#[test]
fn fingers_are_told_apart_by_the_number_appkit_uses() {
    use objc2::runtime::AnyObject;
    use objc2_app_kit::NSEvent;
    use std::ffi::{c_char, c_int, CStr};
    type Hid = *mut c_void;
    extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
        fn CFRelease(v: *mut c_void);
    }
    // SAFETY: both strings end in zero; a library of the system stays loaded.
    let find = |lib: &CStr, name: &CStr| unsafe { dlsym(dlopen(lib.as_ptr(), 1), name.as_ptr()) };
    let kit = c"/System/Library/Frameworks/IOKit.framework/IOKit";
    let sky = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
    let (hand, finger) =
        (find(kit, c"IOHIDEventCreateDigitizerEvent"), find(kit, c"IOHIDEventCreateDigitizerFingerEvent"));
    let (append, put) = (find(kit, c"IOHIDEventAppendEvent"), find(sky, c"SLEventSetIOHIDEvent"));
    if [hand, finger, append, put].iter().any(|p| p.is_null()) {
        return;
    }
    let make = |index: u32, name: u32| {
        type Hand = unsafe extern "C" fn(
            *const c_void,
            u64,
            u32,
            u32,
            u32,
            u32,
            u32,
            f64,
            f64,
            f64,
            f64,
            f64,
            u8,
            u8,
            u32,
        ) -> Hid;
        type Finger =
            unsafe extern "C" fn(*const c_void, u64, u32, u32, u32, f64, f64, f64, f64, f64, u8, u8, u32) -> Hid;
        let none = std::ptr::null();
        // SAFETY: the signatures are those of the open-source IOHIDFamily headers; both events are released once.
        unsafe {
            let hand = std::mem::transmute::<*mut c_void, Hand>(hand);
            let finger = std::mem::transmute::<*mut c_void, Finger>(finger);
            let append = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Hid, Hid, u32)>(append);
            let put = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(&CGEvent, Hid)>(put);
            let whole = hand(none, 1, 3, 0, 0, 7, 0, 0.0, 0.0, 0.0, 0.0, 0.0, 1, 1, 0);
            let one = finger(none, 1, index, name, 7, 0.25, 0.10, 0.0, 0.0, 0.0, 1, 1, 0);
            append(whole, one, 0);
            let e = CGEvent::new(None).unwrap();
            CGEvent::set_type(Some(&e), CGEventType(TOUCHES));
            put(&e, whole);
            CFRelease(one);
            CFRelease(whole);
            e
        }
    };
    autoreleasepool(|_| {
        let seen = |index, name| {
            let e = make(index, name);
            let c = hardware::contacts(&e).unwrap()[0];
            assert!((c.x - 0.25).abs() < 1e-3 && (c.y - 0.10).abs() < 1e-3);
            assert_eq!((c.index, c.name), (index as usize, name as usize));
            let touch = NSEvent::eventWithCGEvent(&e).and_then(|n| n.allTouches().anyObject());
            (c.index, touch.map(|t| t.identity()))
        };
        let (one, renamed, other) = (seen(4, 2), seen(4, 3), seen(5, 2));
        assert!(one.0 == renamed.0 && one.0 != other.0);
        if let (Some(a), Some(b), Some(c)) = (one.1, renamed.1, other.1) {
            // SAFETY: every object can be asked whether it equals another.
            let same = |x: &AnyObject, y: &AnyObject| -> bool { unsafe { objc2::msg_send![x, isEqual: y] } };
            assert!(same(&a, &b) && !same(&a, &c), "AppKit goes by another field");
        }
    });
}
#[test]
fn the_pad_tells_its_size() {
    // A Mac without a trackpad has none.
    let Some(p) = hardware::pad() else { return };
    assert!((90.0..200.0).contains(&p.w) && (60.0..140.0).contains(&p.h) && p.w > p.h, "{p:?}");
}
/// A tap that only listens, for a kind of event nobody sends.
fn idle_job() -> Job {
    let path = std::env::temp_dir().join(format!("ol-pad-{}-{:?}", std::process::id(), std::thread::current().id()));
    let log = std::fs::File::create(&path).unwrap();
    let _ = std::fs::remove_file(path);
    let (door, tell, lost) = (CGEventTapLocation::SessionEventTap, Arc::new(|_| {}), Box::new(|| {}));
    Job { door, mask: 1 << 18, wanted: ALL, unmeant: Arc::new(|| [false; 2]), tell, lost, log: Some(log) }
}
#[test]
fn it_stops_right_after_it_started_and_never_listens_unheard() {
    let began = Instant::now();
    for _ in 0..150 {
        if start(idle_job()).is_err() {
            return;
        }
        stop();
    }
    assert!(began.elapsed() < Duration::from_secs(20));
    // Nobody waits any more when it is ready: it ends by itself.
    let (ready, started) = sync_channel(0);
    drop(started);
    let thread = std::thread::spawn(move || run(idle_job(), &ready));
    let began = Instant::now();
    while !thread.is_finished() {
        assert!(began.elapsed() < Duration::from_secs(5), "it goes on listening");
        std::thread::sleep(Duration::from_millis(5));
    }
}
