/**
 * The one light of the app. Every coloured surface is black and has one light in it: a field of one strength, turned
 * into colour by one ladder from black over a deep and a full colour to a pale heart. Only the hue differs from surface
 * to surface. The light rests, deep and quiet, where the chosen thing or the value is. When something moves it is drawn
 * out along the way and brightens with its length, and it calms down again where the movement ends.
 *
 * The numbers were measured from a film of a lit poster. `crates/platform-macos/src/light.rs` draws the same light for
 * the shapes that are not web pages; both are checked against the same colours.
 */
export type Name = "sky" | "ink" | "violet" | "lilac" | "rose" | "ember" | "sun" | "lime" | "teal" | "coral" | "dusk" | "steel" | "clay" | "paper" | "black";
/** One of ours, or a colour the user chose. */
export type Hue = Name | `#${string}`;

/** Hue at the far side, in the body and in the heart, in degrees, and how strong the colour gets. */
type Tint = readonly [number, number, number, number];
const HUES: Record<Name, Tint> = {
  sky: [256, 241, 230, 0.165],
  ink: [276, 263, 246, 0.225],
  violet: [276, 291, 312, 0.26],
  lilac: [288, 316, 344, 0.2],
  rose: [330, 4, 24, 0.235],
  ember: [8, 37, 70, 0.215],
  sun: [18, 50, 90, 0.19],
  lime: [208, 152, 128, 0.2],
  teal: [245, 200, 172, 0.135],
  coral: [338, 22, 50, 0.225],
  dusk: [282, 342, 28, 0.165],
  steel: [265, 242, 224, 0.062],
  clay: [330, 8, 42, 0.075],
  paper: [265, 262, 250, 0.012],
  black: [265, 262, 250, 0.03],
};
/** The ladder. One smooth curve each for how light, how strong and which hue: a bend in any of them would be seen as a
    ring in the light. */
const lightness = (t: number) => 0.85 * t ** 0.75;
const strength = (t: number) => (t < 0.72 ? 1 - 0.75 * ((0.72 - t) / 0.72) ** 2.2 : 1 - 0.5 * ((t - 0.72) / 0.28) ** 2);
const around = (from: number, to: number) => ((((to - from) % 360) + 540) % 360) - 180;
function degrees([far, body, heart]: readonly number[], t: number) {
  // Through the hue of the body half way up.
  const a = around(body!, far!), c = around(body!, heart!), pull = -(a + c) / 2;
  return body! + (1 - t) ** 2 * a + 2 * t * (1 - t) * pull + t ** 2 * c;
}

const own = new Map<string, Tint>();
/** The hue of a chosen colour. Its lightness does not count: that is the business of the light. */
function tint(hue: Hue): Tint {
  if (!hue.startsWith("#")) return HUES[hue as Name];
  let t = own.get(hue);
  if (!t) {
    const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => { const v = Number.parseInt(hue.slice(i, i + 2), 16) / 255 || 0; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b), m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b), s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    const x = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, y = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s, deg = (Math.atan2(y, x) * 180) / Math.PI;
    t = [deg - 16, deg, deg + 20, Math.min(0.23, Math.hypot(x, y) * 1.15)];
    own.set(hue, t);
  }
  return t;
}

function gamma(v: number) { return v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055; }
/** From lightness, strength and hue of the OKLab space, so that all hues are equally light at the same step. */
function linear(L: number, c: number, h: number): [number, number, number] {
  const a = Math.cos(h) * c, b = Math.sin(h) * c;
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3, m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3, s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
}
const shown = (c: readonly number[]) => c.every((v) => v >= 0 && v <= 1);
function rgb(L: number, C: number, deg: number): [number, number, number] {
  if (L < 0.004) return [0, 0, 0];
  const h = (deg * Math.PI) / 180;
  let most = 0, over = 0.4;
  for (let i = 0; i < 16; i++) { const c = (most + over) / 2; if (shown(linear(L, c, h))) most = c; else over = c; }
  // Close to the strongest a screen can show, it bends off instead of being cut: a cut would be seen as a ring.
  const c = C / (1 + (C / Math.max(1e-4, most)) ** 4) ** 0.25;
  return linear(L, c, h).map((v) => Math.round(gamma(Math.min(1, Math.max(0, v))) * 255)) as [number, number, number];
}
/** The colour of a hue at a strength between 0 and 1. */
export function colour(hue: Hue, t: number): [number, number, number] {
  const v = Math.min(1, Math.max(0, t));
  const t4 = tint(hue);
  return rgb(lightness(v), strength(v) * t4[3], degrees(t4, v));
}
export const css = (hue: Hue, t: number) => `rgb(${colour(hue, t).join(" ")})`;

const ladders = new Map<Hue, Uint32Array>();
/** All 256 steps as pixels. */
export function ladder(hue: Hue): Uint32Array {
  let l = ladders.get(hue);
  if (!l) {
    l = Uint32Array.from({ length: 256 }, (_, i) => { const [r, g, b] = colour(hue, i / 255); return (255 << 24 | b << 16 | g << 8 | r) >>> 0; });
    ladders.set(hue, l);
  }
  return l;
}

/** How the light falls off from its middle to its rim, by the square of the distance: flat, then steeper, then soft. */
const FALL = Float32Array.from({ length: 257 }, (_, i) => { const u2 = i / 256; return (1 - u2) ** 1.2; });

