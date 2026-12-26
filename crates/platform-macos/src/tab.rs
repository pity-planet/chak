//! The tab on the free side of a Slide Over card, for whoever has only a mouse: a small bulge in its rim that opens
//! under the pointer into a few named buttons. It hangs on the rim as everything else hangs on the screen, and covers
//! nothing of the app in the card.

use crate::blob::{every, quietly, Align, Arm, Body, Side, Stage, Weight, CALM, LIVELY};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CALayer;
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Back into the edge.
    In,
    Next,
    /// Wider, or as wide as before.
    Width,
    /// Out of Slide Over: an ordinary window again.
    Out,
}

const SIZE: (f64, f64) = (150.0, 200.0);
const MIDDLE: f64 = SIZE.1 / 2.0;
const ROW: f64 = 34.0;
const REST: (f64, f64) = (26.0, 16.0);
const WIDE: f64 = 118.0;

fn body(half: f64, depth: f64) -> Body {
    let arm = Arm { at: MIDDLE, thick: 10.0, reach: 0.0 };
    Body { from: MIDDLE - half, to: MIDDLE + half, depth, arm }
}
/// The buttons there are, with our icon and a word for each.
fn rows(edge: Edge, many: bool, wide: bool) -> Vec<(Tool, &'static str, &'static str)> {
    let mut all = vec![(Tool::In, if edge == Edge::Right { "right" } else { "left" }, "넣기")];
    if many {
        all.push((Tool::Next, "stack", "다음 앱"));
    }
    all.push((Tool::Width, if wide { "minus" } else { "plus" }, if wide { "좁게" } else { "넓게" }));
    all.push((Tool::Out, "out", "창으로 꺼내기"));
    all
}
/// Which row lies at so much along the side.
fn row_at(along: f64, count: usize) -> Option<usize> {
    let i = (along - (MIDDLE - count as f64 * ROW / 2.0)) / ROW;
    (i >= 0.0 && i < count as f64).then_some(i as usize)
}

pub struct Tab {
    stage: Stage,
    tools: Vec<Tool>,
    chevron: Retained<CALayer>,
    list: Retained<CALayer>,
    plates: Vec<Retained<CALayer>>,
    open: Cell<bool>,
    at: Cell<Option<usize>>,
    pick: Box<dyn Fn(Tool)>,
    me: RefCell<Weak<Tab>>,
}

