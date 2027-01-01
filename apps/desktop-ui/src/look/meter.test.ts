import { describe, expect, it } from "vitest";
import { css, END } from "./drop";
import { body, center, column, covers, dotBody, list, ringsBody, shape, sheetBody, SIZE } from "./meter";

describe("the usage shape", () => {
  it("joins both edges with a hollow and rounds each free corner", () => {
    for (const left of [true, false]) {
      const { start, curves } = shape(dotBody(260), left);
      const edge = left ? 0 : SIZE[0];
      expect(start[0]).toBe(edge);
      expect(curves.at(-1)?.[2][0]).toBe(edge);
      expect(curves[0]?.[0][0]).toBe(edge);
      expect(curves.at(-1)?.[1][0]).toBe(edge);
      for (const i of [0, 2, curves.length - 3, curves.length - 1]) {
        const [a, b, end] = curves[i]!;
        expect(a).not.toEqual(b);
        expect(b).not.toEqual(end);
      }
    }
  });
  it("stays on its stage with what hangs below it, wherever the dot is", () => {
    for (const dot of [37, 120, 260, 480]) for (const n of [1, 2, 3, 4]) {
      const [from, to] = column(n, dot);
      expect(from).toBeGreaterThanOrEqual(END);
      expect(to + 48).toBeLessThanOrEqual(SIZE[1]);
      for (let i = 0; i < n; i++) expect(center(n, i, dot)).toBeLessThan(to);
    }
  });
  it("is one closed line on either side, with and without an arm", () => {
    for (const b of [dotBody(260), ringsBody(2, null, 260, 260), ringsBody(2, 0, 260, 260), ringsBody(2, 1, 260, 260), sheetBody()]) for (const left of [true, false]) {
      const path = css([shape(b, left)]);
      expect(path).not.toMatch(/NaN|Infinity/);
      expect(path.match(/Z/g)).toHaveLength(1);
      const xs = [...path.matchAll(/-?\d+(?:\.\d+)? -?\d+(?:\.\d+)?/g)].map((m) => m[0].split(" ").map(Number));
      for (const [x, y] of xs) { expect(x).toBeGreaterThanOrEqual(-0.1); expect(x).toBeLessThanOrEqual(SIZE[0] + 0.1); expect(y).toBeGreaterThanOrEqual(-0.1); expect(y).toBeLessThanOrEqual(SIZE[1] + 0.1); }
    }
  });
  it("knows what the pointer is on", () => {
    const b = ringsBody(2, 0, 260, 260);
    expect(covers(b, b.at, 200, 0)).toBe(true);
    expect(covers(b, b.to - 5, 200, 0)).toBe(false);
    expect(covers(b, b.to - 5, 30, 0)).toBe(true);
    expect(body(list(b))).toEqual(b);
  });
});
