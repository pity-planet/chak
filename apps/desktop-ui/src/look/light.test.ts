import { expect, test } from "vitest";
import { colour, ladder, Light, type Hue, type Spec } from "./light";

const spec: Spec = { hue: "sky", x: 100, y: 50, rx: 80, ry: 60, rest: 0.5, full: 0.95, root: [] };
const lum = ([r, g, b]: readonly number[]) => { const f = (c = 0) => { const v = c / 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
const ALL: Hue[] = ["sky", "ink", "violet", "lilac", "rose", "ember", "sun", "lime", "teal", "coral", "dusk", "steel", "clay", "paper", "black"];

test("every ladder begins at black and never gets darker on the way up", () => {
  for (const hue of ALL) {
    expect(colour(hue, 0)).toEqual([0, 0, 0]);
    let last = -1;
    for (let i = 0; i <= 40; i++) { const l = lum(colour(hue, i / 40)); expect(l, `${hue} ${i}`).toBeGreaterThanOrEqual(last - 0.004); last = l; }
  }
});
test("white words can be read on the light while it rests", () => {
  // Pages rest at 0.42 and cards at 0.5; small print is white at 84 %.
  for (const hue of ALL) {
    const page = lum(colour(hue, 0.42)), card = lum(colour(hue, 0.5));
    expect(1.05 / (card + 0.05), hue).toBeGreaterThan(5);
    const soft = (bg: readonly number[]) => lum(bg.map((c) => 255 * 0.84 + c * 0.16));
    expect((soft(colour(hue, 0.42)) + 0.05) / (page + 0.05), hue).toBeGreaterThan(4.5);
  }
});
test("a colour of the user's keeps its hue and gets the same light", () => {
  const [r, g, b] = colour("#7cc4ff", 0.5);
  expect(b).toBeGreaterThan(g); expect(g).toBeGreaterThan(r);
  expect(Math.abs(lum(colour("#ffffff", 0.5)) - lum(colour("#ff8f8f", 0.5)))).toBeLessThan(0.05);
  expect(colour("#zz", 0)).toEqual([0, 0, 0]);
});
test("the same colours as in the native shapes", () => {
  const some = (["sky", "lime", "ember", "violet"] as const).map((h) => [0.15, 0.42, 0.6, 0.9].map((t) => colour(h, t).map((c) => c.toString(16).padStart(2, "0")).join("")).join(" "));
  expect(some).toMatchInlineSnapshot(`
    [
      "011830 0e5886 1f83b8 68c6f4",
      "001c1a 07643e 2b9135 99cc60",
      "32020a 942613 c3541c f7a452",
      "130547 562eba 8752ea d0a1fc",
    ]
  `);
});
test("at rest it is round and quiet, on the way it is drawn out and bright, and it comes to rest", () => {
  const l = new Light({ ...spec });
  expect(l.glow).toBeCloseTo(0.5);
  l.enter(-1, 0, 200, 100);
  expect(l.front.x).toBeGreaterThan(200);
  let brightest = 0, frames = 0;
  while (l.step(1 / 60) && frames < 300) { frames++; brightest = Math.max(brightest, l.glow); expect(l.front.x).toBeLessThanOrEqual(l.tail.x + 8); if (frames === 8) expect(l.front.x).toBeLessThan(l.tail.x); }
  expect(brightest).toBeGreaterThan(0.7);
  expect(frames).toBeLessThan(110);
  expect([l.front.x, l.tail.y, l.glow]).toEqual([100, 50, 0.5]);
});
test("where it does not reach there is its deepest colour and no black, unless it is out", () => {
  const cells = new Uint32Array(50 * 25), corner = (rest: number) => { new Light({ ...spec, x: 190, rest }).paint(cells, 50, 25, 200, 100); return ladder("sky").indexOf(cells[0]!); };
  expect(corner(0.42)).toBeGreaterThan(45);
  expect(corner(0.42)).toBeLessThan(55);
  expect(corner(0)).toBe(0);
});
test("a frame that comes late does not throw it out", () => {
  const l = new Light({ ...spec });
  l.push(500, 0);
  l.step(0.4);
  expect(Math.abs(l.front.x - 100)).toBeLessThan(60);
});
test("the side on the frame is darker and the light falls off without a step", () => {
  const l = new Light({ ...spec, root: ["right"] }), cells = new Uint32Array(50 * 25);
  l.paint(cells, 50, 25, 200, 100);
  const free = new Uint32Array(50 * 25);
  new Light({ ...spec }).paint(free, 50, 25, 200, 100);
  const step = (all: Uint32Array, j: number) => ladder("sky").indexOf(all[j * 50 + 49]!);
  for (let j = 0; j < 25; j++) { expect(step(cells, j)).toBeLessThan(step(free, j) * 0.7); expect(step(cells, j)).toBeGreaterThan(20); }
  const row = Array.from({ length: 50 }, (_, i) => ladder("sky").indexOf(cells[12 * 50 + i]!));
  for (let i = 1; i < 50; i++) expect(Math.abs(row[i]! - row[i - 1]!)).toBeLessThan(30);
  expect(Math.max(...row)).toBeLessThanOrEqual(128);
});
