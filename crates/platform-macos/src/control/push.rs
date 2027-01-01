use super::{displays, drive};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGError, CGEvent, CGWarpMouseCursorPosition};
use ol_core::window::Rect;
use std::{
    cell::RefCell,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub struct Seam {
    pub side: u8,
    pub origin: (i32, i32),
    pub start: u16,
    pub end: u16,
}
pub type Cross = Arc<dyn Fn(u8, u16) + Send + Sync>;
type Route = (Seam, u8, Cross);

#[derive(Default)]
struct Pressure {
    last: Option<(Duration, Seam)>,
    distance: f64,
}
impl Pressure {
    fn cross(&mut self, now: Duration, s: Seam, into: f64, force: u8) -> bool {
        if self.last.replace((now, s)).is_none_or(|(t, k)| k != s || now.saturating_sub(t) > Duration::from_millis(110))
            || into < 0.
        {
            self.distance = 0.;
        }
        self.distance += into.clamp(0., 24.);
        if into > 0. && self.distance >= f64::from(force.clamp(58, 240)) {
            self.distance = 0.;
            true
        } else {
            false
        }
    }
}
pub(super) fn pointer() -> Option<CGPoint> {
    CGEvent::new(None).map(|e| CGEvent::location(Some(&e)))
}
pub(super) fn frames() -> Vec<Rect> {
    displays::list().unwrap_or_default().into_iter().map(|d| d.frame).collect()
}
pub(super) fn nearest(all: &[Rect], p: CGPoint) -> Option<CGPoint> {
    all.iter().map(|r| CGPoint::new(p.x.clamp(r.x, r.x + r.w - 1.), p.y.clamp(r.y, r.y + r.h - 1.))).min_by(|a, b| {
        let distance = |q: &CGPoint| (q.x - p.x).hypot(q.y - p.y);
        distance(a).total_cmp(&distance(b))
    })
}
fn screen(all: &[Rect], p: CGPoint) -> Option<Rect> {
    all.iter().copied().find(|r| p.x >= r.x && p.y >= r.y && p.x < r.x + r.w && p.y < r.y + r.h)
}
fn edge(all: &[Rect], p: CGPoint, dx: f64, dy: f64) -> Option<(Seam, u16, f64)> {
    let r = screen(all, p)?;
    let side = [(-dx, -1., 0.), (-dy, 0., -1.), (dx, 1., 0.), (dy, 0., 1.)]
        .into_iter()
        .enumerate()
        .filter(|(_, (_, x, y))| screen(all, CGPoint::new(p.x + x, p.y + y)).is_none())
        .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
    let (i, (into, ..)) = side;
    let (v, len) = if i % 2 == 0 { (p.y - r.y, r.h) } else { (p.x - r.x, r.w) };
    Some((
        Seam { side: i as u8 + 1, origin: (r.x as i32, r.y as i32), start: 0, end: 65535 },
        (v * 65535. / (len - 1.).max(1.)).round() as u16,
        into,
    ))
}
#[derive(Default)]
struct Routes {
    all: Vec<Rect>,
    routes: Vec<Route>,
    pressure: Pressure,
}
thread_local! {static ROUTES:RefCell<Routes>=RefCell::default();}
pub(crate) fn enabled() -> bool {
    ROUTES.with_borrow(|r| !r.routes.is_empty())
}
pub fn neighbours(routes: Vec<Route>) {
    let all = if routes.is_empty() { vec![] } else { frames() };
    let _ = crate::on_main(move |m| {
        ROUTES.replace(Routes { routes, all, ..Default::default() });
        crate::push::monitor(m);
    });
}
pub(crate) fn moved(x: f64, y: f64, dx: f64, dy: f64, at: Duration) {
    if !enabled() || drive::is_on() {
        return;
    }
    ROUTES.with_borrow_mut(|r| {
        if let Some((s, v, d)) = edge(&r.all, CGPoint::new(x, y), dx, dy) {
            for (k, force, go) in &r.routes {
                if k.origin == s.origin && k.side == s.side && (k.start..=k.end).contains(&v) {
                    if r.pressure.cross(at, *k, d, *force) {
                        go(s.side, v)
                    }
                    return;
                }
            }
        }
        r.pressure = Pressure::default();
    });
}
#[derive(Default)]
pub struct ReturnEdge {
    all: Vec<Rect>,
    pressure: Pressure,
    start: Option<Instant>,
    side: u8,
}
fn landing(r: Rect, side: u8, along: u16) -> Option<CGPoint> {
    let at = |len: f64| ((len - 1.) * f64::from(along) / 65535.).round();
    let (x, y) = match side {
        1 => (r.w - 1., at(r.h)),
        2 => (at(r.w), r.h - 1.),
        3 => (0., at(r.h)),
        4 => (at(r.w), 0.),
        _ => return None,
    };
    Some(CGPoint::new(r.x + x, r.y + y))
}
impl ReturnEdge {
    pub fn arrive_on(&mut self, r: Rect, side: u8, along: u16) -> bool {
        self.all = frames();
        let Some(r) = self.all.iter().find(|a| a.x == r.x && a.y == r.y) else { return false };
        let Some(p) = landing(*r, side, along) else { return false };
        self.side = (side + 1) % 4 + 1;
        self.start = Some(Instant::now());
        self.pressure = Pressure::default();
        CGWarpMouseCursorPosition(p) == CGError::Success
    }
    pub fn arrive(&mut self, side: u8, along: u16) -> bool {
        pointer().and_then(|p| screen(&frames(), p)).is_some_and(|r| self.arrive_on(r, side, along))
    }
    pub fn leaving(&mut self, x: i32, y: i32) -> Option<((i32, i32), u8, u16)> {
        let now = self.start?.elapsed();
        let Some((s, v, d)) = edge(&self.all, pointer()?, x.into(), y.into()) else {
            self.pressure = Pressure::default();
            return None;
        };
        self.pressure.cross(now, s, d, 46).then_some((s.origin, s.side, v))
    }
    pub fn back(&mut self, x: i32, y: i32) -> bool {
        self.leaving(x, y).is_some_and(|(_, s, _)| s == self.side)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opposite_edges() {
        let r = Rect::new(-1600., -200., 1600., 900.);
        for (side, v, x, y) in
            [(1, 0, -1., -200.), (2, 65535, -1., 699.), (3, 65535, -1600., 699.), (4, 0, -1600., -200.)]
        {
            assert_eq!(landing(r, side, v).map(|p| (p.x, p.y)), Some((x, y)));
        }
        assert!(landing(r, 0, 0).is_none());
    }
    #[test]
    fn shared_border_and_rest() {
        let all = [Rect::new(-100., 0., 100., 100.), Rect::new(0., 0., 100., 200.)];
        assert!(edge(&all, CGPoint::new(-1., 20.), 4., 0.).is_none());
        let Some((s, v, _)) = edge(&all, CGPoint::new(0., 199.), -10., 0.) else { unreachable!() };
        assert_eq!((s.side, v), (1, 65535));
        let mut p = Pressure::default();
        for n in [0, 10, 150, 160] {
            assert!(!p.cross(Duration::from_millis(n), s, 100., 46))
        }
        assert!(p.cross(Duration::from_millis(170), s, 100., 46));
        assert_eq!(nearest(&all, CGPoint::new(-200., 50.)).map(|p| p.x), Some(-100.));
    }
}
