//! How a panel comes out of the frame of the screen and goes back into it: as one drop that swells into its form, the
//! side in front running ahead and the rest following. Everything the panel shows is cut to the drop. What hangs on
//! the frame, or stands on the Dock, stays joined to it by two hollows, as a drop does that has not fallen yet.

use crate::blob::{self, Outline};
use crate::panel::Shape;
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use ol_core::window::Edge;

/// What a form is made of. A card and a circle: two corners counted from the lower left and how round it is. A quarter
/// of a disc: its radius and the hollows. What hangs on a side: from, to, depth, and how much of a drop it still is, from
/// 1 to 0. What stands on the Dock is the same upside down.
pub type Measures = [f64; 5];
type Springs = [(f64, f64); 5];

/// Where a panel comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    Edge(Edge),
    /// The middle of the screen, from above.
    Air,
    /// Something on the screen that unfolds into it, as measures of the form.
    Spot(Measures),
}

/// Room around a quarter for its hollows and for the moment it swings over its size.
pub const ROOM: f64 = 32.0;
/// The same beside a bulge.
pub const BULGE_ROOM: f64 = 10.0;
/// Room at both ends of what hangs on a side or stands on the Dock.
pub const END: f64 = blob::END;
const HOLLOW: f64 = 15.0;
pub const RADIUS: f64 = blob::CORNER;

/// The form at rest.
pub fn whole(shape: Shape, size: NSSize) -> Measures {
    let (w, h) = (size.width, size.height);
    match shape {
        Shape::Card => [0.0, 0.0, w, h, RADIUS.min(w / 2.0).min(h / 2.0)],
        Shape::Circle => [0.0, 0.0, w, h, w.min(h) / 2.0],
        Shape::Quarter(_) => [w - ROOM, HOLLOW, 0.0, 0.0, 0.0],
        Shape::Bulge(_) => [END, h - END, w - BULGE_ROOM, 0.0, 0.0],
        Shape::Sheet(_) => [END, h - END, w, 0.0, 0.0],
        Shape::Hang => [END, w - END, h, 0.0, 0.0],
        Shape::Rise => [END, w - END, h, 0.0, 0.0],
    }
}

/// The drop it begins as, at the edge it comes from. A panel in the middle of the screen begins as a small pill where
/// its upper part will be.
pub fn seed(shape: Shape, size: NSSize, from: Source) -> Measures {
    let (w, h) = (size.width, size.height);
    match (shape, from) {
        (Shape::Rise, Source::Spot(m)) => m,
        (Shape::Rise, _) => [w * 0.35, w * 0.65, 1.0, 1.0, 0.0],
        (Shape::Quarter(_), _) => [2.0, 1.0, 0.0, 0.0, 0.0],
        (Shape::Bulge(_), _) => [h / 2.0 - 20.0, h / 2.0 + 20.0, 0.0, 1.0, 0.0],
        (Shape::Sheet(_), _) => [h / 2.0 - 34.0, h / 2.0 + 34.0, 0.0, 1.0, 0.0],
        (Shape::Hang, _) => [w / 2.0 - 46.0, w / 2.0 + 46.0, 0.0, 1.0, 0.0],
        (Shape::Circle, _) => [w * 0.4, h * 0.4, w * 0.6, h * 0.6, w * 0.1],
        (Shape::Card, Source::Edge(e)) => {
            let (low, high) = (h * 0.5 - 46.0, h * 0.5 + 46.0);
            let (near, far) = if e == Edge::Left { (0.0, 8.0) } else { (w - 8.0, w) };
            [near, low, far, high, RADIUS]
        }
        (Shape::Card, _) => {
            let (half, y) = ((w * 0.2).min(90.0), h * 0.86);
            [w / 2.0 - half, y - 17.0, w / 2.0 + half, y + 17.0, 17.0]
        }
    }
}

