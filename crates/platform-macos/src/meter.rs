//! How much the coding assistants have used, in the frame of the screen: a dot at the edge that swells into a column of
//! rings under the pointer, an arm with the figures of the ring that is pointed at, and a sheet with the whole account.
//! It is all one shape; see `blob`. Taken hold of, it is a drop in the hand that can be let go at any height of either
//! edge.

use crate::blob::{
    animate, centered, covers, ease, follow, quietly, Align, Arm, Body, Motion, Side, Stage, Weight, CALM, END, LIVELY,
};
use crate::light::Hue;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSEvent};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, CAShapeLayer};
use ol_core::window::{Edge, Rect};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Instant;

/// One window of a plan: "5시간", 0.47, "47%", "2시간 10분 뒤 초기화".
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub name: &'static str,
    pub share: f64,
    pub value: String,
    pub reset: String,
}
/// How far the plan of one assistant is used.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub name: String,
    pub bars: Vec<Bar>,
    /// How old the figures are, or without any how to get them.
    pub note: String,
    pub color: [f64; 3],
}
#[derive(Debug, Clone, PartialEq)]
pub enum Says {
    /// Two figures, each with its caption.
    Figures([(String, String); 2]),
    Plan(Plan),
}
/// One ring and what its arm says.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub name: String,
    /// 0 to 1, for the ring itself.
    pub share: f64,
    pub label: String,
    /// A second, thinner ring around it, and the line for it.
    pub second: Option<(f64, String)>,
    pub says: Says,
    pub color: [f64; 3],
    /// The app whose mark stands in the ring.
    pub app: Option<String>,
}
/// The sheet: the plans and the choices, and folded behind them a table and a budget.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub plans: Vec<Plan>,
    pub period: usize,
    pub show: usize,
    pub rows: Vec<[String; 3]>,
    pub total: [String; 2],
    pub budget: String,
    pub note: String,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MeterEvent {
    /// The pointer came to the dot, or it has been open for a while; fresh numbers are wanted.
    Opened,
    Period(usize),
    Show(usize),
    /// One step less or more.
    Budget(i32),
    Moved(Edge),
    /// Let go there by hand: the edge, and the height as a share of the usable one. It is already there.
    Placed(Edge, f64),
}
pub type Listener = Arc<dyn Fn(MeterEvent) + Send + Sync>;

const PERIODS: [&str; 3] = ["오늘", "7일", "30일"];
const SHOWS: [&str; 3] = ["한도", "금액", "토큰"];
const EDGES: [&str; 2] = ["왼쪽", "오른쪽"];

const SIZE: (f64, f64) = (300.0, 520.0);
const MIDDLE: f64 = SIZE.1 / 2.0;
/// The dot: just enough to be found.
const NUB: (f64, f64) = (16.0, 66.0);
const DEPTH: f64 = 58.0;
const ROW: f64 = 82.0;
const RING: f64 = 18.0;
const REACH: f64 = 218.0;
const SHEET: (f64, f64) = (272.0, 408.0);
/// How long the pointer may be away before everything goes back.
const AWAY: f64 = 0.4;
/// Seconds after which what is open wants fresh numbers.
const OLD: f64 = 60.0;
/// The nearest the middle of the dot comes to the ends of its edge.
const MARGIN: f64 = NUB.1 / 2.0 + 4.0;
/// The drop in the hand, and the window around it.
const DROP: f64 = 38.0;
const HAND: f64 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum View {
    Dot,
    Rings { at: Option<usize>, pinned: bool },
    Sheet,
}
/// What a press on the sheet does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Tell(MeterEvent),
    /// Folds the table out or in.
    Detail,
}

/// What is left of the usable part of a screen beside a Dock of ours that stays: `left` says at which edge.
fn beside(area: Rect, dock: Option<Rect>, left: bool) -> Rect {
    let Some(d) = dock else { return area };
    let mut a = area;
    let x = if left { a.x } else { a.x + a.w - DEPTH };
    if d.x >= x + DEPTH || d.x + d.w <= x || d.y >= a.y + a.h || d.y + d.h <= a.y {
        return a;
    }
    if d.w > d.h {
        a.h = (d.y - a.y).max(0.0);
    } else if left {
        a.x = d.x + d.w;
        a.w = area.x + area.w - a.x;
    } else {
        a.w = d.x - a.x;
    }
    a
}
/// Where the middle of the dot is, for a height as a share, and the way back.
fn at_height(a: &Rect, share: f64) -> f64 {
    let room = (a.h - 2.0 * MARGIN).max(0.0);
    a.y + a.h / 2.0 + (share.clamp(0.0, 1.0) - 0.5) * room
}
fn height_of(a: &Rect, y: f64) -> f64 {
    let room = a.h - 2.0 * MARGIN;
    if room <= 0.0 {
        return 0.5;
    }
    ((y - a.y - MARGIN) / room).clamp(0.0, 1.0)
}
/// The middle of the stage for a dot at `y`: beside it, but so that all of the stage is on the screen.
fn stage_at(a: &Rect, y: f64) -> f64 {
    if a.h <= SIZE.1 {
        a.y + a.h / 2.0
    } else {
        y.clamp(a.y + MIDDLE, a.y + a.h - MIDDLE)
    }
}

struct Drawn {
    ring: Vec<Retained<CALayer>>,
    arcs: Vec<(Retained<CAShapeLayer>, Option<Retained<CAShapeLayer>>)>,
    arm: Option<Retained<CALayer>>,
    gear: Option<Retained<CALayer>>,
    sheet: Option<Retained<CALayer>>,
    dot: Retained<CALayer>,
}

