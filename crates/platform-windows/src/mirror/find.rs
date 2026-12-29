//! Finds the pointer of the phone in its picture: what has changed between two moments of rest and is as large as it.
//! The picture never leaves this place.

use super::Look;
use std::collections::HashSet;

/// A part of a picture, in its pixels.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
/// Blocks of eight that differ there, by their number across and down.
pub fn differs(a: &Look, b: &Look, p: &Part) -> HashSet<(i32, i32)> {
    let mut all = HashSet::new();
    if (a.wide, a.tall) != (b.wide, b.tall) {
        return all;
    }
    for y in p.top.max(0) / 8..p.bottom.min(a.tall) / 8 {
        for x in p.left.max(0) / 8..p.right.min(a.wide) / 8 {
            let mut d = 0i32;
            for j in 0..8 {
                let at = (((y * 8 + j) * a.wide + x * 8) * 4) as usize;
                for (n, (m, o)) in a.px[at..at + 32].iter().zip(&b.px[at..at + 32]).enumerate() {
                    if n % 4 != 3 {
                        d += (i32::from(*m) - i32::from(*o)).abs();
                    }
                }
            }
            if d > 64 * 3 * 4 {
                all.insert((x, y));
            }
        }
    }
    all
}
/// What of them hangs together and is so large: the middle of each, in pixels.
pub fn spots(mut all: HashSet<(i32, i32)>, size: std::ops::RangeInclusive<f64>) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    while let Some(&one) = all.iter().next() {
        let (mut open, mut b) = (vec![one], (one.0, one.0, one.1, one.1));
        all.remove(&one);
        while let Some((x, y)) = open.pop() {
            b = (b.0.min(x), b.1.max(x), b.2.min(y), b.3.max(y));
            for (i, j) in (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j))) {
                if all.remove(&(x + i, y + j)) {
                    open.push((x + i, y + j));
                }
            }
        }
        let (w, h) = (f64::from(b.1 - b.0 + 1) * 8.0, f64::from(b.3 - b.2 + 1) * 8.0);
        if size.contains(&w) && size.contains(&h) {
            out.push((f64::from(b.0 + b.1 + 1) * 4.0, f64::from(b.2 + b.3 + 1) * 4.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_that_has_moved_is_found_and_nothing_else() {
        let paper = |at: &[(i32, i32, i32, i32)]| {
            let mut l = Look { wide: 800, tall: 800, px: vec![90; 800 * 800 * 4] };
            for &(x, y, w, h) in at {
                for (i, j) in (0..w).flat_map(|i| (0..h).map(move |j| (i, j))) {
                    let p = (((y + j) * 800 + x + i) * 4) as usize;
                    l.px[p..p + 3].fill(200);
                }
            }
            l
        };
        // The pointer goes from one place to the other; a line of text and a large picture change as well.
        let (a, b) =
            (paper(&[(80, 80, 56, 56)]), paper(&[(400, 240, 56, 56), (80, 600, 400, 20), (560, 480, 200, 200)]));
        let all = Part { left: 0, top: 0, right: 800, bottom: 800 };
        let mut found = spots(differs(&a, &b, &all), 30.0..=85.0);
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(found, [(108.0, 108.0), (428.0, 268.0)]);
    }
}
