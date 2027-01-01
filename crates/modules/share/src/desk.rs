//! Board coordinates are tenths of a millimetre. Pixel coordinates stay local.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub px: i32,
    pub py: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desk {
    pub screens: Vec<Screen>,
    pub pointer: bool,
    pub keyboard: bool,
    pub clipboard: bool,
    pub files: bool,
}
impl Desk {
    pub fn valid(&self) -> bool {
        (1..=32).contains(&self.screens.len())
            && self.screens.iter().all(|s| {
                [s.x, s.y, s.px, s.py].iter().all(|v| v.unsigned_abs() < 1_000_000)
                    && [s.w, s.h, s.width, s.height, s.dpi].iter().all(|v| (1..=100_000).contains(v))
            })
    }
}
impl Screen {
    pub fn shift(&self, x: i32, y: i32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self.clone() }
    }
    fn overlaps(&self, b: &Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }
    fn axes(&self, side: u8) -> (i32, i32, i32, i32) {
        if side % 2 == 1 {
            (self.x, self.w, self.y, self.h)
        } else {
            (self.y, self.h, self.x, self.w)
        }
    }
    /// Half-open interval, so corners never take input.
    pub fn seam(&self, b: &Self, side: u8) -> Option<(i32, i32)> {
        let (x, w, y, h) = self.axes(side);
        let (u, l, v, k) = b.axes(side);
        let start = y.max(v);
        let end = (y + h).min(v + k);
        let touch = match side {
            1 | 2 => x == u + l,
            3 | 4 => x + w == u,
            _ => false,
        };
        (touch && start < end).then_some((start, end))
    }
    pub fn interval(&self, b: &Self, side: u8) -> Option<(u16, u16)> {
        let (a, z) = self.seam(b, side)?;
        let (_, _, y, h) = self.axes(side);
        let bound = |n: i32| ((i64::from(n - y) * 65536 + i64::from(h) - 1) / i64::from(h)) as u32;
        let (lo, hi) = (bound(a), bound(z));
        (lo < hi).then(|| (lo as u16, (hi - 1) as u16))
    }
    pub fn map(&self, b: &Self, side: u8, along: u16) -> Option<u16> {
        let (start, end) = self.seam(b, side)?;
        let (_, _, y, h) = self.axes(side);
        let (_, _, v, k) = b.axes(side);
        let at = i64::from(y) * 65536 + i64::from(along) * i64::from(h);
        (i64::from(start) * 65536..i64::from(end) * 65536).contains(&at).then_some(())?;
        {
            let (lo, hi) = b.interval(self, (side + 1) % 4 + 1)?;
            Some((((at - i64::from(v) * 65536) / i64::from(k)) as u16).clamp(lo, hi))
        }
    }
}
/// Keep the moving group rigid. Consider each edge projection and each
/// obstacle boundary on that edge, including those of other group members.
pub fn snap(fixed: &[Screen], group: &[Screen], x: i32, y: i32) -> Option<(i32, i32)> {
    let mut best = None;
    for side in 1..=4 {
        let (across, along) = if side % 2 == 1 { (x, y) } else { (y, x) };
        let mut stops = vec![along];
        for a in fixed {
            for b in group {
                let (_, _, v, k) = a.axes(side);
                let (_, _, t, h) = b.axes(side);
                stops.extend([v - t - h, v + k - t]);
            }
        }
        for a in fixed {
            for b in group {
                let (u, l, v, k) = a.axes(side);
                let (r, w, t, h) = b.axes(side);
                let dx = if side <= 2 { u - r - w } else { u + l - r };
                for dy in stops.iter().map(|n| (*n).clamp(v - t - h + 1, v + k - t - 1)) {
                    let score = (i64::from(dx) - i64::from(across)).pow(2) + (i64::from(dy) - i64::from(along)).pow(2);
                    if best.is_some_and(|(d, _, _)| d <= score) {
                        continue;
                    }
                    let (i, j) = if side % 2 == 1 { (dx, dy) } else { (dy, dx) };
                    if group.iter().all(|s| !fixed.iter().any(|f| f.overlaps(&s.shift(i, j)))) {
                        best = Some((score, i, j));
                    }
                }
            }
        }
    }
    best.map(|(_, i, j)| (i, j))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn panel(x: i32, y: i32) -> Screen {
        Screen { x, y, w: 6000, h: 3000, width: 1920, height: 1080, dpi: 96, ..Default::default() }
    }
    #[test]
    fn unequal_scale() {
        let a = panel(-6000, -800);
        let b = Screen { dpi: 192, width: 3840, h: 1500, ..panel(0, 0) };
        assert_eq!(a.map(&b, 3, 32768), Some(30583));
    }
    #[test]
    fn corner() {
        assert_eq!(panel(0, 0).seam(&panel(6000, 3000), 3), None)
    }
    #[test]
    fn gap() {
        assert_eq!(panel(0, 0).seam(&panel(6001, 0), 3), None)
    }
    #[test]
    fn split() {
        let a = panel(0, 0);
        for n in 0..=65535 {
            assert_ne!(a.map(&panel(6000, -1500), 3, n).is_some(), a.map(&panel(6000, 1500), 3, n).is_some());
        }
    }
    #[test]
    fn roundtrip() {
        for (side, x, y) in [(1, -6000, 500), (2, -400, -3000), (3, 6000, -200), (4, 900, 3000)] {
            let a = panel(-30, -60);
            let b = panel(x - 30, y - 60);
            for n in (0..=65535).step_by(31) {
                if let Some(v) = a.map(&b, side, n) {
                    assert!(b.map(&a, (side + 1) % 4 + 1, v).unwrap().abs_diff(n) <= 1);
                }
            }
        }
    }
    #[test]
    fn group_snaps() {
        let fixed = [panel(-6000, 0), panel(0, 0)];
        assert_eq!(snap(&fixed, &[panel(0, 0), panel(6000, 0)], -5100, 3800), Some((-5100, 3000)));
    }
    #[test]
    fn collision() {
        let a = panel(0, 0);
        let (x, y) = snap(&[a.clone(), panel(6000, 0)], std::slice::from_ref(&a), 6000, 0).unwrap();
        assert!(!a.shift(x, y).overlaps(&panel(6000, 0)));
    }
}