struct Meter {
    stage: Stage,
    reduce: Cell<bool>,
    lit: Cell<bool>,
    view: Cell<View>,
    rings: RefCell<Vec<Ring>>,
    sheet: RefCell<Sheet>,
    drawn: RefCell<Drawn>,
    /// What can be pressed on the sheet.
    spots: RefCell<Vec<(NSRect, Press)>>,
    detail: Cell<bool>,
    /// The usable part of the screen, and that without a Dock of ours.
    screen: Rect,
    room: Rect,
    /// Where the dot is: on the screen, and on the stage.
    y: f64,
    dot: f64,
    listener: Listener,
    left: Cell<Option<Instant>>,
    asked: Cell<Instant>,
    watching: Cell<bool>,
    /// The drop, while the dot is in the hand.
    hand: RefCell<Option<Stage>>,
    /// Just let go: opens only after the pointer has been away.
    calm: Cell<bool>,
}

thread_local! {
    static METER: RefCell<Option<std::rc::Rc<Meter>>> = const { RefCell::new(None) };
}

fn hidden(at: f64) -> Arm {
    Arm { at, thick: 24.0, reach: 0.0 }
}
fn dot_body(at: f64) -> Body {
    Body { from: at - 19.0, to: at + 19.0, depth: 9.0, arm: hidden(at) }
}
fn flat_body(at: f64) -> Body {
    Body { depth: 0.0, ..dot_body(at) }
}
/// The column beside a dot, moved as far as it needs to stay on the stage with what hangs below it.
fn column(n: usize, dot: f64) -> (f64, f64) {
    let length = n.max(1) as f64 * ROW + 12.0;
    let from = (dot - length / 2.0).min(SIZE.1 - length - 54.0).max(END);
    (from, from + length)
}
fn center(n: usize, i: usize, dot: f64) -> f64 {
    column(n, dot).0 + 13.0 + RING + i as f64 * ROW
}
fn rings_body(n: usize, at: Option<usize>, was: f64, dot: f64) -> Body {
    let (from, to) = column(n, dot);
    let arm = at.map_or(hidden(was.clamp(from + 30.0, to - 30.0)), |i| Arm {
        at: from + 6.0 + ROW * (i as f64 + 0.5),
        thick: ROW + 12.0,
        reach: REACH,
    });
    Body { from, to, depth: DEPTH, arm }
}
fn sheet_body() -> Body {
    Body { from: MIDDLE - SHEET.1 / 2.0 - 10.0, to: MIDDLE + SHEET.1 / 2.0 - 10.0, depth: SHEET.0, arm: hidden(MIDDLE) }
}

fn white(alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithWhite_alpha(1.0, alpha)
}

impl Meter {
    fn style(&self, reduce: bool, lit: bool) {
        let reduce = crate::panel::reduced(reduce);
        let lit = lit && !objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
        self.reduce.set(reduce);
        self.lit.set(lit);
        self.stage.set_reduce(reduce);
        self.stage.set_lit(lit);
        self.light();
    }

