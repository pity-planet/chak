import { expect, it } from "vitest";
import { CommandError } from "../lib/api";
import { length, lit, month, reason } from "./song";

it("says how long a song is", () => {
  expect([214, 60, 9.9, 0, 3671].map(length)).toEqual(["3:34", "1:00", "0:09", "0:00", "1:01:11"]);
  expect([null, undefined, Number.NaN, -1].map(length)).toEqual(["-:--", "-:--", "-:--", "-:--"]);
});

it("lights the squares from below, and none beyond white", () => {
  const cells = Array.from({ length: 256 }, () => [200, 100, 50] as const);
  const out = new Uint8ClampedArray(1024), red = (x: number, y: number) => out[(y * 16 + x) * 4] ?? 0;
  lit(cells, 16, [1, 0, 0, 0, 0], 0, out);
  // The low tones stand at the left.
  expect(red(0, 15)).toBeGreaterThan(red(15, 14));
  expect(red(0, 15)).toBeLessThanOrEqual(200);
  const before = red(8, 8);
  lit(cells, 16, [1, 0, 0, 0, 1], 0, out);
  expect(red(8, 8)).toBeGreaterThan(before);
  lit([null], 16, [0, 0, 0, 0, 0], 0, out);
  expect(red(0, 0)).toBeLessThan(40);
});

it("keeps a finely cut cover close to its own colours", () => {
  const cells = Array.from({ length: 56 * 56 }, () => [200, 100, 50] as const), out = new Uint8ClampedArray(56 * 56 * 4);
  lit(cells, 56, [0, 0, 0, 0, 0], 0, out);
  expect(Math.min(...out.filter((_, i) => i % 4 === 0))).toBeGreaterThan(160);
});

it("lays a month out in weeks that begin on Sunday", () => {
  const december = month(2026, 11);
  expect(december.length % 7).toBe(0);
  expect(december.slice(0, 3)).toEqual([null, null, "2026-12-01"]);
  expect(december.filter(Boolean)).toHaveLength(31);
  expect(month(2028, 1).filter(Boolean).at(-1)).toBe("2028-02-29");
});

it("has a short reason for everything that fails", () => {
  expect(reason(new CommandError("PermissionDenied", ""))).toBe("설정에서 허용하세요");
  expect(reason(new Error())).toBe("다시 시도하세요");
});
