//! What a phone looks like, by the name Apple counts it under. One that is not known yet, as a newer one, counts as the most
//! usual; everything of it can still be seen and used.

use std::sync::{Mutex, PoisonError};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    /// How it sends its picture, and how large it is in its own points.
    pub pixels: (f64, f64),
    pub points: (f64, f64),
    /// How long its screen is in the hand, in millimetres.
    pub long: f64,
    /// Its round corners, in its points.
    pub radius: f64,
}
const fn kind(w: f64, h: f64, by: f64, inch: f64, radius: f64) -> Kind {
    Kind { pixels: (w, h), points: (w / by, h / by), long: h / inch * 25.4, radius }
}
const USUAL: Kind = kind(1170.0, 2532.0, 3.0, 460.0, 47.0);
#[rustfmt::skip]
const ALL: &[(&[&str], Kind)] = &[
    (&["12,8", "14,6"], kind(750.0, 1334.0, 2.0, 326.0, 0.0)),
    (&["10,3", "10,6", "11,2", "12,3"], kind(1125.0, 2436.0, 3.0, 458.0, 39.0)),
    (&["11,8", "12,1"], kind(828.0, 1792.0, 2.0, 326.0, 41.0)),
    (&["11,4", "11,6", "12,5"], kind(1242.0, 2688.0, 3.0, 458.0, 39.0)),
    // The small ones draw in one size and show it in another.
    (&["13,1", "14,4"], Kind { pixels: (1125.0, 2436.0), points: (375.0, 812.0), long: 124.9, radius: 44.0 }),
    (&["13,2", "13,3", "14,2", "14,5", "14,7", "17,5"], USUAL),
    (&["13,4", "14,3", "14,8"], kind(1284.0, 2778.0, 3.0, 458.0, 53.0)),
    (&["15,2", "15,4", "16,1", "17,3"], kind(1179.0, 2556.0, 3.0, 460.0, 55.0)),
    (&["15,3", "15,5", "16,2", "17,4"], kind(1290.0, 2796.0, 3.0, 460.0, 55.0)),
    (&["17,1", "18,1", "18,3"], kind(1206.0, 2622.0, 3.0, 460.0, 62.0)),
    (&["17,2", "18,2"], kind(1320.0, 2868.0, 3.0, 460.0, 62.0)),
    (&["18,4"], kind(1260.0, 2736.0, 3.0, 460.0, 62.0)),
];
/// A tablet nobody knows yet is taken for the most usual one.
const TABLET: Kind = kind(1640.0, 2360.0, 2.0, 264.0, 18.0);
#[rustfmt::skip]
const TABLETS: &[(&[&str], Kind)] = &[
    (&["14,1", "14,2", "16,1", "16,2"], kind(1488.0, 2266.0, 2.0, 326.0, 21.0)),
    (&["11,1", "11,2"], kind(1536.0, 2048.0, 2.0, 326.0, 0.0)),
    (&["7,11", "7,12", "11,6", "11,7", "12,1", "12,2"], kind(1620.0, 2160.0, 2.0, 264.0, 0.0)),
    (&["11,3", "11,4"], kind(1668.0, 2224.0, 2.0, 264.0, 0.0)),
    (&["8,1", "8,2", "8,3", "8,4", "8,9", "8,10", "13,4", "13,5", "13,6", "13,7", "14,3", "14,4"], kind(1668.0, 2388.0, 2.0, 264.0, 18.0)),
    (&["16,3", "16,4", "17,1", "17,2"], kind(1668.0, 2420.0, 2.0, 264.0, 30.0)),
    (&["8,5", "8,6", "8,7", "8,8", "8,11", "8,12", "13,8", "13,9", "13,10", "13,11", "14,5", "14,6", "14,10", "14,11", "15,5", "15,6"], kind(2048.0, 2732.0, 2.0, 264.0, 18.0)),
    (&["16,5", "16,6", "17,3", "17,4"], kind(2064.0, 2752.0, 2.0, 264.0, 30.0)),
];
pub fn of(model: &str) -> Kind {
    if let Some(n) = model.strip_prefix("iPad") {
        return TABLETS.iter().find(|k| k.0.contains(&n)).map_or(TABLET, |k| k.1);
    }
    let n = model.strip_prefix("iPhone").unwrap_or_default();
    ALL.iter().find(|k| k.0.contains(&n)).map_or(USUAL, |k| k.1)
}