    /// A layer that covers everything, so that what is on it can use the stage's own points.
    fn group(&self) -> Retained<CALayer> {
        let l = CALayer::new();
        l.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(SIZE.0, SIZE.1)));
        self.stage.content.addSublayer(&l);
        l
    }

    fn draw_rings(&self) {
        let rings = self.rings.borrow();
        let mut d = self.drawn.borrow_mut();
        for l in d.ring.drain(..) {
            l.removeFromSuperlayer();
        }
        d.arcs.clear();
        for (i, r) in rings.iter().enumerate() {
            let c = self.stage.point(center(rings.len(), i, self.dot), DEPTH / 2.0);
            // A layer of its own size, so that it grows out of its middle.
            let cell = CALayer::new();
            cell.setFrame(centered(c, 56.0, 56.0));
            let mid = NSPoint::new(28.0, 28.0);
            let track = self.stage.arc(mid, RING - 1.5, 3.0, &white(0.17));
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(r.color[0], r.color[1], r.color[2], 1.0);
            let arc = self.stage.arc(mid, RING - 1.5, 3.0, &color);
            arc.setStrokeEnd(r.share.clamp(0.0, 1.0));
            arc.setHidden(r.share <= 0.0);
            cell.addSublayer(&track);
            cell.addSublayer(&arc);
            let second = r.second.as_ref().map(|(share, _)| {
                cell.addSublayer(&self.stage.arc(mid, RING + 3.5, 1.5, &white(0.12)));
                let thin = self.stage.arc(mid, RING + 3.5, 1.5, &color.colorWithAlphaComponent(0.62));
                thin.setStrokeEnd(share.clamp(0.0, 1.0));
                thin.setHidden(*share <= 0.0);
                cell.addSublayer(&thin);
                thin
            });
            let mark = r.app.as_deref().and_then(|a| crate::dock::mark_of(a, 64));
            let mark = match mark {
                Some(image) => {
                    let l = CALayer::new();
                    self.stage.picture(&l, &image);
                    l.setFrame(centered(mid, 25.0, 25.0));
                    l
                }
                None => self.stage.symbol("sparkle", 12.0, mid),
            };
            cell.addSublayer(&mark);
            let label = NSRect::new(NSPoint::new(0.0, 51.0), NSSize::new(56.0, 15.0));
            cell.addSublayer(&self.stage.text(&r.label, 11.5, Weight::Medium, 0.95, label, Align::Center));
            if let Some((_, words)) = &r.second {
                let under = NSRect::new(NSPoint::new(0.0, 65.0), NSSize::new(56.0, 13.0));
                cell.addSublayer(&self.stage.text(words, 9.5, Weight::Regular, 0.6, under, Align::Center));
            }
            self.stage.content.addSublayer(&cell);
            d.ring.push(cell);
            d.arcs.push((arc, second));
        }
    }
    fn draw_gear(&self, along: f64) {
        let mut d = self.drawn.borrow_mut();
        let c = self.stage.point(along, DEPTH / 2.0);
        if let Some(g) = &d.gear {
            // It hangs below whatever the shape is now.
            let was = g.position();
            if (was.y - c.y).abs() + (was.x - c.x).abs() > 0.5 {
                quietly(|| g.setPosition(c));
                if !self.reduce.get() {
                    animate(g, "position.y", was.y, c.y, CALM, 0.0);
                }
            }
            return;
        }
        let g = CALayer::new();
        g.setFrame(centered(c, 36.0, 36.0));
        g.setCornerRadius(18.0);
        g.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        g.addSublayer(&self.stage.icon("settings", 13.0, NSPoint::new(18.0, 18.0)));
        // Below the column, so that it comes out of it like a drop.
        self.stage.content.insertSublayer_atIndex(&g, 0);
        if !self.reduce.get() {
            let drop = Motion::Spring(190.0, 17.0);
            animate(&g, "position.y", c.y - 52.0, c.y, drop, 0.19);
            animate(&g, "transform.scale", 0.35, 1.0, drop, 0.19);
            ease(&g, "opacity", 0.0, 1.0, 0.05, 0.19);
        }
        d.gear = Some(g);
    }

    fn drop_arm(&self) {
        if let Some(a) = self.drawn.borrow_mut().arm.take() {
            self.stage.leave(&a, 0.06, 1.0);
            later(a, 0.1);
        }
    }
    fn draw_arm(&self, i: usize, pinned: bool, delay: f64) {
        self.drop_arm();
        let rings = self.rings.borrow();
        let Some(r) = rings.get(i) else { return };
        let g = self.group();
        let b = rings_body(rings.len(), Some(i), 0.0, self.dot).arm;
        let top = b.at - b.thick / 2.0;
        let left = self.stage.rect(top, DEPTH, b.thick, REACH).origin.x;
        let line = |x: f64, y: f64, w: f64, h: f64| NSRect::new(NSPoint::new(left + x, top + y), NSSize::new(w, h));
        let name =
            self.stage.text(&r.name, 13.0, Weight::Medium, 0.95, line(18.0, 12.0, REACH - 46.0, 17.0), Align::Left);
        g.addSublayer(&name);
        self.stage.arrive(&name, delay, 1.0);
        let write = |t: &str, size: f64, weight: Weight, alpha: f64, r: NSRect| {
            self.stage.text(t, size, weight, alpha, r, Align::Left)
        };
        let mut words = Vec::new();
        match &r.says {
            Says::Figures(two) => {
                for (k, (value, caption)) in two.iter().enumerate() {
                    let x = 18.0 + k as f64 * 96.0;
                    words.push((k, write(value, 18.0, Weight::Regular, 1.0, line(x, 34.0, 92.0, 23.0))));
                    words.push((k, write(caption, 10.5, Weight::Regular, 0.6, line(x, 58.0, 92.0, 14.0))));
                }
            }
            Says::Plan(p) if p.bars.is_empty() => {
                let l = write(&p.note, 11.0, Weight::Regular, 0.7, line(18.0, 34.0, REACH - 32.0, 48.0));
                l.setWrapped(true);
                words.push((0, l));
            }
            Says::Plan(p) => {
                for (k, b) in p.bars.iter().enumerate() {
                    let y = 37.0 + 24.0 * k as f64;
                    words.push((k, write(b.name, 11.0, Weight::Regular, 0.6, line(18.0, y + 3.0, 34.0, 15.0))));
                    words.push((k, write(&b.value, 15.0, Weight::Medium, 1.0, line(48.0, y, 42.0, 19.0))));
                    let reset = line(92.0, y + 3.5, REACH - 98.0, 14.0);
                    words.push((k, write(&b.reset, 10.0, Weight::Regular, 0.6, reset)));
                }
                let place = line(REACH - 116.0, 14.0, 84.0, 14.0);
                words.push((0, self.stage.text(&p.note, 10.0, Weight::Regular, 0.5, place, Align::Right)));
            }
        }
        for (k, l) in &words {
            g.addSublayer(l);
            self.stage.arrive(l, delay + 0.045 * (*k as f64 + 1.0), 1.0);
        }
        let pin = NSPoint::new(left + REACH - 18.0, top + 21.0);
        let pin = self.stage.icon("pin", 11.0, pin);
        if !pinned {
            quietly(|| pin.setOpacity(0.45));
        }
        g.addSublayer(&pin);
        self.stage.arrive(&pin, delay, 1.0);
        self.drawn.borrow_mut().arm = Some(g);
    }

    /// The sheet with its choices. Everything that can be pressed is noted with its place.
    fn draw_sheet(&self, arriving: bool) {
        let old = self.drawn.borrow_mut().sheet.take();
        if let Some(o) = old {
            o.removeFromSuperlayer();
        }
        let g = self.group();
        let s = self.sheet.borrow().clone();
        let b = sheet_body();
        let origin = self.stage.rect(b.from, 0.0, b.to - b.from, b.depth).origin;
        let at =
            |x: f64, y: f64, w: f64, h: f64| NSRect::new(NSPoint::new(origin.x + x, origin.y + y), NSSize::new(w, h));
        let mut spots = Vec::new();
        let write = |t: &str, size: f64, weight: Weight, alpha: f64, r: NSRect, a: Align| {
            g.addSublayer(&self.stage.text(t, size, weight, alpha, r, a));
        };
        let wide = SHEET.0 - 36.0;
        let detail = self.detail.get();
        let mut choice = |y: f64, title: &str, names: &[&str], chosen: usize, make: &dyn Fn(usize) -> MeterEvent| {
            write(title, 12.0, Weight::Medium, 0.95, at(18.0, y + 6.0, 80.0, 16.0), Align::Left);
            let (x, w) = (98.0, (wide - 80.0) / names.len() as f64);
            g.addSublayer(&self.stage.plate(at(x, y, wide - 80.0, 28.0), 14.0, 0.09));
            for (i, n) in names.iter().enumerate() {
                let left = x + w * i as f64;
                if i == chosen {
                    g.addSublayer(&self.stage.plate(at(left + 2.0, y + 2.0, w - 4.0, 24.0), 12.0, 0.2));
                }
                let alpha = if i == chosen { 1.0 } else { 0.6 };
                write(n, 12.0, Weight::Medium, alpha, at(left, y + 6.0, w, 16.0), Align::Center);
                spots.push((at(left, y, w, 28.0), Press::Tell(make(i))));
            }
        };
        if detail {
            choice(58.0, "기간", &PERIODS, s.period, &MeterEvent::Period);
            for (x, w, t, a) in [
                (18.0, 120.0, "모델", Align::Left),
                (120.0, 60.0, "토큰", Align::Right),
                (186.0, 68.0, "API 요금", Align::Right),
            ] {
                write(t, 10.5, Weight::Regular, 0.5, at(x, 108.0, w, 14.0), a);
            }
            let mut y = 128.0;
            for [name, tokens, cost] in s.rows.iter().take(6) {
                write(name, 12.0, Weight::Medium, 0.95, at(18.0, y, 118.0, 16.0), Align::Left);
                write(tokens, 12.0, Weight::Regular, 0.8, at(120.0, y, 60.0, 16.0), Align::Right);
                write(cost, 12.0, Weight::Regular, 0.95, at(186.0, y, 68.0, 16.0), Align::Right);
                y += 22.0;
            }
            g.addSublayer(&self.stage.plate(at(18.0, y + 1.0, wide, 1.0), 0.0, 0.14));
            write("합계", 12.0, Weight::Bold, 1.0, at(18.0, y + 8.0, 90.0, 16.0), Align::Left);
            write(&s.total[0], 12.0, Weight::Medium, 0.9, at(120.0, y + 8.0, 60.0, 16.0), Align::Right);
            write(&s.total[1], 12.0, Weight::Bold, 1.0, at(186.0, y + 8.0, 68.0, 16.0), Align::Right);
            // The lower part keeps its place, however many models there are.
            let y = 330.0;
            write("하루 예산", 12.0, Weight::Medium, 0.95, at(18.0, y + 6.0, 90.0, 16.0), Align::Left);
            for (x, sign, step) in [(134.0, "−", -1), (226.0, "+", 1)] {
                let spot = at(x, y, 28.0, 28.0);
                g.addSublayer(&self.stage.plate(spot, 14.0, 0.14));
                write(sign, 16.0, Weight::Medium, 1.0, at(x, y + 3.0, 28.0, 20.0), Align::Center);
                spots.push((spot, Press::Tell(MeterEvent::Budget(step))));
            }
            write(&s.budget, 12.0, Weight::Medium, 1.0, at(162.0, y + 6.0, 64.0, 16.0), Align::Center);
            write(&s.note, 10.0, Weight::Regular, 0.5, at(18.0, 377.0, wide, 14.0), Align::Left);
        } else {
            let mut y = 52.0;
            for p in s.plans.iter().take(2) {
                write(&p.name, 13.0, Weight::Bold, 1.0, at(18.0, y, 120.0, 17.0), Align::Left);
                if p.bars.is_empty() {
                    let place = at(18.0, y + 22.0, wide, 46.0);
                    let l = self.stage.text(&p.note, 11.0, Weight::Regular, 0.65, place, Align::Left);
                    l.setWrapped(true);
                    g.addSublayer(&l);
                } else {
                    write(&p.note, 10.5, Weight::Regular, 0.5, at(138.0, y + 2.0, wide - 120.0, 14.0), Align::Right);
                }
                for (k, b) in p.bars.iter().enumerate() {
                    let y = y + 24.0 + 35.0 * k as f64;
                    write(b.name, 12.0, Weight::Regular, 0.7, at(18.0, y, 40.0, 16.0), Align::Left);
                    write(&b.value, 13.0, Weight::Bold, 1.0, at(52.0, y - 0.5, 44.0, 17.0), Align::Left);
                    write(&b.reset, 10.5, Weight::Regular, 0.6, at(96.0, y + 1.5, wide - 78.0, 14.0), Align::Right);
                    g.addSublayer(&self.stage.plate(at(18.0, y + 20.0, wide, 4.0), 2.0, 0.15));
                    if b.share > 0.0 {
                        let long = (wide * b.share.min(1.0)).max(4.0);
                        let full = self.stage.plate(at(18.0, y + 20.0, long, 4.0), 2.0, 1.0);
                        let [r, green, blue] = p.color;
                        let c = NSColor::colorWithSRGBRed_green_blue_alpha(r, green, blue, 1.0);
                        full.setBackgroundColor(Some(&c.CGColor()));
                        g.addSublayer(&full);
                    }
                }
                y += 108.0;
            }
            choice(278.0, "표시할 값", &SHOWS, s.show, &MeterEvent::Show);
            let left = self.stage.point(0.0, 0.0).x < 1.0;
            choice(314.0, "위치", &EDGES, usize::from(!left), &|i| {
                MeterEvent::Moved(if i == 0 { Edge::Left } else { Edge::Right })
            });
        }
        // The two halves of the account, and the way from one to the other.
        let title = if detail { "토큰과 요금" } else { "AI 사용량" };
        write(title, 15.0, Weight::Bold, 1.0, at(18.0, 18.0, 150.0, 20.0), Align::Left);
        let (x, y, w) = if detail { (194.0, 16.0, 60.0) } else { (18.0, 356.0, wide) };
        g.addSublayer(&self.stage.plate(at(x, y, w, 28.0), 14.0, 0.12));
        let way = if detail { "한도" } else { "자세히" };
        write(way, 12.0, Weight::Medium, 1.0, at(x, y + 6.0, w, 16.0), Align::Center);
        spots.push((at(x, y, w, 28.0), Press::Detail));
        *self.spots.borrow_mut() = spots;
        if arriving {
            self.stage.arrive(&g, 0.26, 1.0);
        }
        self.drawn.borrow_mut().sheet = Some(g);
    }

    fn arrange(&self, whole: bool) {
        let Some(m) = MainThreadMarker::new() else { return };
        if whole {
            self.stage.arrange(m, &self.room, self.y + MIDDLE - self.dot, SIZE);
        } else {
            self.stage.arrange_at(m, &self.room, self.y, NUB, self.dot);
        }
    }

    fn go(&self, to: View) {
        self.turn_to(to);
        self.light();
    }
    fn turn_to(&self, to: View) {
        let was = self.view.replace(to);
        if to != View::Sheet {
            self.detail.set(false);
        }
        let n = self.rings.borrow().len();
        let arm_at = self.stage.body().arm.at;
        match to {
            View::Rings { at, pinned } => {
                if was == View::Dot {
                    self.arrange(true);
                    self.stage.leave(&self.drawn.borrow().dot, 0.08, 1.0);
                    self.draw_rings();
                    let d = self.drawn.borrow();
                    let mid = (n as f64 - 1.0) / 2.0;
                    for (i, (cell, arc)) in d.ring.iter().zip(&d.arcs).enumerate() {
                        // From the middle outwards, each a moment after the one before.
                        let delay = 0.05 + 0.07 * (i as f64 - mid).abs();
                        self.stage.arrive(cell, delay, 0.35);
                        if !self.reduce.get() {
                            ease(&arc.0, "strokeEnd", 0.0, arc.0.strokeEnd(), 0.6, delay + 0.05);
                            if let Some(thin) = &arc.1 {
                                ease(thin, "strokeEnd", 0.0, thin.strokeEnd(), 0.6, delay + 0.12);
                            }
                        }
                    }
                    drop(d);
                    self.stage.bend(rings_body(n, None, self.dot, self.dot), LIVELY);
                    self.draw_gear(column(n, self.dot).1 + 30.0);
                } else if was == View::Sheet {
                    self.close_sheet();
                    self.draw_rings();
                    for cell in &self.drawn.borrow().ring {
                        self.stage.arrive(cell, 0.14, 0.6);
                    }
                    self.draw_gear(column(n, self.dot).1 + 30.0);
                }
                let had = if let View::Rings { at, .. } = was { at } else { None };
                if was != View::Dot || at.is_some() {
                    self.stage.bend(rings_body(n, at, arm_at, self.dot), if at.is_some() { LIVELY } else { CALM });
                }
                match at {
                    Some(i) if had != at => self.draw_arm(i, pinned, if had.is_some() { 0.13 } else { 0.24 }),
                    Some(i) => self.draw_arm(i, pinned, 0.0),
                    None => self.drop_arm(),
                }
            }
            View::Sheet => {
                self.drop_arm();
                for c in &self.drawn.borrow().ring {
                    self.stage.leave(c, 0.09, 0.4);
                }
                self.stage.bend(sheet_body(), Motion::Spring(230.0, 26.0));
                self.draw_gear(sheet_body().to + 28.0);
                self.draw_sheet(true);
            }
            View::Dot => {
                self.drop_arm();
                self.close_sheet();
                for c in &self.drawn.borrow().ring {
                    self.stage.leave(c, 0.09, 0.4);
                }
                if let Some(g) = self.drawn.borrow_mut().gear.take() {
                    if !self.reduce.get() {
                        let y = g.position().y;
                        quietly(|| g.setPosition(NSPoint::new(g.position().x, y - 40.0)));
                        animate(&g, "position.y", y, y - 40.0, CALM, 0.0);
                    }
                    self.stage.leave(&g, 0.16, 0.4);
                    later(g, 0.3);
                }
                self.stage.bend(dot_body(self.dot), CALM);
                let dot = &self.drawn.borrow().dot;
                quietly(|| dot.setOpacity(1.0));
                self.stage.arrive(dot, 0.12, 1.0);
            }
        }
    }
    fn close_sheet(&self) {
        self.spots.borrow_mut().clear();
        if let Some(s) = self.drawn.borrow_mut().sheet.take() {
            self.stage.leave(&s, 0.07, 1.0);
            later(s, 0.12);
        }
    }

    fn ask(&self) {
        self.asked.set(Instant::now());
        (self.listener)(MeterEvent::Opened);
    }
    /// What the pointer is on, many times a second while the shape is out.
    fn look(&self) -> bool {
        // In the hand it only follows.
        if self.hand.borrow().is_some() {
            return true;
        }
        let (x, y) = self.stage.pointer();
        let (along, away) = self.stage.place(x, y);
        let body = self.stage.body();
        let n = self.rings.borrow().len();
        let gear = self.drawn.borrow().gear.as_ref().is_some_and(|g| {
            let c = g.position();
            (c.x - x).hypot(c.y - y) < 26.0
        });
        let on = gear || covers(&body, along, away, if self.view.get() == View::Sheet { 14.0 } else { 8.0 });
        if on {
            self.left.set(None);
        }
        if !on && self.left.get().is_none() {
            self.left.set(Some(Instant::now()));
        }
        if !on {
            self.calm.set(false);
        }
        if self.view.get() != View::Dot && self.asked.get().elapsed().as_secs_f64() > OLD {
            self.ask();
        }
        match self.view.get() {
            View::Dot => {
                // The shape has gone back; now the window can become small as well.
                if self.left.get().is_some_and(|t| t.elapsed().as_secs_f64() > AWAY + 0.7) {
                    self.arrange(false);
                    self.watching.set(false);
                    return false;
                }
                if on && away < 12.0 && !self.calm.get() {
                    self.go(View::Rings { at: None, pinned: false });
                    self.ask();
                }
            }
            view => {
                if !on {
                    let pinned = matches!(view, View::Rings { pinned: true, .. });
                    let away = self.left.get().is_some_and(|t| t.elapsed().as_secs_f64() > AWAY);
                    if away && !pinned {
                        self.go(View::Dot);
                    }
                } else if let View::Rings { at, pinned: false } = view {
                    // The arm belongs to its ring, so pointing at the arm changes nothing.
                    let (from, _) = column(n, self.dot);
                    let i = ((along - from - 6.0) / ROW).floor();
                    let over = (away < DEPTH && i >= 0.0 && (i as usize) < n && !gear).then_some(i as usize);
                    let next = if away >= DEPTH { at } else { over.or(at.filter(|_| !gear)) };
                    if next != at {
                        self.go(View::Rings { at: next, pinned: false });
                    }
                }
            }
        }
        true
    }

    /// The light goes where the shape goes: out with the body, further out with the arm, up and down with it, and back
    /// into the edge.
    fn light(&self) {
        if !self.lit.get() {
            return;
        }
        let b = self.stage.body();
        let middle = (b.from + b.to) / 2.0;
        match self.view.get() {
            View::Dot => self.stage.shine(middle, -60.0, 0.0, (90.0, 120.0)),
            View::Rings { at: Some(_), .. } => {
                self.stage.shine(b.arm.at, b.depth + b.arm.reach * 0.55, 0.5, (150.0, 78.0));
            }
            View::Rings { .. } => self.stage.shine(middle, b.depth * 0.8, 0.5, (74.0, 130.0)),
            View::Sheet => self.stage.shine(b.from + 70.0, b.depth * 0.62, 0.46, (230.0, 250.0)),
        }
    }

    fn spot(&self, x: f64, y: f64) -> Option<Press> {
        self.spots.borrow().iter().find(|(r, _)| contains(r, x, y)).map(|(_, p)| *p)
    }
    /// At a point of the stage.
    fn press(&self, x: f64, y: f64) {
        let gear = self.drawn.borrow().gear.as_ref().is_some_and(|g| {
            let c = g.position();
            (c.x - x).hypot(c.y - y) < 20.0
        });
        if gear {
            let rings = View::Rings { at: None, pinned: false };
            self.go(if self.view.get() == View::Sheet { rings } else { View::Sheet });
            return;
        }
        match self.view.get() {
            View::Sheet => match self.spot(x, y) {
                Some(Press::Tell(e)) => (self.listener)(e),
                Some(Press::Detail) => {
                    self.detail.set(!self.detail.get());
                    self.draw_sheet(true);
                }
                None => {}
            },
            View::Rings { at: Some(i), pinned } => self.go(View::Rings { at: Some(i), pinned: !pinned }),
            _ => {}
        }
    }
    /// Taken hold of: the shape goes into the edge, and a drop of it hangs on the pointer until the button comes up.
    fn grab(self: &std::rc::Rc<Self>) {
        let Some(m) = MainThreadMarker::new() else { return };
        if self.hand.borrow().is_some() {
            return;
        }
        let (x, y) = self.stage.pointer();
        // A press on a choice that slipped a little is still meant for the choice.
        if self.view.get() == View::Sheet && self.spot(x, y).is_some() {
            self.press(x, y);
            return;
        }
        let half = HAND / 2.0;
        let hand = Stage::new(m, Side::Left, (HAND, HAND), flat_body(half), Hue::Violet);
        hand.set_lit(false);
        hand.set_reduce(self.reduce.get());
        let drop = CALayer::new();
        drop.setFrame(centered(NSPoint::new(half, half), DROP, DROP));
        drop.setCornerRadius(DROP / 2.0);
        drop.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        drop.addSublayer(&self.stage.symbol("sparkle", 13.0, NSPoint::new(DROP / 2.0, DROP / 2.0)));
        hand.content.addSublayer(&drop);
        hand.let_through();
        *self.hand.borrow_mut() = Some(hand);
        self.carry(m, finger(m).0);
        if let Some(h) = self.hand.borrow().as_ref() {
            h.order(true);
            h.arrive(&drop, 0.0, 0.4);
        }
        if self.view.get() != View::Dot {
            self.go(View::Dot);
        }
        self.stage.leave(&self.drawn.borrow().dot, 0.08, 1.0);
        self.stage.bend(flat_body(self.dot), CALM);
        // Where it was let go and since when, on its way to the edge.
        let flight: Cell<Option<((f64, f64), Instant)>> = Cell::new(None);
        let me = std::rc::Rc::downgrade(self);
        follow(move || {
            let (Some(me), Some(m)) = (me.upgrade(), MainThreadMarker::new()) else { return false };
            if me.hand.borrow().is_none() {
                return false;
            }
            let Some((from, since)) = flight.get() else {
                let (p, down) = finger(m);
                let p = me.carry(m, p);
                if !down {
                    flight.set(Some((p, Instant::now())));
                }
                return true;
            };
            let left = from.0 < me.screen.x + me.screen.w / 2.0;
            let room = beside(me.screen, docked(m), left);
            let height = height_of(&room, from.1);
            let x = if left { room.x + HAND / 2.0 } else { room.x + room.w - HAND / 2.0 };
            let (dx, dy) = (x - from.0, at_height(&room, height) - from.1);
            let way = dx.hypot(dy);
            let k = since.elapsed().as_secs_f64() / (0.12 + way / 4000.0);
            if k < 1.0 && way > 1.0 && !me.reduce.get() {
                let k = 1.0 - (1.0 - k).powi(3);
                me.hold(m, (from.0 + dx * k, from.1 + dy * k));
                return true;
            }
            me.hold(m, (from.0 + dx, from.1 + dy));
            me.settle(m, if left { Edge::Left } else { Edge::Right }, height);
            false
        });
    }
    /// The drop goes where the pointer is, as far as the usable screen reaches.
    fn carry(&self, m: MainThreadMarker, p: (f64, f64)) -> (f64, f64) {
        let within = |v: f64, from: f64, size: f64, margin: f64| {
            v.clamp(from + margin, (from + size - margin).max(from + margin))
        };
        let a = self.screen;
        let p = (within(p.0, a.x, a.w, HAND / 2.0), within(p.1, a.y, a.h, MARGIN));
        self.hold(m, p);
        p
    }
    fn hold(&self, m: MainThreadMarker, p: (f64, f64)) {
        if let Some(h) = self.hand.borrow().as_ref() {
            h.arrange(m, &Rect::new(p.0 - HAND / 2.0, p.1, HAND, 0.0), p.1, (HAND, HAND));
        }
    }
    /// The drop goes into the edge, and the dot comes out of it there.
    fn settle(&self, m: MainThreadMarker, edge: Edge, height: f64) {
        let Some(hand) = self.hand.borrow_mut().take() else { return };
        self.stage.order(false);
        let me = Self::open(m, self.screen, (edge, height), true, self.listener.clone());
        me.rings.borrow_mut().clone_from(&self.rings.borrow());
        me.sheet.borrow_mut().clone_from(&self.sheet.borrow());
        me.calm.set(true);
        me.style(self.reduce.get(), self.lit.get());
        me.stage.bend(dot_body(me.dot), LIVELY);
        me.stage.arrive(&me.drawn.borrow().dot, 0.12, 1.0);
        METER.with_borrow_mut(|s| *s = Some(me));
        hand.leave(&hand.content, 0.14, 0.4);
        let since = Instant::now();
        follow(move || {
            let on = since.elapsed().as_secs_f64() < 0.16;
            if !on {
                hand.order(false);
            }
            on
        });
        (self.listener)(MeterEvent::Placed(edge, height));
    }

    fn open(
        m: MainThreadMarker,
        screen: Rect,
        (edge, height): (Edge, f64),
        flat: bool,
        listener: Listener,
    ) -> std::rc::Rc<Self> {
        let room = beside(screen, docked(m), edge == Edge::Left);
        let y = at_height(&room, height);
        let at = MIDDLE + y - stage_at(&room, y);
        let body = if flat { flat_body(at) } else { dot_body(at) };
        let stage = Stage::new(m, side_of(edge), SIZE, body, Hue::Violet);
        let dot = stage.plate(centered(stage.point(at, 4.5), 3.5, 3.5), 1.75, 0.9);
        stage.content.addSublayer(&dot);
        let drawn = Drawn { ring: Vec::new(), arcs: Vec::new(), arm: None, gear: None, sheet: None, dot };
        let me = std::rc::Rc::new(Self {
            stage,
            reduce: Cell::new(false),
            lit: Cell::new(false),
            view: Cell::new(View::Dot),
            rings: RefCell::default(),
            sheet: RefCell::default(),
            drawn: RefCell::new(drawn),
            spots: RefCell::default(),
            detail: Cell::new(false),
            screen,
            room,
            y,
            dot: at,
            listener,
            left: Cell::new(None),
            asked: Cell::new(Instant::now()),
            watching: Cell::new(false),
            hand: RefCell::new(None),
            calm: Cell::new(false),
        });
        me.arrange(false);
        let on = |f: fn(&std::rc::Rc<Self>, f64, f64)| {
            let weak = std::rc::Rc::downgrade(&me);
            move |x, y| {
                if let Some(m) = weak.upgrade() {
                    f(&m, x, y);
                }
            }
        };
        let (enter, grab) = (on(|m, _, _| m.watch()), on(|m, _, _| m.grab()));
        me.stage.on_enter(move || enter(0.0, 0.0));
        me.stage.on_grab(move || grab(0.0, 0.0));
        me.stage.on_click(on(|m, x, y| {
            let (x, y) = m.stage.inside(x, y);
            m.press(x, y);
        }));
        me.stage.order(true);
        me
    }

    fn watch(self: &std::rc::Rc<Self>) {
        if self.watching.replace(true) {
            return;
        }
        self.left.set(Some(Instant::now()));
        self.poll();
    }
    fn poll(self: &std::rc::Rc<Self>) {
        let pace = self.view.get().pace();
        let me = std::rc::Rc::downgrade(self);
        crate::blob::every(pace, move || {
            let Some(m) = me.upgrade() else { return false };
            if !m.stage.is_visible() || !m.look() {
                return false;
            }
            if pace != m.view.get().pace() {
                m.poll();
                return false;
            }
            true
        });
    }
}

