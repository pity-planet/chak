/** The same checks as in `flow.rs` and `drip.rs`, so that both systems have the same forms. */
import { describe, expect, it } from "vitest";
import { area, asDrop, body, corner, css, Form, neck, onto, outline, seed, swing, whole, type Piece, type Shape, type Side } from "./drop";

const SHAPES: Shape[] = [
  { kind: "sheet", edge: "left", w: 384, h: 700 }, { kind: "sheet", edge: "right", w: 384, h: 700 }, { kind: "hang", edge: null, w: 676, h: 570 },
  { kind: "card", edge: null, w: 420, h: 620 }, { kind: "card", edge: "right", w: 420, h: 620 }, { kind: "circle", edge: null, w: 260, h: 260 },
  { kind: "quarter", edge: "left", w: 164, h: 164 }, { kind: "quarter", edge: "right", w: 164, h: 164 }, { kind: "bulge", edge: "right", w: 52, h: 208 },
];
function box({ start, curves }: Piece) {
  const all = [start, ...curves.map((c) => c[2])], xs = all.map((p) => p[0]), ys = all.map((p) => p[1]);
  return { x0: Math.min(...xs), y0: Math.min(...ys), x1: Math.max(...xs), y1: Math.max(...ys) };
}

describe("panels", () => {
  it("grow from a drop into the whole form and never leave their window", () => {
    for (const s of SHAPES) {
      const a = seed(s), b = whole(s);
      let last = 0, steps = 0;
      for (let i = 0; i <= 20; i++) {
        const p = outline(s, a.map((v, j) => v + (b[j]! - v) * (i / 20))), r = box(p), size = (r.x1 - r.x0) * (r.y1 - r.y0);
        expect(r.x0 > -0.6 && r.y0 > -0.6 && r.x1 < s.w + 0.6 && r.y1 < s.h + 0.6, `${s.kind} ${i}`).toBe(true);
        expect(size, `${s.kind} shrinks at ${i}`).toBeGreaterThanOrEqual(last - 0.1);
        last = size;
        steps = p.curves.length;
      }
      expect(last, s.kind).toBeGreaterThan(s.w * s.h * 0.7);
      expect(steps).toBeGreaterThan(5);
    }
  });
  it("are nothing at all while they are still in the edge", () => {
    for (const kind of ["sheet", "hang", "bulge"] as const) {
      const s: Shape = { kind, edge: "right", w: 300, h: 500 };
      expect(Math.abs(area(outline(s, seed(s)))), kind).toBeLessThan(0.01);
    }
  });
});

describe("springs", () => {
  it("arrive and keep their speed", () => {
    const [x, v] = swing([300, 25], 0, 3, 40, 10);
    expect([x, v]).toEqual([3, 40]);
    const [a] = swing([300, 25], 0.1, 3, 40, 10), [b, w] = swing([300, 25], 0.1001, 3, 40, 10);
    expect(Math.abs((b - a) / 0.0001 - w)).toBeLessThan(0.5);
    expect(swing([300, 25], 1.2, 3, 40, 10)[0]).toBeCloseTo(10, 1);
  });
  it("turn around on the way without a jump", () => {
    const f = new Form([0]);
    f.go([100], [[250, 29]], 0);
    const [before, speed] = f.now(0.1);
    f.go([0], [[520, 45]], 0.1);
    const [after, then] = f.now(0.1);
    expect(after[0]).toBeCloseTo(before[0]!, 6);
    expect(then[0]).toBeCloseTo(speed[0]!, 6);
    expect(f.now(5)[0]).toEqual([0]);
  });
});

describe("drops", () => {
  const hung = (near: number) => neck([60, 140, near, near + 50, 1], 12, 100, 100, { at: 100 });
  it("hang on a neck that gets thinner, breaks and is taken in", () => {
    let last = Infinity;
    for (let i = 0; i <= 39; i++) {
      const [p, ...more] = hung(i * 2.5);
      expect([more.length, p!.curves.length]).toEqual([0, 3]);
      const [a, b, e] = p!.curves[0]!, s = p!.start;
      const waist = Math.min(...Array.from({ length: 41 }, (_, j) => { const t = j / 40, u = 1 - t; return 100 - (u ** 3 * s[0] + 3 * u * u * t * a[0] + 3 * u * t * t * b[0] + t ** 3 * e[0]); }));
      expect(waist).toBeLessThanOrEqual(last + 0.6);
      last = waist;
    }
    expect(last).toBeLessThan(6);
    expect([hung(104).length, hung(160).length]).toEqual([2, 0]);
    expect(neck([0, 30, -9, 0, 1], 9, 15, 20, { at: 0 })).toEqual([]);
  });
  it("become the same window from every side", () => {
    for (const [side, line] of [["left", 0], ["right", 400], ["top", 0], ["bottom", 300]] as [Side, number][]) {
      const r = box(body(onto(side, line), asDrop(side, line, [100, 20, 200, 60]), 12));
      expect([r.x0, r.y0, r.x1, r.y1].map(Math.round), side).toEqual([100, 20, 300, 80]);
    }
  });
  it("are round on the way and like the window at the end", () => {
    expect([corner([0, 100, 0, 60, 1], 10), corner([0, 100, 0, 60, 0], 10), corner([0, 12, 0, 60, 0], 10)]).toEqual([30, 10, 6]);
  });
  it("have no hole where the neck lies over them", () => {
    for (const side of ["left", "right", "top", "bottom"] as const) {
      const place = onto(side, side === "right" || side === "bottom" ? 300 : 0), d = [60, 140, 10, 60, 1];
      const text = css([body(place, d, 12), ...neck(d, 12, 100, 100, { at: 100 }).map((p) => ({ start: place(...p.start), curves: p.curves.map((c) => c.map((q) => place(...q)) as never) }))]);
      // Read back, both run the same way round.
      const ways = [...text.matchAll(/M([^Z]+)Z/g)].map((m) => { const v = m[1]!.split(/[C ]/).map(Number), ends = [[v[0]!, v[1]!], ...Array.from({ length: (v.length - 2) / 6 }, (_, i) => [v[6 + i * 6]!, v[7 + i * 6]!])]; return Math.sign(ends.reduce((sum, p, i) => { const q = ends[(i + 1) % ends.length]!; return sum + p[0]! * q[1]! - q[0]! * p[1]!; }, 0)); });
      expect(ways, side).toEqual([1, 1]);
    }
  });
});