export type Side = "left" | "right" | "top" | "bottom";
export interface Spec {
  hue: Hue;
  /** Where it rests, in points. */
  x: number;
  y: number;
  /** How far it reaches each way. */
  rx: number;
  ry: number;
  /** How bright it is at rest and at most, on the ladder. */
  rest: number;
  full: number;
  /** Sides that hang on the frame of the screen and are darker there. */
  root: readonly Side[];
}
const ROOT = 26;
/** So much of it is left where it meets the frame of the screen. */
const FRAME = 0.55;
/** Where the light does not reach, its own deepest colour stays and no black: such a part of how bright it rests. */
export const DEEP = 0.46;

interface End { x: number; y: number; vx: number; vy: number }
/** Stiffness and damping of the end in front and of the end behind. */
const FRONT = [165, 21] as const, TAIL = [48, 12.4] as const;

export class Light {
  spec: Spec;
  readonly front: End;
  readonly tail: End;
  constructor(spec: Spec) {
    this.spec = spec;
    this.front = { x: spec.x, y: spec.y, vx: 0, vy: 0 };
    this.tail = { ...this.front };
  }
  /** How far it is drawn out. */
  get length() { return Math.hypot(this.front.x - this.tail.x, this.front.y - this.tail.y); }
  /** Bright by its length: at rest there is none. */
  get glow() {
    const { rest, full, rx, ry } = this.spec;
    return rest + (full - rest) * (1 - Math.exp((-3.2 * this.length) / (rx + ry)));
  }
  /** Comes in from outside, on its way towards (dx, dy). */
  enter(dx: number, dy: number, w: number, h: number) {
    const n = Math.hypot(dx, dy) || 1, [ux, uy] = [dx / n, dy / n];
    const { x, y, rx, ry } = this.spec;
    // Just outside the side it comes from.
    const far = (ux > 0.1 ? x + rx * 0.7 : ux < -0.1 ? w - x + rx * 0.7 : 0) * Math.abs(ux) + (uy > 0.1 ? y + ry * 0.7 : uy < -0.1 ? h - y + ry * 0.7 : 0) * Math.abs(uy);
    Object.assign(this.front, { x: x - ux * far, y: y - uy * far, vx: ux * far * 3.2, vy: uy * far * 3.2 });
    Object.assign(this.tail, { x: x - ux * far, y: y - uy * far, vx: 0, vy: 0 });
  }
  /** A shove, in points a second. */
  push(vx: number, vy: number) { this.front.vx += vx; this.front.vy += vy; this.tail.vx += vx * 0.12; this.tail.vy += vy * 0.12; }
  settle() { for (const e of [this.front, this.tail]) Object.assign(e, { x: this.spec.x, y: this.spec.y, vx: 0, vy: 0 }); }
  /** One moment further. Answers whether anything still moves. */
  step(seconds: number): boolean {
    const { x, y } = this.spec;
    // Small steps, so that a frame that came late does not make a stiff spring jump.
    const n = Math.max(1, Math.ceil(seconds / 0.008)), t = seconds / n;
    let moving = false;
    for (const [e, [stiff, damp]] of [[this.front, FRONT], [this.tail, TAIL]] as const) {
      for (let i = 0; i < n; i++) {
        e.vx += ((x - e.x) * stiff - e.vx * damp) * t; e.x += e.vx * t;
        e.vy += ((y - e.y) * stiff - e.vy * damp) * t; e.y += e.vy * t;
      }
      moving ||= Math.hypot(x - e.x, y - e.y) > 0.4 || Math.hypot(e.vx, e.vy) > 3;
    }
    if (!moving) this.settle();
    return moving;
  }
  /** Draws it into cells that cover `w` by `h` points. */
  paint(cells: Uint32Array, columns: number, rows: number, w: number, h: number) {
    const { hue, rx, ry, root } = this.spec;
    const steps = ladder(hue), deep = DEEP * this.spec.rest * 255, glow = Math.max(0, this.glow * 255 - deep);
    const [tx, ty] = [this.tail.x / rx, this.tail.y / ry];
    const [ax, ay] = [this.front.x / rx - tx, this.front.y / ry - ty];
    const long = ax * ax + ay * ay;
    /** Drawn out it gets thinner, and it is thinner and dimmer behind than in front. */
    const drawn = Math.min(1, Math.sqrt(long) / 1.4), slim = 1 - 0.18 * drawn;
    const edge = (d: number) => { const v = Math.min(1, Math.max(0, d / ROOT)); return FRAME + (1 - FRAME) * v * v * (3 - 2 * v); };
    const across = Float32Array.from({ length: columns }, (_, i) => { const x = ((i + 0.5) / columns) * w; return (root.includes("left") ? edge(x) : 1) * (root.includes("right") ? edge(w - x) : 1); });
    for (let j = 0; j < rows; j++) {
      const y = ((j + 0.5) / rows) * h, qy = y / ry - ty;
      const down = (root.includes("top") ? edge(y) : 1) * (root.includes("bottom") ? edge(h - y) : 1);
      for (let i = 0; i < columns; i++) {
        const qx = (((i + 0.5) / columns) * w) / rx - tx;
        const s = long > 1e-6 ? Math.min(1, Math.max(0, (qx * ax + qy * ay) / long)) : 1;
        const dx = qx - s * ax, dy = qy - s * ay;
        const wide = slim * (1 - 0.34 * drawn * (1 - s));
        const u2 = (dx * dx + dy * dy) / (wide * wide);
        const v = (deep + (u2 >= 1 ? 0 : glow * FALL[(u2 * 256) | 0]! * (1 - 0.6 * drawn * (1 - s)))) * across[i]! * down;
        cells[j * columns + i] = steps[v | 0]!;
      }
    }
  }
}