/// The side in front is on a stiffer spring than the sides that only widen.
pub fn springs(shape: Shape, from: Source, opening: bool) -> Springs {
    const AHEAD: (f64, f64) = (250.0, 29.0);
    const AFTER: (f64, f64) = (170.0, 25.5);
    const LIVELY: (f64, f64) = (290.0, 25.0);
    const BACK: (f64, f64) = (520.0, 45.0);
    /// Up first, then wide.
    const UP: (f64, f64) = (240.0, 29.0);
    const WIDE: (f64, f64) = (210.0, 27.0);
    /// It stays a drop until it is nearly there.
    const ROUND: (f64, f64) = (112.0, 20.4);
    if !opening {
        return if shape == Shape::Rise { [(330.0, 34.0); 5] } else { [BACK; 5] };
    }
    match shape {
        Shape::Rise => [WIDE, WIDE, UP, ROUND, ROUND],
        Shape::Sheet(_) | Shape::Hang => [AFTER, AFTER, AHEAD, ROUND, ROUND],
        // The side in front first; from above, the width first and then down.
        Shape::Card => {
            let _ = from;
            [AHEAD, AFTER, AHEAD, AFTER, AFTER]
        }
        Shape::Circle => [AHEAD; 5],
        Shape::Quarter(_) | Shape::Bulge(_) => [LIVELY; 5],
    }
}

/// How small and where the page on the drop begins while the drop swells: its scale, and the point it grows from.
pub fn page(shape: Shape, size: NSSize, from: Source) -> Option<(f64, NSPoint)> {
    let (w, h) = (size.width, size.height);
    match (shape, from) {
        (Shape::Card, Source::Edge(Edge::Left)) => Some((0.94, NSPoint::new(0.0, h / 2.0))),
        (Shape::Card, Source::Edge(Edge::Right)) => Some((0.94, NSPoint::new(w, h / 2.0))),
        (Shape::Card, _) => Some((0.95, NSPoint::new(w / 2.0, h))),
        (Shape::Rise, Source::Spot(m)) => Some((0.55, NSPoint::new((m[0] + m[1]) / 2.0, 0.0))),
        _ => None,
    }
}

/// How far beside its place the page on something that hangs begins: it rides on the drop, always behind its front.
pub fn beside(shape: Shape, size: NSSize) -> Option<NSPoint> {
    match shape {
        Shape::Sheet(Edge::Left) => Some(NSPoint::new(-0.3 * size.width, 0.0)),
        Shape::Sheet(Edge::Right) => Some(NSPoint::new(0.3 * size.width, 0.0)),
        Shape::Hang => Some(NSPoint::new(0.0, 0.3 * size.height)),
        _ => None,
    }
}

