//! The sign for the volume and brightness keys: the same slider the app has, as a drop that flows out of the edge of the
//! screen when a key is pressed and goes back a moment after the last one. It never takes a click or the keyboard.

use crate::blob::{animate, follow, quietly, Arm, Body, Motion, Side, Stage, CALM, LIVELY};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CALayer;
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

/// Thin, black and white: the one place without a light, because it is seen over everything else and only for a moment.
const SIZE: (f64, f64) = (72.0, 260.0);
const MIDDLE: f64 = SIZE.1 / 2.0;
const HALF: f64 = 74.0;
const DEPTH: f64 = 16.0;
/// Width and length of the bar.
const BAR: (f64, f64) = (5.0, 122.0);
/// Half the length and the depth of the form for a picture, and the size of that.
const SIGN: (f64, f64) = (36.0, 48.0);
const PICTURE: f64 = 22.0;
/// Seconds it stays after the last press.
const STAY: f64 = 1.3;

struct Hud {
    stage: Stage,
    /// Half the length and the depth of the form when it is out.
    form: Cell<(f64, f64)>,
    track: Retained<CALayer>,
    /// Grows from the foot of the bar.
    fill: Retained<CALayer>,
    /// In place of the bar: what was switched, and a number.
    signs: RefCell<Vec<Retained<CALayer>>>,
    last: Cell<Instant>,
    out: Cell<bool>,
    screen: Cell<Rect>,
}
thread_local! {
    /// One at each side; both may be out at once.
    static HUDS: RefCell<[Option<Rc<Hud>>; 2]> = const { RefCell::new([None, None]) };
}

fn body(half: f64, depth: f64) -> Body {
    let arm = Arm { at: MIDDLE, thick: 10.0, reach: 0.0 };
    Body { from: MIDDLE - half, to: MIDDLE + half, depth, arm }
}
fn length(level: f64) -> f64 {
    level.clamp(0.0, 1.0) * BAR.1
}

impl Hud {
    fn new(m: MainThreadMarker, edge: Edge) -> Rc<Self> {
        let side = if edge == Edge::Left { Side::Left } else { Side::Right };
        let stage = Stage::new(m, side, SIZE, body(16.0, 0.0), Hue::Steel);
        stage.let_through();
        let (from, across) = (MIDDLE - BAR.1 / 2.0, (DEPTH - BAR.0) / 2.0);
        let track = stage.plate(stage.rect(from, across, BAR.1, BAR.0), BAR.0 / 2.0, 0.24);
        let fill = stage.plate(stage.rect(from, across, BAR.1, BAR.0), BAR.0 / 2.0, 1.0);
        quietly(|| {
            fill.setAnchorPoint(NSPoint::new(0.5, 1.0));
            fill.setPosition(stage.point(from + BAR.1, DEPTH / 2.0));
            for l in [&track, &fill] {
                stage.content.addSublayer(l);
            }
            stage.content.setOpacity(0.0);
        });
        stage.clip();
        Rc::new(Self {
            stage,
            form: Cell::new((HALF, DEPTH)),
            track,
            fill,
            signs: RefCell::default(),
            last: Cell::new(Instant::now()),
            out: Cell::new(false),
            screen: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
        })
    }
    fn draw(&self, level: f64, first: bool) {
        let size = NSSize::new(BAR.0, length(level));
        // SAFETY: only read, and at once.
        let was = unsafe { self.fill.presentationLayer() }.map_or(size.height, |p| p.bounds().size.height);
        quietly(|| self.fill.setBounds(NSRect::new(NSPoint::ZERO, size)));
        if !first {
            animate(&self.fill, "bounds.size.height", was, size.height, Motion::Spring(420.0, 38.0), 0.0);
        }
    }
    /// What stands in the form from now on: nothing for the bar. One form for both, which bends from one into the other.
    fn write(&self, signs: Vec<Retained<CALayer>>, form: (f64, f64)) {
        let bar = if signs.is_empty() { 1.0 } else { 0.0 };
        quietly(|| {
            self.signs.borrow().iter().for_each(|l| l.removeFromSuperlayer());
            [&self.track, &self.fill].iter().for_each(|l| l.setOpacity(bar));
            signs.iter().for_each(|l| self.stage.content.addSublayer(l));
        });
        *self.signs.borrow_mut() = signs;
        if self.form.replace(form) != form && self.out.get() {
            self.stage.bend(body(form.0, form.1), LIVELY);
        }
    }
    fn come(self: &Rc<Self>) {
        self.stage.order(true);
        if self.out.replace(true) {
            return;
        }
        let out = |h: &Self| body(h.form.get().0, h.form.get().1);
        self.stage.bend(out(self), LIVELY);
        quietly(|| self.stage.content.setOpacity(1.0));
        self.stage.arrive(&self.stage.content, 0.07, 1.0);
        let me = Rc::downgrade(self);
        let gone = Cell::new(None::<Instant>);
        follow(move || {
            let Some(h) = me.upgrade() else { return false };
            if h.last.get().elapsed().as_secs_f64() < STAY {
                // Pressed again while it was going: it turns around.
                if gone.take().is_some() {
                    h.stage.bend(out(&h), LIVELY);
                    quietly(|| h.stage.content.setOpacity(1.0));
                    h.stage.arrive(&h.stage.content, 0.0, 1.0);
                }
                return true;
            }
            match gone.get() {
                None => {
                    gone.set(Some(Instant::now()));
                    h.stage.leave(&h.stage.content, 0.1, 1.0);
                    h.stage.bend(body(16.0, 0.0), CALM);
                }
                Some(t) if t.elapsed().as_secs_f64() > 0.7 => {
                    h.out.set(false);
                    h.stage.order(false);
                    return false;
                }
                Some(_) => {}
            }
            true
        });
    }
}