impl View {
    fn pace(self) -> f64 {
        if matches!(self, Self::Rings { pinned: true, .. }) {
            0.25
        } else {
            1.0 / 60.0
        }
    }
}
#[test]
fn the_dot_stays_on_the_usable_screen() {
    let a = Rect::new(0.0, 25.0, 1440.0, 800.0);
    // As before in the middle, never under the menu bar nor over the lower end, and the way back is the same.
    assert_eq!(at_height(&a, 0.5), 425.0);
    assert_eq!((at_height(&a, 0.0), at_height(&a, 9.0)), (25.0 + MARGIN, 825.0 - MARGIN));
    assert!((height_of(&a, at_height(&a, 0.3)) - 0.3).abs() < 1e-9);
    assert_eq!((height_of(&a, -50.0), height_of(&a, 5000.0)), (0.0, 1.0));
    for share in [0.0, 0.1, 0.5, 0.93, 1.0] {
        let y = at_height(&a, share);
        let stage = stage_at(&a, y);
        // The whole stage is on the screen, and with it the sheet and the gear below it.
        assert!(stage - MIDDLE >= a.y && stage + MIDDLE <= a.y + a.h);
        for n in 1..=4 {
            let (from, to) = column(n, MIDDLE + y - stage);
            assert!(from >= END && to + 48.0 <= SIZE.1, "{share} {n}");
        }
    }
    // A screen lower than the stage still has its dot.
    let low = Rect::new(0.0, 25.0, 800.0, 60.0);
    assert_eq!((at_height(&low, 1.0), height_of(&low, 40.0)), (55.0, 0.5));
}
#[test]
fn a_dock_of_ours_is_left_free() {
    let a = Rect::new(0.0, 25.0, 1440.0, 875.0);
    let bottom = |x: f64, w: f64| Some(Rect::new(x, 834.0, w, 66.0));
    assert_eq!(beside(a, None, true), a);
    // One in the middle is not in the way, a wide one is.
    assert_eq!(beside(a, bottom(300.0, 840.0), true), a);
    assert_eq!(beside(a, bottom(8.0, 1424.0), true).h, 809.0);
    let right = Some(Rect::new(1370.0, 200.0, 70.0, 500.0));
    assert_eq!(beside(a, right, true), a);
    assert_eq!(beside(a, right, false).w, 1370.0);
    let left = beside(a, Some(Rect::new(0.0, 200.0, 70.0, 500.0)), true);
    assert_eq!((left.x, left.w), (70.0, 1370.0));
}
#[test]
fn pinned_only_waits() {
    assert_eq!(View::Rings { at: Some(1), pinned: true }.pace(), 0.25);
    assert!(View::Rings { at: None, pinned: false }.pace() < 0.02);
}
fn contains(r: &NSRect, x: f64, y: f64) -> bool {
    (r.origin.x..=r.origin.x + r.size.width).contains(&x) && (r.origin.y..=r.origin.y + r.size.height).contains(&y)
}
/// Takes a layer away once its last animation is over.
fn later(l: Retained<CALayer>, seconds: f64) {
    let start = Instant::now();
    follow(move || {
        if start.elapsed().as_secs_f64() < seconds {
            return true;
        }
        l.removeFromSuperlayer();
        false
    });
}