/// The outline for some measures, in the coordinates of a layer that counts from the lower left.
pub fn outline(shape: Shape, size: NSSize, m: Measures) -> Outline {
    let path = CGMutablePath::new();
    let p = Some(&*path);
    let t = std::ptr::null();
    // SAFETY: a live path and no transform, and radii that fit into their rectangles.
    unsafe {
        match shape {
            Shape::Card | Shape::Circle => {
                let (x0, y0) = (m[0].max(0.0), m[1].max(0.0));
                let (w, h) = ((m[2].min(size.width) - x0).max(0.5), (m[3].min(size.height) - y0).max(0.5));
                return blob::card(NSRect::new(NSPoint::new(x0, y0), NSSize::new(w, h)), m[4]);
            }
            Shape::Quarter(edge) => {
                let (r, f) = (m[0].max(0.5), m[1].max(0.0));
                // Around the corner of the screen: along the edge at the side, and down from the top.
                let at = |x: f64, y: f64| (if edge == Edge::Left { x } else { size.width - x }, size.height - y);
                // Where the hollow leaves the edge, and where it runs into the disc.
                let far = ((r + f).powi(2) - f * f).sqrt();
                let (tx, ty) = (r * f / (r + f), r * far / (r + f));
                let steps = 10;
                let mut points = vec![(0.0, 0.0), (0.0, far)];
                // The hollow at the side edge: around (f, far), from pointing at the edge to pointing at the disc.
                let turn = (far / (r + f)).clamp(-1.0, 1.0).asin();
                for i in 1..=steps {
                    let a = std::f64::consts::PI + turn * f64::from(i) / f64::from(steps);
                    points.push((f + f * a.cos(), far + f * a.sin()));
                }
                let (from, to) = (ty.atan2(tx), tx.atan2(ty));
                for i in 1..=32 {
                    let a = from + (to - from) * f64::from(i) / 32.0;
                    points.push((r * a.cos(), r * a.sin()));
                }
                for i in (0..steps).rev() {
                    let a = std::f64::consts::PI + turn * f64::from(i) / f64::from(steps);
                    points.push((far + f * a.sin(), f + f * a.cos()));
                }
                for (i, (x, y)) in points.into_iter().enumerate() {
                    let (x, y) = at(x, y);
                    if i == 0 {
                        CGMutablePath::move_to_point(p, t, x, y);
                    } else {
                        CGMutablePath::add_line_to_point(p, t, x, y);
                    }
                }
                CGMutablePath::close_subpath(p);
            }
            Shape::Bulge(edge) | Shape::Sheet(edge) => {
                let w = size.width;
                let place = |along, away| NSPoint::new(if edge == Edge::Left { away } else { w - away }, along);
                return blob::hung(m[0], m[1], m[2], m[3], size.height, place);
            }
            Shape::Hang => {
                let place = |along, away| NSPoint::new(along, size.height - away);
                return blob::hung(m[0], m[1], m[2], m[3], size.width, place);
            }
            Shape::Rise => return blob::hung(m[0], m[1], m[2], m[3], size.width, NSPoint::new),
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::CGPath;
    const LEFT: Source = Source::Edge(Edge::Left);
    const RIGHT: Source = Source::Edge(Edge::Right);
    const SHAPES: [(Shape, Source, (f64, f64)); 10] = [
        (Shape::Sheet(Edge::Left), LEFT, (384.0, 700.0)),
        (Shape::Sheet(Edge::Right), RIGHT, (384.0, 700.0)),
        (Shape::Hang, Source::Air, (676.0, 570.0)),
        (Shape::Card, Source::Air, (420.0, 620.0)),
        (Shape::Card, RIGHT, (420.0, 620.0)),
        (Shape::Rise, Source::Spot([100.0, 220.0, 1.0, 1.0, 0.0]), (326.0, 330.0)),
        (Shape::Circle, Source::Air, (260.0, 260.0)),
        (Shape::Quarter(Edge::Left), LEFT, (164.0, 164.0)),
        (Shape::Quarter(Edge::Right), RIGHT, (164.0, 164.0)),
        (Shape::Bulge(Edge::Right), RIGHT, (52.0, 208.0)),
    ];
    #[test]
    fn a_drop_grows_into_the_whole_form_and_never_leaves_its_window() {
        for (shape, from, (w, h)) in SHAPES {
            let size = NSSize::new(w, h);
            let (a, b) = (seed(shape, size, from), whole(shape, size));
            let mut last = 0.0;
            for i in 0..=20 {
                let k = f64::from(i) / 20.0;
                let m: Measures = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * k);
                let path = outline(shape, size, m);
                let r = CGPath::bounding_box(Some(&path));
                assert!(r.origin.x > -0.6 && r.origin.y > -0.6, "{shape:?} {k} {r:?}");
                assert!(r.origin.x + r.size.width < w + 0.6 && r.origin.y + r.size.height < h + 0.6, "{shape:?} {r:?}");
                let area = r.size.width * r.size.height;
                assert!(area >= last - 0.1, "{shape:?} shrinks at {k}");
                last = area;
            }
            assert!(last > w * h * 0.7, "{shape:?} fills its window");
        }
    }
}
