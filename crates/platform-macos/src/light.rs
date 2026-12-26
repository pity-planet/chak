//! The one light of the app, for the shapes that are not web pages. The same field, the same ladder of colours and the
//! same springs as in `apps/desktop-ui/src/look/light.ts`, where they are explained; both are tested against the same
//! colours. It is painted into a small picture that the window server enlarges smoothly, and only while it moves.

use crate::blob::quietly;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGImage, CGImageAlphaInfo};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CACurrentMediaTime, CALayer};
use std::cell::{Cell, RefCell};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    Violet,
    Ember,
    Lime,
    Coral,
    Sky,
    Sun,
    Teal,
    Ink,
    Lilac,
    Rose,
    Dusk,
    Steel,
    Clay,
}
impl Hue {
    const ALL: [(&'static str, Self); 13] = [
        ("violet", Self::Violet),
        ("ember", Self::Ember),
        ("lime", Self::Lime),
        ("coral", Self::Coral),
        ("sky", Self::Sky),
        ("sun", Self::Sun),
        ("teal", Self::Teal),
        ("ink", Self::Ink),
        ("lilac", Self::Lilac),
        ("rose", Self::Rose),
        ("dusk", Self::Dusk),
        ("steel", Self::Steel),
        ("clay", Self::Clay),
    ];
    /// By the name it has on the pages.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|h| h.0 == name).map(|h| h.1)
    }
    /// Hue at the far side, in the body and in the heart, in degrees, and how strong the colour gets.
    const fn tint(self) -> [f64; 4] {
        match self {
            Self::Violet => [276.0, 291.0, 312.0, 0.26],
            Self::Ember => [8.0, 37.0, 70.0, 0.215],
            Self::Lime => [208.0, 152.0, 128.0, 0.2],
            Self::Coral => [338.0, 22.0, 50.0, 0.225],
            Self::Ink => [276.0, 263.0, 246.0, 0.225],
            Self::Lilac => [288.0, 316.0, 344.0, 0.2],
            Self::Rose => [330.0, 4.0, 24.0, 0.235],
            Self::Dusk => [282.0, 342.0, 28.0, 0.165],
            Self::Steel => [265.0, 242.0, 224.0, 0.062],
            Self::Clay => [330.0, 8.0, 42.0, 0.075],
            Self::Teal => [245.0, 200.0, 172.0, 0.135],
            Self::Sun => [18.0, 50.0, 90.0, 0.19],
            Self::Sky => [256.0, 241.0, 230.0, 0.165],
        }
    }
}

fn around(from: f64, to: f64) -> f64 {
    ((to - from) % 360.0 + 540.0) % 360.0 - 180.0
}
fn linear(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (s, k) = h.sin_cos();
    let (a, b) = (k * c, s * c);
    let x = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let y = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let z = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * x - 3.307_711_591_3 * y + 0.230_969_929_2 * z,
        -1.268_438_004_6 * x + 2.609_757_401_1 * y - 0.341_319_396_5 * z,
        -0.004_196_086_3 * x - 0.703_418_614_7 * y + 1.707_614_701 * z,
    ]
}
fn colour(hue: Hue, t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let [far, body, heart, strong] = hue.tint();
    let light = 0.85 * t.powf(0.75);
    if light < 0.004 {
        return [0; 3];
    }
    let strength =
        if t < 0.72 { 1.0 - 0.75 * ((0.72 - t) / 0.72).powf(2.2) } else { 1.0 - 0.5 * ((t - 0.72) / 0.28).powi(2) };
    let (a, c) = (around(body, far), around(body, heart));
    let turn = body + (1.0 - t).powi(2) * a - 2.0 * t * (1.0 - t) * (a + c) / 2.0 + t * t * c;
    let h = turn.to_radians();
    let (mut most, mut over) = (0.0, 0.4);
    for _ in 0..16 {
        let c = (most + over) / 2.0;
        if linear(light, c, h).iter().all(|v| (0.0..=1.0).contains(v)) {
            most = c;
        } else {
            over = c;
        }
    }
    let want: f64 = strength * strong;
    let c = want / (1.0 + (want / most.max(1e-4)).powi(4)).powf(0.25);
    linear(light, c, h).map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    })
}

