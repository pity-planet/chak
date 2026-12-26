//! What the app has to say right now, such as an alarm or a timer that ended: a drop that comes out of the upper edge of
//! the screen, spreads, and goes back once it was answered or its time is over. It never takes the keyboard.

use crate::blob::{follow, quietly, Align, Arm, Body, Motion, Side, Stage, Weight, CALM, LIVELY};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::NSColor;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, CATextLayer};
use ol_core::window::Rect;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// One of our pixel icons.
    pub icon: String,
    pub title: String,
    pub text: String,
    /// One or two; the first is the answer to be expected.
    pub buttons: Vec<String>,
    pub hue: Hue,
    /// Seconds until it goes by itself. Without them it stays until answered, and moves like something that rings.
    pub hold: Option<f64>,
}
/// Hears which button was pressed, or nothing when its time was over.
type Listener = Arc<dyn Fn(Option<usize>) + Send + Sync>;

const SIZE: (f64, f64) = (520.0, 150.0);
const MIDDLE: f64 = SIZE.0 / 2.0;
const DEPTH: f64 = 82.0;
const WIDE: f64 = 196.0;
const BUTTON: (f64, f64) = (74.0, 38.0);

struct Island {
    stage: Stage,
    drawn: Retained<CALayer>,
    spots: Vec<NSRect>,
    listener: Listener,
    rings: bool,
    gone: Cell<bool>,
}
thread_local! {
    static ISLAND: RefCell<Option<Rc<Island>>> = const { RefCell::new(None) };
}

fn due(elapsed: f64, hold: f64, touched: bool) -> bool {
    elapsed >= hold && !touched
}
#[test]
fn wait_while_reading() {
    assert!(!due(3599., 3600., false));
    assert!(!due(3601., 3600., true));
    assert!(due(3601., 3600., false));
}
fn body(half: f64, depth: f64) -> Body {
    let arm = Arm { at: MIDDLE, thick: 10.0, reach: 0.0 };
    Body { from: MIDDLE - half, to: MIDDLE + half, depth, arm }
}

impl Island {
    fn leave(self: &Rc<Self>) {
        if self.gone.replace(true) {
            return;
        }
        self.stage.leave(&self.drawn, 0.1, 1.0);
        self.stage.bend(body(26.0, 0.0), CALM);
        let weak = Rc::downgrade(self);
        crate::blob::every(0.67, move || {
            if let Some(i) = weak.upgrade() {
                i.stage.order(false);
            }
            false
        });
        self.stage.shine(MIDDLE, -70.0, 0.0, (150.0, 90.0));
    }
    fn answer(self: &Rc<Self>, which: Option<usize>) {
        if !self.gone.get() {
            self.leave();
            (self.listener)(which);
        }
    }
}

fn write(stage: &Stage, note: &Note) -> (Retained<CALayer>, Vec<NSRect>) {
    let all = CALayer::new();
    all.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(SIZE.0, SIZE.1)));
    let left = MIDDLE - WIDE + 22.0;
    let mid = DEPTH / 2.0 + 2.0;
    let sign = stage.icon(&note.icon, 26.0, NSPoint::new(left + 15.0, mid));
    let pressed = note.buttons.len() as f64 * (BUTTON.0 + 8.0);
    let right = MIDDLE + WIDE - 14.0;
    let room = right - pressed - (left + 44.0) - 6.0;
    let at = |y: f64, h: f64| NSRect::new(NSPoint::new(left + 44.0, y), NSSize::new(room, h));
    // A time stands in dots, like every large figure of the app.
    let clock = crate::pix::is_figure(&note.title);
    let title = if clock {
        stage.dots(&note.title, 25.0, NSPoint::new(left + 45.0, mid - 26.0))
    } else {
        layer(stage.text(&note.title, 16.0, Weight::Bold, 1.0, at(mid - 21.0, 21.0), Align::Left))
    };
    let below = if clock { mid + 6.0 } else { mid + 2.0 };
    let text = stage.text(&note.text, 12.5, Weight::Medium, 0.84, at(below, 17.0), Align::Left);
    let mut lines: Vec<Retained<CALayer>> = vec![sign, title, layer(text)];
    let mut spots = Vec::new();
    for (i, name) in note.buttons.iter().take(2).enumerate() {
        // The expected answer is the outer one.
        let x = right - (i as f64 + 1.0) * (BUTTON.0 + 8.0) + 8.0;
        let frame = NSRect::new(NSPoint::new(x, mid - BUTTON.1 / 2.0), NSSize::new(BUTTON.0, BUTTON.1));
        let plate = stage.plate(frame, BUTTON.1 / 2.0, if i == 0 { 1.0 } else { 0.2 });
        let inner = NSRect::new(NSPoint::new(0.0, 10.5), NSSize::new(BUTTON.0, 18.0));
        let word = stage.text(name, 13.0, Weight::Bold, 1.0, inner, Align::Center);
        if i == 0 {
            word.setForegroundColor(Some(&NSColor::blackColor().CGColor()));
        }
        plate.addSublayer(&word);
        lines.push(plate);
        spots.push(frame);
    }
    for (i, l) in lines.iter().enumerate() {
        all.addSublayer(l);
        stage.arrive(l, 0.2 + 0.04 * i as f64, 0.7);
    }
    (all, spots)
}
fn layer(l: Retained<CATextLayer>) -> Retained<CALayer> {
    Retained::into_super(l)
}

