//! Window and display model plus pure geometry.
//!
//! Coordinates are the native global desktop space with a top-left origin: points on macOS, physical pixels on
//! Windows. Displays left of or above the primary one have negative coordinates.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) && self.w > 0.0 && self.h > 0.0
    }
    pub fn overlap(&self, o: &Rect) -> f64 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        w.max(0.0) * h.max(0.0)
    }
    /// Largest difference between any two matching edges.
    pub fn distance(&self, o: &Rect) -> f64 {
        [self.x - o.x, self.y - o.y, self.x + self.w - o.x - o.w, self.y + self.h - o.y - o.h]
            .into_iter()
            .fold(0.0, |m, d| m.max(d.abs()))
    }
    /// Shrinks to fit and moves inside `area`.
    pub fn clamped_to(&self, area: &Rect) -> Rect {
        let (w, h) = (self.w.min(area.w), self.h.min(area.h));
        Rect::new(self.x.clamp(area.x, area.x + area.w - w), self.y.clamp(area.y, area.y + area.h - h), w, h)
    }
    /// Position inside `area` as fractions, for storage.
    pub fn normalized(&self, area: &Rect) -> Rect {
        Rect::new((self.x - area.x) / area.w, (self.y - area.y) / area.h, self.w / area.w, self.h / area.h)
    }
    pub fn denormalized(&self, area: &Rect) -> Rect {
        Rect::new(area.x + self.x * area.w, area.y + self.y * area.h, self.w * area.w, self.h * area.h)
    }
    fn rounded(self) -> Rect {
        // Round edges, not sizes, so neighbouring tiles share an edge exactly.
        let (l, t) = (self.x.round(), self.y.round());
        Rect::new(l, t, (self.x + self.w).round() - l, (self.y + self.h).round() - t)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    /// Survives reconnecting the same monitor where the OS offers such an identifier.
    pub id: String,
    pub name: String,
    pub frame: Rect,
    /// `frame` without menu bar, Dock or taskbar.
    pub work_area: Rect,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    /// Opaque and only valid while the app runs. Never stored.
    pub id: String,
    /// Bundle identifier or executable identity; stable across launches.
    pub app_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub bounds: Rect,
    pub display_id: Option<String>,
    pub minimized: bool,
    pub focused: bool,
    pub movable: bool,
    pub resizable: bool,
    /// Native full screen; such windows are never moved.
    pub fullscreen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub running: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    RightTwoThirds,
    Center,
    Maximize,
}

impl Preset {
    pub fn target(self, area: &Rect, current: &Rect) -> Rect {
        let part = |x: f64, y: f64, w: f64, h: f64| Rect::new(x, y, w, h).denormalized(area).rounded();
        let t = 1.0 / 3.0;
        match self {
            Self::LeftHalf => part(0.0, 0.0, 0.5, 1.0),
            Self::RightHalf => part(0.5, 0.0, 0.5, 1.0),
            Self::TopHalf => part(0.0, 0.0, 1.0, 0.5),
            Self::BottomHalf => part(0.0, 0.5, 1.0, 0.5),
            Self::TopLeft => part(0.0, 0.0, 0.5, 0.5),
            Self::TopRight => part(0.5, 0.0, 0.5, 0.5),
            Self::BottomLeft => part(0.0, 0.5, 0.5, 0.5),
            Self::BottomRight => part(0.5, 0.5, 0.5, 0.5),
            Self::LeftThird => part(0.0, 0.0, t, 1.0),
            Self::CenterThird => part(t, 0.0, t, 1.0),
            Self::RightThird => part(2.0 * t, 0.0, t, 1.0),
            Self::LeftTwoThirds => part(0.0, 0.0, 2.0 * t, 1.0),
            Self::RightTwoThirds => part(t, 0.0, 2.0 * t, 1.0),
            Self::Maximize => part(0.0, 0.0, 1.0, 1.0),
            Self::Center => {
                let (w, h) = (current.w.min(area.w), current.h.min(area.h));
                Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h).rounded()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Right,
}

/// A full-height strip of the requested width at one edge of the work area.
pub fn edge_rect(area: &Rect, edge: Edge, width: f64) -> Rect {
    let w = width.min(area.w);
    let x = match edge {
        Edge::Left => area.x,
        Edge::Right => area.x + area.w - w,
    };
    Rect::new(x, area.y, w, area.h).rounded()
}

/// The display showing most of `rect`; otherwise the primary one.
pub fn display_for<'a>(rect: &Rect, displays: &'a [Display]) -> Option<&'a Display> {
    displays
        .iter()
        .map(|d| (rect.overlap(&d.frame), d))
        .filter(|(o, _)| *o > 0.0)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, d)| d)
        .or_else(|| displays.iter().find(|d| d.primary))
        .or_else(|| displays.first())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceStatus {
    Exact,
    /// The app kept its own size or position limits.
    Partial,
    /// The window did not move at all.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceReport {
    pub status: PlaceStatus,
    pub requested: Rect,
    pub actual: Rect,
}