/// Shows a level at an edge of a screen, or changes what is shown; without sound the bar is empty. `end` says that the
/// key can do no more: the form gives a little and comes back.
pub fn show(m: MainThreadMarker, screen: Rect, edge: Edge, level: f64, end: bool, reduce: bool) {
    let (hud, first) = take(m, screen, edge, reduce);
    hud.write(Vec::new(), (HALF, DEPTH));
    hud.draw(level, first);
    hud.come();
    if end && !first {
        let up = level > 0.5;
        let mut b = body(HALF, DEPTH);
        if up {
            b.from -= 7.0;
        } else {
            b.to += 7.0;
        }
        hud.stage.bend(b, Motion::Spring(900.0, 60.0));
        let h = Rc::downgrade(&hud);
        let start = Instant::now();
        follow(move || {
            if start.elapsed().as_secs_f64() < 0.07 {
                return true;
            }
            if let Some(h) = h.upgrade().filter(|h| h.last.get().elapsed().as_secs_f64() < STAY) {
                h.stage.bend(body(HALF, DEPTH), Motion::Spring(300.0, 18.0));
            }
            false
        });
    }
}

fn take(m: MainThreadMarker, screen: Rect, edge: Edge, reduce: bool) -> (Rc<Hud>, bool) {
    let hud =
        HUDS.with_borrow_mut(|h| h[usize::from(edge == Edge::Right)].get_or_insert_with(|| Hud::new(m, edge)).clone());
    hud.stage.set_reduce(crate::panel::reduced(reduce));
    hud.last.set(Instant::now());
    let first = !hud.out.get();
    if first || hud.screen.get() != screen {
        hud.screen.set(screen);
        hud.stage.arrange(m, &screen, screen.y + screen.h / 2.0, SIZE);
    }
    (hud, first)
}

/// Shows at the right edge that something was switched which is seen nowhere else, with one of our icons and perhaps a
/// number below it.
pub fn sign(m: MainThreadMarker, screen: Rect, icon: &str, number: Option<u32>, reduce: bool) {
    let (hud, _) = take(m, screen, Edge::Right, reduce);
    let lift = if number.is_some() { 10.0 } else { 0.0 };
    let mut all = vec![hud.stage.icon(icon, PICTURE, hud.stage.point(MIDDLE - lift, SIGN.1 / 2.0))];
    if let Some(n) = number {
        let text = n.to_string();
        // Two digits of dots are 14 dots wide and 10 high.
        let (tall, wide) = (12.0, text.len() as f64 * 8.0 - 2.0);
        let middle = hud.stage.point(MIDDLE + 16.0, SIGN.1 / 2.0);
        let at = NSPoint::new(middle.x - wide * tall / 20.0, middle.y - tall / 2.0);
        all.push(hud.stage.dots(&text, tall, at));
    }
    hud.write(all, SIGN);
    hud.come();
}

#[cfg(feature = "probe")]
pub fn window(_: MainThreadMarker) -> Option<isize> {
    HUDS.with_borrow(|h| h.iter().flatten().find(|h| h.stage.is_visible()).map(|h| h.stage.number()))
}
#[cfg(feature = "probe")]
pub fn slow(_: MainThreadMarker, speed: f32) {
    HUDS.with_borrow(|h| h.iter().flatten().for_each(|h| h.stage.slow(speed)));
}

/// Keep independent signs alive together while identifying the arrangement.
pub(crate) fn identify(m: MainThreadMarker, frames: Vec<Rect>) {
    let mut signs = Vec::new();
    for (index, r) in frames.into_iter().enumerate() {
        let hud = Hud::new(m, Edge::Right);
        hud.stage.arrange(m, &r, r.y + r.h / 2., SIZE);
        let text = (index + 1).to_string();
        let middle = hud.stage.point(MIDDLE, SIGN.1 / 2.);
        let at = NSPoint::new(middle.x - (text.len() as f64 * 8. - 2.), middle.y - 10.);
        hud.write(vec![hud.stage.dots(&text, 20., at)], SIGN);
        hud.come();
        signs.push(hud);
    }
    let start = Instant::now();
    follow(move || !signs.is_empty() && start.elapsed().as_secs_f64() < 2.2);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_bar_is_full_at_most_and_lies_inside_the_form() {
        assert_eq!((length(0.0), length(1.0), length(7.0), length(-1.0)), (0.0, BAR.1, BAR.1, 0.0));
        assert!(BAR.1 < 2.0 * HALF - 16.0 && BAR.0 < DEPTH / 2.0);
        assert!(PICTURE < SIGN.1 - 16.0 && SIGN.1 < SIZE.0 && 2.0 * SIGN.0 > 10.0 + 16.0 + PICTURE);
    }
}