/// Which side hangs on the frame of the screen and stays as black as the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    Left,
    Right,
    Top,
    /// Stands free.
    None,
}

/// Where the light rests in points, how far it reaches and how bright it is there and at most.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub hue: Hue,
    pub at: (f64, f64),
    pub reach: (f64, f64),
    pub rest: f64,
    pub full: f64,
    pub root: Root,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct End {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
}
/// Stiffness and damping of the end in front and of the end behind.
const FRONT: (f64, f64) = (165.0, 21.0);
const TAIL: (f64, f64) = (48.0, 12.4);
/// Points to a cell of the picture.
const CELL: f64 = 6.0;
const ROOT: f64 = 26.0;
/// So much of it is left where it meets the frame of the screen.
const FRAME: f64 = 0.55;
/// Where the light does not reach, its own deepest colour stays: such a part of how bright it rests, as in light.ts.
const DEEP: f64 = 0.46;

#[derive(Debug, Clone, Copy)]
struct Light {
    spec: Spec,
    front: End,
    tail: End,
    /// How bright the rest is now, and how far it reaches; both follow the wish, so that a light can go out as softly
    /// as it came and shrink with the form it is in.
    rest: f64,
    reach: (f64, f64),
}
impl Light {
    fn new(spec: Spec) -> Self {
        let e = End { x: spec.at.0, y: spec.at.1, vx: 0.0, vy: 0.0 };
        Self { spec, front: e, tail: e, rest: spec.rest, reach: spec.reach }
    }
    fn length(&self) -> f64 {
        (self.front.x - self.tail.x).hypot(self.front.y - self.tail.y)
    }
    fn glow(&self) -> f64 {
        let part = 1.0 - (-3.2 * self.length() / (self.reach.0 + self.reach.1)).exp();
        self.rest + (self.spec.full - self.rest).max(0.0) * part * (self.rest / self.spec.rest.max(0.05)).min(1.0)
    }
    /// One moment further. Answers whether anything still moves.
    fn step(&mut self, seconds: f64) -> bool {
        let n = (seconds / 0.008).ceil().max(1.0);
        let t = seconds / n;
        let (x, y) = self.spec.at;
        let mut moving = false;
        for (e, (stiff, damp)) in [(&mut self.front, FRONT), (&mut self.tail, TAIL)] {
            for _ in 0..n as u32 {
                e.vx += ((x - e.x) * stiff - e.vx * damp) * t;
                e.x += e.vx * t;
                e.vy += ((y - e.y) * stiff - e.vy * damp) * t;
                e.y += e.vy * t;
            }
            moving |= (x - e.x).hypot(y - e.y) > 0.4 || e.vx.hypot(e.vy) > 3.0;
        }
        self.rest += (self.spec.rest - self.rest) * (1.0 - (-seconds / 0.12).exp());
        let part = 1.0 - (-seconds / 0.08).exp();
        for (now, to) in [(&mut self.reach.0, self.spec.reach.0), (&mut self.reach.1, self.spec.reach.1)] {
            *now += (to - *now) * part;
            moving |= (to - *now).abs() > 1.0;
        }
        if (self.spec.rest - self.rest).abs() > 0.004 {
            moving = true;
        } else {
            self.rest = self.spec.rest;
        }
        if !moving {
            *self = Self::new(self.spec);
        }
        moving
    }
    fn paint(&self, cells: &mut [[u8; 4]], columns: usize, (w, h): (f64, f64), ladder: &[[u8; 4]; 256]) {
        let (rx, ry) = self.reach;
        let deep = DEEP * self.rest * 255.0;
        let glow = (self.glow() * 255.0 - deep).max(0.0);
        let (tx, ty) = (self.tail.x / rx, self.tail.y / ry);
        let (ax, ay) = (self.front.x / rx - tx, self.front.y / ry - ty);
        let long = ax * ax + ay * ay;
        let drawn = (long.sqrt() / 1.4).min(1.0);
        let slim = 1.0 - 0.18 * drawn;
        let edge = |d: f64| {
            let v = (d / ROOT).clamp(0.0, 1.0);
            FRAME + (1.0 - FRAME) * v * v * (3.0 - 2.0 * v)
        };
        let rows = cells.len() / columns;
        for (j, row) in cells.chunks_exact_mut(columns).enumerate() {
            let y = (j as f64 + 0.5) / rows as f64 * h;
            for (i, cell) in row.iter_mut().enumerate() {
                let x = (i as f64 + 0.5) / columns as f64 * w;
                let (qx, qy) = (x / rx - tx, y / ry - ty);
                let s = if long > 1e-6 { ((qx * ax + qy * ay) / long).clamp(0.0, 1.0) } else { 1.0 };
                let (dx, dy) = (qx - s * ax, qy - s * ay);
                let wide = slim * (1.0 - 0.34 * drawn * (1.0 - s));
                let u2 = (dx * dx + dy * dy) / (wide * wide);
                let root = match self.spec.root {
                    Root::Left => edge(x),
                    Root::Right => edge(w - x),
                    Root::Top => edge(y),
                    Root::None => 1.0,
                };
                let near = if u2 >= 1.0 { 0.0 } else { glow * (1.0 - u2).powf(1.2) * (1.0 - 0.6 * drawn * (1.0 - s)) };
                let v = (deep + near) * root;
                *cell = ladder[(v as usize).min(255)];
            }
        }
    }
}