impl PlaceReport {
    /// Judges by reading back where the window really is.
    pub fn judge(before: &Rect, requested: Rect, actual: Rect) -> Self {
        const TOLERANCE: f64 = 2.0;
        let status = if actual.distance(&requested) <= TOLERANCE {
            PlaceStatus::Exact
        } else if actual.distance(before) <= TOLERANCE {
            PlaceStatus::Refused
        } else {
            PlaceStatus::Partial
        };
        Self { status, requested, actual }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(-1511.0, 25.0, 1511.0, 911.0);

    fn display(id: &str, frame: Rect, primary: bool) -> Display {
        Display { id: id.into(), name: id.into(), frame, work_area: frame, scale: 1.0, primary }
    }

    #[test]
    fn tiles_cover_an_odd_sized_negative_area_without_gap_or_overlap() {
        let c = Rect::new(0.0, 0.0, 10.0, 10.0);
        for row in [
            &[Preset::LeftHalf, Preset::RightHalf][..],
            &[Preset::LeftThird, Preset::CenterThird, Preset::RightThird],
            &[Preset::LeftTwoThirds, Preset::RightThird],
            &[Preset::LeftThird, Preset::RightTwoThirds],
            &[Preset::TopLeft, Preset::TopRight],
        ] {
            let mut x = AREA.x;
            for p in row {
                let r = p.target(&AREA, &c);
                assert_eq!(r.x, x, "{p:?}");
                x = r.x + r.w;
            }
            assert_eq!(x, AREA.x + AREA.w);
        }
        let (t, b) = (Preset::TopHalf.target(&AREA, &c), Preset::BottomHalf.target(&AREA, &c));
        assert_eq!(t.y + t.h, b.y);
        assert_eq!(b.y + b.h, AREA.y + AREA.h);
        assert_eq!(Preset::Maximize.target(&AREA, &c), AREA);
    }

    #[test]
    fn center_keeps_size_but_fits() {
        let r = Preset::Center.target(&AREA, &Rect::new(0.0, 0.0, 400.0, 5000.0));
        assert_eq!((r.w, r.h, r.y), (400.0, AREA.h, AREA.y));
    }

    #[test]
    fn edges_and_clamp_stay_inside() {
        for edge in [Edge::Left, Edge::Right] {
            let r = edge_rect(&AREA, edge, 384.0);
            assert_eq!(r.clamped_to(&AREA), r);
            assert_eq!(r.w, 384.0);
        }
        assert_eq!(edge_rect(&AREA, Edge::Right, 9999.0), AREA);
        let lost = Rect::new(9000.0, 9000.0, 300.0, 300.0).clamped_to(&AREA);
        assert_eq!(lost.overlap(&AREA), 300.0 * 300.0);
    }

    #[test]
    fn normalized_round_trip() {
        let r = Rect::new(-1000.0, 100.0, 640.0, 480.0);
        assert!(r.normalized(&AREA).denormalized(&AREA).distance(&r) < 1e-6);
    }

    #[test]
    fn picks_the_display_with_most_of_the_window_or_the_primary() {
        let ds = [
            display("left", Rect::new(-1000.0, 0.0, 1000.0, 800.0), false),
            display("main", Rect::new(0.0, 0.0, 1000.0, 800.0), true),
        ];
        assert_eq!(display_for(&Rect::new(-300.0, 0.0, 400.0, 100.0), &ds).unwrap().id, "left");
        assert_eq!(display_for(&Rect::new(5000.0, 0.0, 400.0, 100.0), &ds).unwrap().id, "main");
        assert!(display_for(&AREA, &[]).is_none());
    }

    #[test]
    fn report_reflects_the_read_back_position() {
        let before = Rect::new(0.0, 0.0, 500.0, 500.0);
        let want = Rect::new(700.0, 0.0, 300.0, 800.0);
        let status = |actual| PlaceReport::judge(&before, want, actual).status;
        assert_eq!(status(Rect::new(701.0, 0.0, 299.0, 800.0)), PlaceStatus::Exact);
        assert_eq!(status(Rect::new(500.0, 0.0, 500.0, 800.0)), PlaceStatus::Partial);
        assert_eq!(status(before), PlaceStatus::Refused);
    }
}
