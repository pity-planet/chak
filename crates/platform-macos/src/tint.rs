//! One colour for icons of every colour. Pure pixel work, so it is testable without a screen.

/// How the icons look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    Original,
    /// Shades of one colour; the drawing keeps its own light and dark.
    Shades([u8; 3]),
    /// Every tile alike, only the mark on it stands out in the colour.
    Marks([u8; 3]),
}

fn luminance(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Straight colour of a premultiplied pixel, 0 to 1.
fn straight(p: &[u8; 4]) -> Option<([f32; 3], f32)> {
    let a = f32::from(p[3]) / 255.0;
    (a > 0.02).then(|| ([0, 1, 2].map(|i| (f32::from(p[i]) / 255.0 / a).min(1.0)), a))
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colour most of the icon's rim has: the tile the mark sits on.
fn tile(pixels: &[u8], side: usize) -> Option<[f32; 3]> {
    let mut buckets = std::collections::HashMap::<[u8; 3], (u32, [f32; 3])>::new();
    for y in 0..side {
        for x in 0..side {
            // A frame between the rounded edge and the mark in the middle.
            let from_edge = x.min(y).min(side - 1 - x).min(side - 1 - y) as f32 / side as f32;
            if !(0.115..0.155).contains(&from_edge) {
                continue;
            }
            let i = (y * side + x) * 4;
            if let Some((c, a)) = straight(&[pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]) {
                if a > 0.5 {
                    let e = buckets.entry(c.map(|v| (v * 7.99) as u8 / 2)).or_default();
                    e.0 += 1;
                    for k in 0..3 {
                        e.1[k] += c[k];
                    }
                }
            }
        }
    }
    let (n, sum) = buckets.into_values().max_by_key(|(n, _)| *n)?;
    Some(sum.map(|s| s / n as f32))
}

/// Recolours premultiplied RGBA pixels of a square icon in place. Transparency at the edges stays as it is.
pub fn apply(pixels: &mut [u8], side: usize, look: Look) {
    debug_assert_eq!(pixels.len(), side * side * 4);
    let (color, marks) = match look {
        Look::Original => return,
        Look::Shades(c) => (c, false),
        Look::Marks(c) => (c, true),
    };
    let color = color.map(|v| f32::from(v) / 255.0);
    let base = if marks { tile(pixels, side) } else { None };
    // The farthest colour in the icon becomes full strength, so pale icons are as clear as strong ones.
    let distance = |c: [f32; 3], b: [f32; 3]| (0..3).map(|k| (c[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    let reach = base.map(|b| {
        let mut all: Vec<f32> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter_map(straight)
            .filter(|(_, a)| *a > 0.5)
            .map(|(c, _)| distance(c, b))
            .collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() * 97 / 100).copied().unwrap_or(1.0).max(0.25)
    });
    let (mut low, mut high) = (1.0f32, 0.0f32);
    for (c, a) in pixels.as_chunks::<4>().0.iter().filter_map(straight) {
        if a > 0.5 {
            low = low.min(luminance(c));
            high = high.max(luminance(c));
        }
    }
    let span = (high - low).max(0.2);
    for p in pixels.as_chunks_mut::<4>().0 {
        let Some((c, a)) = straight(p) else { continue };
        let (t, a) = match (base, reach) {
            (Some(b), Some(r)) => {
                let t = smooth(0.14, 0.62, distance(c, b) / r);
                // Glassy tiles count as whole ones, or they alone would stay pale.
                let a = (a / 0.6).min(1.0);
                // The tile lets the wallpaper through, the mark does not.
                (t, a * (0.74 + 0.26 * t))
            }
            _ => (0.12 + 0.88 * (luminance(c) - low) / span, a),
        };
        for k in 0..3 {
            let dark = color[k] * 0.16;
            p[k] = ((dark + (color[k] - dark) * t.clamp(0.0, 1.0)) * a * 255.0).round() as u8;
        }
        p[3] = (a * 255.0).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile with a square mark in the middle and one clear corner pixel.
    fn icon(tile: [u8; 3], mark: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..40 {
            for x in 0..40 {
                let c = if (14..26).contains(&x) && (14..26).contains(&y) { mark } else { tile };
                v.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        v[..4].copy_from_slice(&[0; 4]);
        v
    }
    fn at(v: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * 40 + x) * 4;
        [v[i], v[i + 1], v[i + 2], v[i + 3]]
    }

    #[test]
    fn differently_coloured_icons_end_up_alike() {
        let look = Look::Marks([240, 240, 245]);
        let mut results = Vec::new();
        for (t, m) in
            [([250, 225, 0], [60, 30, 30]), ([20, 120, 250], [255, 255, 255]), ([250, 250, 250], [230, 60, 50])]
        {
            let mut v = icon(t, m);
            apply(&mut v, 40, look);
            results.push((at(&v, 6, 20), at(&v, 20, 20)));
        }
        for (tile, mark) in &results {
            for k in 0..4 {
                assert!(tile[k].abs_diff(results[0].0[k]) <= 4, "{results:?}");
                assert!(mark[k].abs_diff(results[0].1[k]) <= 12, "{results:?}");
            }
            assert!(mark[0] > 200 && tile[0] < 60);
        }
    }

    #[test]
    fn shades_carry_no_other_colour_and_clear_stays_clear() {
        let mut v = icon([250, 40, 0], [0, 200, 90]);
        apply(&mut v, 40, Look::Shades([255, 255, 255]));
        assert_eq!(at(&v, 0, 0), [0; 4]);
        for p in v.as_chunks::<4>().0 {
            assert!(p[0] == p[1] && p[1] == p[2]);
        }
    }

    #[test]
    fn original_changes_nothing() {
        let v = icon([1, 2, 3], [4, 5, 6]);
        let mut w = v.clone();
        apply(&mut w, 40, Look::Original);
        assert_eq!(v, w);
    }
}