fn side_of(edge: Edge) -> Side {
    if edge == Edge::Left {
        Side::Left
    } else {
        Side::Right
    }
}

/// A Dock of ours that stays on the screen.
fn docked(m: MainThreadMarker) -> Option<Rect> {
    use crate::shelf::{frame, is_visible, Glass::Shelf};
    crate::dock::stays(m).or_else(|| is_visible(m, Shelf).then(|| frame(m, Shelf)).flatten())
}
/// Where the pointer is on the screen, and whether its button is down.
fn finger(m: MainThreadMarker) -> ((f64, f64), bool) {
    #[cfg(feature = "probe")]
    if let Some(f) = FINGER.get() {
        return f;
    }
    let r = crate::displays::from_appkit(NSRect::new(NSEvent::mouseLocation(), NSSize::ZERO), m);
    ((r.x, r.y), NSEvent::pressedMouseButtons() & 1 == 1)
}

/// Puts the dot at an edge of the usable part of a screen, so much of the way down.
pub fn show(m: MainThreadMarker, screen: Rect, at: (Edge, f64), reduce: bool, lit: bool, listener: Listener) {
    hide(m);
    let me = Meter::open(m, screen, at, false, listener);
    me.style(reduce, lit);
    METER.with_borrow_mut(|s| *s = Some(me));
}
pub fn style(_: MainThreadMarker, reduce: bool, lit: bool) {
    METER.with_borrow(|m| {
        if let Some(m) = m {
            m.style(reduce, lit);
        }
    });
}
pub fn hide(_: MainThreadMarker) {
    if let Some(old) = METER.with_borrow_mut(Option::take) {
        old.stage.order(false);
        if let Some(h) = old.hand.borrow_mut().take() {
            h.order(false);
        }
    }
}