/// Shows a note on a screen. One that is still up goes at once and hears nothing.
pub fn show(m: MainThreadMarker, screen: Rect, note: &Note, reduce: bool, listener: Listener) {
    hide(m);
    let stage = Stage::new(m, Side::Top, SIZE, body(26.0, 0.0), note.hue);
    stage.set_reduce(crate::panel::reduced(reduce));
    stage.name(&format!("{}. {}", note.title, note.text));
    stage.arrange(m, &screen, screen.x + screen.w / 2.0, SIZE);
    let (drawn, spots) = write(&stage, note);
    stage.content.addSublayer(&drawn);
    stage.clip();
    let me = Rc::new(Island { stage, drawn, spots, listener, rings: note.hold.is_none(), gone: Cell::new(false) });
    let weak = Rc::downgrade(&me);
    me.stage.on_click(move |x, y| {
        let Some(i) = weak.upgrade() else { return };
        let (x, y) = i.stage.inside(x, y);
        let hit = |r: &NSRect| {
            (r.origin.x..=r.origin.x + r.size.width).contains(&x)
                && (r.origin.y..=r.origin.y + r.size.height).contains(&y)
        };
        if let Some(n) = i.spots.iter().position(hit) {
            i.answer(Some(n));
        }
    });
    let weak = Rc::downgrade(&me);
    // The answer of the screen reader's press.
    me.stage.on_press(move || {
        if let Some(i) = weak.upgrade() {
            i.answer(Some(0));
        }
    });
    me.stage.order(true);
    // First a drop falls out of the edge, and while it is still falling it spreads.
    me.stage.bend(body(58.0, 46.0), LIVELY);
    me.stage.shine(MIDDLE, 40.0, 0.62, (120.0, 90.0));
    let (hold, start) = (note.hold, Instant::now());
    let step = Cell::new(0u32);
    let weak = Rc::downgrade(&me);
    follow(move || {
        let Some(i) = weak.upgrade() else { return false };
        let t = start.elapsed().as_secs_f64();
        if i.gone.get() {
            return false;
        }
        if step.get() == 0 && t > 0.13 {
            step.set(1);
            i.stage.bend(body(WIDE, DEPTH), Motion::Spring(230.0, 22.0));
            i.stage.shine(MIDDLE - WIDE * 0.5, DEPTH * 0.72, 0.5, (250.0, 105.0));
        }
        // Something that rings sways with its sound, and the light goes from side to side with it.
        let beat = (t / 0.95) as u32;
        if i.rings && beat > step.get() {
            step.set(beat);
            let to = if beat.is_multiple_of(2) { -1.0 } else { 1.0 };
            i.stage.bend(body(WIDE + 5.0 * to, DEPTH + 3.0 * to), Motion::Spring(260.0, 14.0));
            i.stage.shine(MIDDLE + WIDE * 0.62 * to, DEPTH * 0.72, 0.5, (250.0, 105.0));
        }
        if let Some(h) = hold.filter(|_| step.get() > 0) {
            let weak = weak.clone();
            crate::blob::every(0.25, move || {
                let Some(i) = weak.upgrade().filter(|i| !i.gone.get()) else { return false };
                if due(start.elapsed().as_secs_f64(), h, i.stage.touched()) {
                    i.answer(None);
                    return false;
                }
                true
            });
            return false;
        }
        true
    });
    ISLAND.with_borrow_mut(|s| *s = Some(me));
}
/// Takes away what is up without an answer.
pub fn hide(_: MainThreadMarker) {
    if let Some(i) = ISLAND.with_borrow_mut(Option::take) {
        i.gone.set(true);
        quietly(|| i.stage.order(false));
    }
}
/// Lets it go back into the edge without an answer, after it was given somewhere else.
pub fn dismiss(_: MainThreadMarker) {
    if let Some(i) = ISLAND.with_borrow(Clone::clone) {
        i.leave();
    }
}

#[cfg(feature = "probe")]
pub fn slow(_: MainThreadMarker, speed: f32) {
    if let Some(i) = ISLAND.with_borrow(Clone::clone) {
        i.stage.slow(speed);
    }
}
/// The window while something is up, and where the first button is on the screen.
#[cfg(feature = "probe")]
pub fn window(_: MainThreadMarker) -> Option<(isize, (f64, f64))> {
    let i = ISLAND.with_borrow(Clone::clone).filter(|i| i.stage.is_visible())?;
    let r = i.spots.first()?;
    let c = NSPoint::new(r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height / 2.0);
    let (x, y) = i.stage.on_screen(c);
    Some((i.stage.number(), (x, y)))
}
