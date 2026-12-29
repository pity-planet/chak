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

/// The button of the mirroring in an open control centre, in points of the phone, wherever the person has put it. While
/// it is on it is a white disc with a blue sign that is wider than tall; nothing else there is that. The picture of the
/// phone begins `left` pixels from the edge and has `k` pixels for each point.
pub fn button(l: &Look, left: f64, k: f64, screen: (f64, f64)) -> Option<(f64, f64)> {
    let (w, h) = (screen.0 as i32, screen.1 as i32);
    // 1 for white and 2 for blue, for each point.
    let kind = |x: i32, y: i32| {
        let (px, py) = ((left + (f64::from(x) + 0.5) * k) as i32, ((f64::from(y) + 0.5) * k) as i32);
        if px < 0 || py < 0 || px >= l.wide || py >= l.tall {
            return 0u8;
        }
        let at = ((py * l.wide + px) * 4) as usize;
        let [b, g, r] = [l.px[at], l.px[at + 1], l.px[at + 2]].map(i32::from);
        match () {
            () if b.min(g).min(r) > 215 => 1,
            () if b > 190 && b - r > 90 && (70..215).contains(&g) => 2,
            () => 0,
        }
    };
    let mut all: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| kind(x, y)).collect();
    for from in 0..all.len() {
        if all[from] == 0 {
            continue;
        }
        let edge = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
        let (mut whole, mut sign, mut many) = (edge, edge, [0i32; 3]);
        let grow = |b: &mut (i32, i32, i32, i32), x: i32, y: i32| {
            *b = (b.0.min(x), b.1.max(x), b.2.min(y), b.3.max(y));
        };
        let (mut open, first) = (vec![from], all[from]);
        many[usize::from(first)] += 1;
        let mut note = |x: i32, y: i32, what: u8| {
            grow(&mut whole, x, y);
            if what == 2 {
                grow(&mut sign, x, y);
            }
        };
        note(from as i32 % w, from as i32 / w, first);
        all[from] = 0;
        while let Some(at) = open.pop() {
            let (x, y) = (at as i32 % w, at as i32 / w);
            for (i, j) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j))) {
                if i < 0 || j < 0 || i >= w || j >= h {
                    continue;
                }
                let next = (j * w + i) as usize;
                let what = std::mem::take(&mut all[next]);
                if what != 0 {
                    many[usize::from(what)] += 1;
                    note(i, j, what);
                    open.push(next);
                }
            }
        }
        let size = |b: (i32, i32, i32, i32)| (f64::from(b.1 - b.0 + 1), f64::from(b.3 - b.2 + 1));
        let ((ww, wh), (white, blue)) = (size(whole), (f64::from(many[1]), f64::from(many[2])));
        if !(44.0..90.0).contains(&ww) || !(0.88..1.14).contains(&(ww / wh)) || white < 0.4 * ww * wh || blue < 20.0 {
            continue;
        }
        let (sw, sh) = size(sign);
        if (1.0..1.9).contains(&(sw / sh)) && (0.28..0.75).contains(&(sw / ww)) && blue < white {
            return Some((f64::from(whole.0 + whole.1 + 1) / 2.0, f64::from(whole.2 + whole.3 + 1) / 2.0));
        }
    }
    None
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

    #[test]
    fn the_button_of_the_mirroring_is_told_from_its_neighbours() {
        const K: f64 = 2.0;
        let (white, blue, red) = ([250, 250, 250], [255, 122, 0], [90, 90, 240]);
        let mut l = Look { wide: 800, tall: 1688, px: vec![40; 800 * 1688 * 4] };
        let mut paint = |inside: &dyn Fn(f64, f64) -> bool, c: [u8; 3]| {
            for (x, y) in (0..1688).flat_map(|y| (0..800).map(move |x| (x, y))) {
                if inside((f64::from(x) - 10.0) / K, f64::from(y) / K) {
                    let at = ((y * 800 + x) * 4) as usize;
                    l.px[at..at + 3].copy_from_slice(&c);
                }
            }
        };
        let disc = |cx: f64, cy: f64, r: f64| move |x: f64, y: f64| (x - cx).hypot(y - cy) < r;
        let sheet = |cx: f64, cy: f64, w: f64, h: f64| {
            move |x: f64, y: f64| {
                let (a, b) = ((x - cx).abs(), (y - cy).abs());
                a < w && b < h && (a > w - 3.0 || b > h - 3.0)
            }
        };
        // Wi-Fi, blue with white; the lock of the turning, with red; a torch that is on, taller than wide; a slider.
        paint(&disc(85.0, 338.0, 26.0), blue);
        paint(&disc(233.0, 268.0, 31.0), white);
        paint(&disc(233.0, 268.0, 11.0), red);
        paint(&disc(78.0, 500.0, 31.0), white);
        paint(&|x, y| (x - 78.0).abs() < 6.0 && (y - 500.0).abs() < 14.0, blue);
        paint(&|x, y| (x - 233.0).abs() < 31.0 && (y - 390.0).abs() < 70.0, white);
        assert_eq!(button(&l, 10.0, K, (390.0, 844.0)), None);
        let mut paint = |inside: &dyn Fn(f64, f64) -> bool, c: [u8; 3]| {
            for (x, y) in (0..1688).flat_map(|y| (0..800).map(move |x| (x, y))) {
                if inside((f64::from(x) - 10.0) / K, f64::from(y) / K) {
                    let at = ((y * 800 + x) * 4) as usize;
                    l.px[at..at + 3].copy_from_slice(&c);
                }
            }
        };
        paint(&disc(311.0, 268.0, 31.0), white);
        paint(&sheet(308.0, 265.0, 12.0, 9.0), blue);
        paint(&sheet(314.0, 271.0, 12.0, 9.0), blue);
        let at = button(&l, 10.0, K, (390.0, 844.0)).unwrap();
        assert!((at.0 - 311.0).hypot(at.1 - 268.0) < 2.0, "{at:?}");
    }
}