/// The picture of the light as a layer.
pub struct Lamp {
    pub layer: Retained<CALayer>,
    size: (f64, f64),
    light: Cell<Light>,
    ladder: RefCell<(Hue, Box<[[u8; 4]; 256]>)>,
    seen: Cell<f64>,
    moving: Cell<bool>,
    reduce: Cell<bool>,
}
impl Lamp {
    pub fn new(size: (f64, f64), spec: Spec) -> Self {
        let layer = CALayer::new();
        layer.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(size.0, size.1)));
        let me = Self {
            layer,
            size,
            light: Cell::new(Light::new(spec)),
            ladder: RefCell::new((spec.hue, ladder(spec.hue))),
            seen: Cell::new(0.0),
            moving: Cell::new(false),
            reduce: Cell::new(false),
        };
        me.draw();
        me
    }
    pub fn set_reduce(&self, on: bool) {
        self.reduce.set(on);
    }
    /// Sends the light somewhere else, or changes how bright it is. Answers whether it was at rest: then `tick` has to
    /// be called from now on until it says no.
    pub fn aim(&self, spec: Spec) -> bool {
        let mut l = self.light.get();
        l.spec = spec;
        if self.reduce.get() {
            l = Light::new(spec);
        }
        self.light.set(l);
        if self.ladder.borrow().0 != spec.hue {
            *self.ladder.borrow_mut() = (spec.hue, ladder(spec.hue));
        }
        let resting = !self.moving.replace(true);
        if resting {
            self.seen.set(self.now());
        }
        resting
    }
    /// Puts the light somewhere, without a way there.
    pub fn put(&self, spec: Spec) {
        self.aim(spec);
        self.light.set(Light::new(spec));
        self.draw();
    }
    pub fn spec(&self) -> Spec {
        self.light.get().spec
    }
    /// The time of the layer, which runs slower when a movement is looked at in slow motion.
    fn now(&self) -> f64 {
        self.layer.convertTime_fromLayer(CACurrentMediaTime(), None)
    }
    /// Moves it on to this moment and draws it. Answers whether it still moves; at rest it costs nothing.
    pub fn tick(&self) -> bool {
        if !self.moving.get() {
            return false;
        }
        let now = self.now();
        let mut l = self.light.get();
        let on = l.step((now - self.seen.replace(now)).clamp(0.0, 0.05));
        self.light.set(l);
        self.moving.set(on);
        self.draw();
        on
    }
    fn draw(&self) {
        let (w, h) = self.size;
        let (columns, rows) = ((w / CELL).ceil() as usize, (h / CELL).ceil() as usize);
        let mut cells = vec![[0u8; 4]; columns * rows];
        self.light.get().paint(&mut cells, columns, self.size, &self.ladder.borrow().1);
        let Some(image) = picture(&mut cells, columns, rows) else { return };
        let image: &AnyObject = (*image).as_ref();
        // SAFETY: an image is what the contents of a layer can be.
        quietly(|| unsafe { self.layer.setContents(Some(image)) });
    }
}

