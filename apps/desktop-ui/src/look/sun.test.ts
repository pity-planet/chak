import { expect, it } from "vitest";
import type { Part } from "../lib/api";
import { arcs, between, into, outline, outOf, RINGS, WHOLE } from "./sun";

let id = 1;
const part = (size: number, parts: Part[] = []): Part => ({ id: id++, name: `${id}`, size, files: 1, kind: "folder", denied: false, parts });
const deep = (n: number): Part => (n ? part(10, [deep(n - 1)]) : part(10));
const disk = part(100, [part(50, [part(30), part(20)]), part(40), { ...part(10), id: 0 }]);

it("gives everything its share of the turn, inside what it belongs to", () => {
  const all = arcs(disk);
  expect(all.filter((a) => a.ring === 0).map((a) => [a.from, a.to])).toEqual([[0, 0.5], [0.5, 0.9], [0.9, 1]]);
  const inner = all.filter((a) => a.ring === 1);
  expect(inner.map((a) => a.top)).toEqual([0, 0]);
  expect(inner[1]!.to).toBeCloseTo(0.5);
  expect(new Set(inner.map((a) => a.hue)).size).toBe(1);
  expect(all.find((a) => a.part.id === 0)!.hue).toBe("steel");
  expect(Math.max(...arcs(deep(9)).map((a) => a.ring))).toBe(RINGS - 1);
});
it("draws whole circles, slices and nothing for what is not seen", () => {
  expect(outline({ from: 0, to: 1, ring: 0 })).toMatch(/^M.*ZM.*Z$/);
  expect(outline({ from: 0.2, to: 0.4, ring: 1 })).not.toContain("NaN");
  expect(outline({ from: 0.6, to: 0.8, ring: 0 }, { from: 0, to: 0.5, ring: 0 })).toBe("");
});
it("moves from where the part was to the whole circle", () => {
  const old = arcs(disk), first = old[0]!.part, start = into(old, first.id)!;
  // The new picture as a whole lies exactly on the slice it came from.
  const seen = (x: number) => (x - start.from) / (start.to - start.from);
  expect(seen(0)).toBeCloseTo(0); expect(seen(1)).toBeCloseTo(0.5);
  expect(start.ring).toBe(-1);
  const end = between(start, 1);
  expect([end.from, end.to, end.ring].map((n) => Math.abs(n))).toEqual([WHOLE.from, WHOLE.to, WHOLE.ring]);
  const begin = between(start, 0);
  expect(begin.from).toBeCloseTo(start.from); expect(begin.to).toBeCloseTo(start.to);
  expect(outOf(old, first.id)).toEqual({ from: 0, to: 0.5, ring: 1 });
  expect(into(old, 999)).toBeNull();
});