impl Tab {
    /// `side` is the free side of the rim: where it is, and between which heights.
    pub fn new(
        m: MainThreadMarker,
        edge: Edge,
        card: &Rect,
        rim: f64,
        (many, wide): (bool, bool),
        pick: impl Fn(Tool) + 'static,
    ) -> Rc<Self> {
        // The stage hangs on a side of a screen, so it is told of one that ends where the rim does.
        let (side, x) = match edge {
            Edge::Right => (Side::Right, card.x - rim - SIZE.0 + 0.5),
            Edge::Left => (Side::Left, card.x + card.w + rim - 0.5),
        };
        let stage = Stage::new(m, side, SIZE, body(REST.0, 0.0), Hue::Sky);
        let ground = Rect::new(x, card.y, SIZE.0, card.h);
        stage.arrange(m, &ground, card.y + card.h / 2.0, SIZE);
        stage.name("Slide Over 버튼");
        let all = rows(edge, many, wide);
        let chevron = stage.icon(all[0].1, 11.0, stage.point(MIDDLE, REST.1 / 2.0));
        let list = CALayer::new();
        list.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(SIZE.0, SIZE.1)));
        let top = MIDDLE - all.len() as f64 * ROW / 2.0;
        let mut plates = Vec::new();
        for (i, (_, icon, word)) in all.iter().enumerate() {
            let frame = stage.rect(top + ROW * i as f64 + 2.0, 8.0, ROW - 4.0, WIDE - 16.0);
            let plate = stage.plate(frame, (ROW - 4.0) / 2.0, 0.2);
            plate.setOpacity(0.0);
            let y = frame.origin.y + frame.size.height / 2.0;
            let sign = stage.icon(icon, 11.0, NSPoint::new(frame.origin.x + 16.0, y));
            let place = NSPoint::new(frame.origin.x + 29.0, y - 8.0);
            let room = NSRect::new(place, NSSize::new(frame.size.width - 32.0, 16.0));
            let text = stage.text(word, 12.0, Weight::Medium, 1.0, room, Align::Left);
            [&plate, &sign].into_iter().for_each(|l| list.addSublayer(l));
            list.addSublayer(&text);
            plates.push(plate);
        }
        quietly(|| {
            list.setOpacity(0.0);
            stage.content.addSublayer(&chevron);
            stage.content.addSublayer(&list);
        });
        stage.clip();
        let tools = all.iter().map(|r| r.0).collect();
        let me = Rc::new(Self {
            stage,
            tools,
            chevron,
            list,
            plates,
            open: Cell::new(false),
            at: Cell::new(None),
            pick: Box::new(pick),
            me: RefCell::default(),
        });
        *me.me.borrow_mut() = Rc::downgrade(&me);
        let (enter, click) = (Rc::downgrade(&me), Rc::downgrade(&me));
        me.stage.on_enter(move || enter.upgrade().into_iter().for_each(|t| t.unfold()));
        me.stage.on_click(move |x, y| {
            let Some(t) = click.upgrade() else { return };
            let (x, y) = t.stage.inside(x, y);
            let along = t.stage.place(x, y).0;
            let hit = if t.open.get() { row_at(along, t.tools.len()) } else { Some(0) };
            if let Some(tool) = hit.and_then(|i| t.tools.get(i)) {
                t.fold();
                (t.pick)(*tool);
            }
        });
        me
    }
    pub fn show(&self, on: bool, reduce: bool) {
        self.stage.set_reduce(reduce);
        if on {
            self.stage.order(true);
            self.stage.bend(body(REST.0, REST.1), LIVELY);
            return;
        }
        self.open.set(false);
        quietly(|| {
            self.list.setOpacity(0.0);
            self.chevron.setOpacity(1.0);
        });
        self.stage.bend(body(REST.0, 0.0), CALM);
        self.stage.order(false);
    }
    fn spread(&self) {
        self.stage.bend(body(self.tools.len() as f64 * ROW / 2.0 + 6.0, WIDE), LIVELY);
        self.stage.leave(&self.chevron, 0.08, 1.0);
        quietly(|| self.list.setOpacity(1.0));
        self.stage.arrive(&self.list, 0.08, 1.0);
    }
    fn unfold(&self) {
        if self.open.replace(true) {
            return;
        }
        self.spread();
        self.point();
        let me = self.me.borrow().clone();
        let away = Cell::new(0);
        every(0.05, move || {
            let Some(t) = me.upgrade().filter(|t| t.open.get()) else { return false };
            away.set(if t.stage.touched() { 0 } else { away.get() + 1 });
            if away.get() > 5 {
                t.fold();
                return false;
            }
            t.point();
            true
        });
    }
    fn fold(&self) {
        if !self.open.replace(false) {
            return;
        }
        self.at.set(None);
        self.stage.leave(&self.list, 0.08, 1.0);
        quietly(|| self.chevron.setOpacity(1.0));
        self.stage.arrive(&self.chevron, 0.12, 1.0);
        self.stage.bend(body(REST.0, REST.1), CALM);
        self.stage.shine(MIDDLE, -20.0, 0.0, (60.0, 40.0));
    }
    /// The light goes to the button under the pointer.
    fn point(&self) {
        let (x, y) = self.stage.pointer();
        let at = row_at(self.stage.place(x, y).0, self.tools.len()).filter(|_| self.stage.touched());
        if at == self.at.replace(at) {
            return;
        }
        for (i, p) in self.plates.iter().enumerate() {
            p.setOpacity(if Some(i) == at { 1.0 } else { 0.0 });
        }
        if let Some(i) = at {
            crate::actions::knock(false);
            let along = MIDDLE + (i as f64 + 0.5 - self.tools.len() as f64 / 2.0) * ROW;
            self.stage.shine(along, WIDE / 2.0, 0.55, (96.0, 60.0));
        }
    }
}
/// One by itself, for photographs; `open` shows its buttons.
#[cfg(feature = "probe")]
pub fn pose(m: MainThreadMarker, edge: Edge, card: Rect, open: bool) -> isize {
    thread_local! { static POSED: RefCell<Option<Rc<Tab>>> = const { RefCell::new(None) }; }
    let t = Tab::new(m, edge, &card, 6.0, (true, false), |_| {});
    t.show(true, false);
    if open {
        t.spread();
        t.plates[0].setOpacity(1.0);
        t.stage.shine(MIDDLE - 1.5 * ROW, WIDE / 2.0, 0.55, (96.0, 60.0));
    }
    let id = t.stage.number();
    POSED.set(Some(t));
    id
}
impl Drop for Tab {
    fn drop(&mut self) {
        self.stage.order(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_first_button_puts_it_in_and_points_there() {
        for (edge, icon) in [(Edge::Right, "right"), (Edge::Left, "left")] {
            let all = rows(edge, false, false);
            assert_eq!((all[0].0, all[0].1, all.len()), (Tool::In, icon, 3));
            assert!(all.iter().all(|r| r.0 != Tool::Next));
        }
        assert_eq!(rows(Edge::Left, true, true).iter().filter(|r| r.0 == Tool::Next || r.2 == "좁게").count(), 2);
    }
    #[test]
    fn a_press_finds_its_row_and_nothing_beside() {
        let top = MIDDLE - 2.0 * ROW;
        let found = [-1.0, 1.0, ROW - 1.0, ROW + 1.0, 4.0 * ROW - 1.0, 4.0 * ROW + 1.0].map(|d| row_at(top + d, 4));
        assert_eq!(found, [None, Some(0), Some(0), Some(1), Some(3), None]);
        // All of it fits on the stage.
        assert!(4.0 * ROW + 12.0 < SIZE.1 && WIDE < SIZE.0);
    }
}