fn ladder(hue: Hue) -> Box<[[u8; 4]; 256]> {
    Box::new(std::array::from_fn(|i| {
        let [r, g, b] = colour(hue, i as f64 / 255.0);
        [r, g, b, 255]
    }))
}
fn picture(cells: &mut [[u8; 4]], w: usize, h: usize) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    // The colours were measured as sRGB, whatever the display is.
    // SAFETY: a constant of the framework.
    let space = CGColorSpace::with_name(Some(unsafe { objc2_core_graphics::kCGColorSpaceSRGB }))?;
    // SAFETY: the buffer holds w * h pixels of four bytes and outlives the context, which only reads it for the copy.
    let context = unsafe {
        CGBitmapContextCreate(
            cells.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGBitmapContextCreateImage(Some(&context))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SPEC: Spec =
        Spec { hue: Hue::Sky, at: (100.0, 50.0), reach: (80.0, 60.0), rest: 0.5, full: 0.95, root: Root::Right };

    #[test]
    fn the_same_colours_as_on_the_pages() {
        // From light.test.ts.
        let hex = |h: Hue| {
            [0.15, 0.42, 0.6, 0.9].map(|t| {
                let [r, g, b] = colour(h, t);
                format!("{r:02x}{g:02x}{b:02x}")
            })
        };
        assert_eq!(hex(Hue::Sky), ["011830", "0e5886", "1f83b8", "68c6f4"]);
        assert_eq!(hex(Hue::Lime), ["001c1a", "07643e", "2b9135", "99cc60"]);
        assert_eq!(hex(Hue::Ember), ["32020a", "942613", "c3541c", "f7a452"]);
        assert_eq!(hex(Hue::Violet), ["130547", "562eba", "8752ea", "d0a1fc"]);
        assert_eq!(colour(Hue::Coral, 0.0), [0; 3]);
    }
    #[test]
    fn the_same_hues_as_on_the_pages() {
        let text = include_str!("../../../apps/desktop-ui/src/look/light.ts");
        for (name, hue) in Hue::ALL {
            let line = text.lines().find_map(|l| l.trim().strip_prefix(&format!("{name}: [")));
            let line = line.and_then(|l| l.split(']').next()).unwrap_or_else(|| panic!("no {name}"));
            let numbers: Vec<f64> = line.split(',').map(|n| n.trim().parse().unwrap()).collect();
            assert_eq!(numbers, hue.tint(), "{name}");
            assert_eq!(Hue::named(name), Some(hue));
        }
        assert_eq!(Hue::named("plaid"), None);
    }
    #[test]
    fn it_brightens_on_the_way_and_comes_to_rest() {
        let mut l = Light::new(SPEC);
        l.spec.at = (10.0, 50.0);
        let (mut most, mut frames): (f64, u32) = (0.0, 0);
        while l.step(1.0 / 60.0) && frames < 300 {
            frames += 1;
            most = most.max(l.glow());
        }
        assert!(most > 0.6 && frames < 110, "{most} {frames}");
        assert!((l.glow() - 0.5).abs() < 1e-9 && l.front.x == 10.0);
        // Sent out, it goes dark and stays dark.
        l.spec.rest = 0.0;
        l.spec.at = (-60.0, 50.0);
        for _ in 0..200 {
            l.step(1.0 / 60.0);
        }
        assert!(l.glow() < 0.005);
    }
    #[test]
    fn the_side_on_the_frame_is_darker() {
        let l = Light::new(Spec { at: (190.0, 50.0), ..SPEC });
        let mut cells = vec![[0u8; 4]; 50 * 25];
        l.paint(&mut cells, 50, (200.0, 100.0), &ladder(Hue::Sky));
        let sum = |c: &[u8; 4]| c[..3].iter().map(|v| u32::from(*v)).sum::<u32>();
        // Darker than a little further in, and yet no black.
        assert!(cells.chunks(50).all(|r| sum(&r[49]) < sum(&r[42]) && sum(&r[49]) > 20));
        assert!(cells.iter().any(|c| c[2] > 100));
    }
}