/// What a device that stands in no list here has said of itself.
static LEARNT: Mutex<Option<(String, Kind)>> = Mutex::new(None);
fn listed(model: &str) -> bool {
    let within = |all: &[(&[&str], Kind)], n: &str| all.iter().any(|k| k.0.contains(&n));
    match (model.strip_prefix("iPhone"), model.strip_prefix("iPad")) {
        (Some(n), _) => within(ALL, n),
        (_, Some(n)) => within(TABLETS, n),
        _ => false,
    }
}
/// How large the glass of a device is, in its own words. Those that are listed are known better: also how round they are.
pub fn learn(model: &str, pixels: (f64, f64), by: f64, long: f64) {
    if listed(model) {
        return;
    }
    let points = (pixels.0 / by, pixels.1 / by);
    // The long ones have round corners, in about this measure; the others have a button below, or are tablets.
    let radius = match pixels.1 / pixels.0 {
        r if r > 1.9 => points.0 * 0.145,
        _ if model.starts_with("iPad") => 18.0,
        _ => 0.0,
    };
    let kind = Kind { pixels, points, long, radius };
    *LEARNT.lock().unwrap_or_else(PoisonError::into_inner) = Some((model.to_owned(), kind));
}
static NOW: Mutex<Kind> = Mutex::new(USUAL);
/// Says whether it is another one than before.
pub fn set(model: &str) -> bool {
    let learnt = LEARNT.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let new = learnt.filter(|(m, _)| m == model).map_or_else(|| of(model), |(_, k)| k);
    std::mem::replace(&mut *NOW.lock().unwrap_or_else(PoisonError::into_inner), new) != new
}
/// What the person calls it.
pub fn called() -> &'static str {
    let (w, h) = now().pixels;
    // A phone is much longer than it is wide.
    if h / w > 1.6 {
        "아이폰"
    } else {
        "아이패드"
    }
}
pub fn now() -> Kind {
    *NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phone_has_a_form_and_none_stands_twice() {
        let mut seen = std::collections::HashSet::new();
        for (names, k) in ALL {
            assert!(names.iter().all(|n| seen.insert(n)));
            let (a, b) = (k.pixels.0 / k.pixels.1, k.points.0 / k.points.1);
            assert!((a - b).abs() < 0.001 && (100.0..165.0).contains(&k.long), "{names:?}");
        }
        assert_eq!(of("iPhone14,7").points, (390.0, 844.0));
        assert_eq!((of("iPhone14,7").long * 10.0).round(), 1398.0);
        assert_eq!((of("iPhone99,1"), of("")), (USUAL, USUAL));
    }
    #[test]
    fn every_tablet_has_a_form_from_the_smallest_to_the_largest() {
        let mut seen = std::collections::HashSet::new();
        for (names, k) in TABLETS {
            assert!(names.iter().all(|n| seen.insert(n)));
            let r = k.pixels.1 / k.pixels.0;
            assert!((1.33..1.53).contains(&r) && (150.0..290.0).contains(&k.long), "{names:?} {r} {}", k.long);
        }
    }
    #[test]
    fn one_that_is_new_is_taken_at_its_word() {
        learn("iPhone98,1", (1200.0, 2700.0), 3.0, 150.0);
        let k = LEARNT.lock().unwrap().clone().unwrap();
        assert_eq!((k.0.as_str(), k.1.points, k.1.radius.round()), ("iPhone98,1", (400.0, 900.0), 58.0));
        // One that is listed is not talked into anything.
        learn("iPhone14,7", (1.0, 2.0), 3.0, 150.0);
        assert_eq!(LEARNT.lock().unwrap().clone().unwrap().0, "iPhone98,1");
    }
}