/// New numbers. What is on the screen changes in place.
pub fn update(_: MainThreadMarker, rings: Vec<Ring>, sheet: Sheet) {
    let Some(me) = METER.with_borrow(Clone::clone) else { return };
    let changed = *me.rings.borrow() != rings;
    let count = me.rings.borrow().len() != rings.len();
    *me.rings.borrow_mut() = rings;
    *me.sheet.borrow_mut() = sheet;
    match me.view.get() {
        View::Sheet => me.draw_sheet(false),
        View::Rings { at, pinned } if changed => {
            me.draw_rings();
            let n = me.rings.borrow().len();
            // A ring that is gone is no longer held open.
            let at = at.filter(|i| *i < n);
            let pinned = pinned && at.is_some();
            if at.is_none() {
                me.drop_arm();
            }
            me.view.set(View::Rings { at, pinned });
            if count {
                for cell in &me.drawn.borrow().ring {
                    me.stage.arrive(cell, 0.08, 0.5);
                }
                me.draw_gear(column(n, me.dot).1 + 30.0);
            }
            me.stage.bend(rings_body(n, at, me.stage.body().arm.at, me.dot), LIVELY);
            if let Some(i) = at {
                me.draw_arm(i, pinned, 0.0);
            }
        }
        _ => {}
    }
}

/// Opens the shape as the pointer would, for tests and for the keyboard: 0 the dot, 1 the rings, 2 the first arm,
/// 3 the second, 8 the sheet with the table folded out, 9 the sheet.
pub fn pose(_: MainThreadMarker, what: u32) {
    let Some(me) = METER.with_borrow(Clone::clone) else { return };
    // Nothing follows the pointer now, so the pose stays.
    if what == 8 {
        me.detail.set(true);
    }
    me.go(match what {
        0 => View::Dot,
        8 => View::Sheet,
        1 => View::Rings { at: None, pinned: true },
        9 => View::Sheet,
        n => View::Rings { at: Some(n as usize - 2), pinned: true },
    });
}
#[cfg(feature = "probe")]
type Finger = ((f64, f64), bool);
#[cfg(feature = "probe")]
thread_local! {
    static FINGER: Cell<Option<Finger>> = const { Cell::new(None) };
}
/// For tests: a pointer of our own, on the screen and with its button, so that nobody's real one is needed. The first
/// one with the button down takes hold of the shape.
#[cfg(feature = "probe")]
pub fn point(_: MainThreadMarker, at: Option<Finger>) {
    let before = FINGER.replace(at);
    if at.is_some_and(|a| a.1) && !before.is_some_and(|b| b.1) {
        if let Some(me) = METER.with_borrow(Clone::clone) {
            me.grab();
        }
    }
}
/// For tests: the window on the screen, and the shape in it.
#[cfg(feature = "probe")]
pub fn place(m: MainThreadMarker) -> Option<(Rect, Rect)> {
    METER.with_borrow(|s| {
        let me = s.as_ref()?;
        let b = me.stage.body();
        let r = me.stage.rect(b.from, 0.0, b.to - b.from, b.depth + b.arm.reach);
        let (x, y) = me.stage.on_screen(r.origin);
        Some((me.stage.frame(m), Rect::new(x, y, r.size.width, r.size.height)))
    })
}
/// For tests: the window of the drop in the hand.
#[cfg(feature = "probe")]
pub fn hand_number(_: MainThreadMarker) -> Option<isize> {
    METER.with_borrow(|m| m.as_ref().and_then(|m| m.hand.borrow().as_ref().map(Stage::number)))
}
/// Everything so many times slower, to look at a movement.
pub fn slow(_: MainThreadMarker, speed: f32) {
    if let Some(me) = METER.with_borrow(Clone::clone) {
        me.stage.slow(speed);
    }
}
pub fn window_number(_: MainThreadMarker) -> Option<isize> {
    METER.with_borrow(|m| m.as_ref().map(|m| m.stage.number()))
}
