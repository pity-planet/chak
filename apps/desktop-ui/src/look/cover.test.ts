import { expect, it } from "vitest";
import { hueOf, pick, PLAIN } from "./cover";

it("takes the main colours of a cover and keeps them apart", () => {
  const red = Array.from({ length: 120 }, () => [210, 30, 40] as [number, number, number]);
  const blue = Array.from({ length: 90 }, () => [20, 40, 200] as [number, number, number]);
  const near = Array.from({ length: 80 }, () => [212, 36, 44] as [number, number, number]);
  const c = pick([...red, ...blue, ...near]);
  expect(c).toHaveLength(4);
  expect(c[0]?.[0]).toBeGreaterThan(200);
  expect(c[1]?.[2]).toBeGreaterThan(190);
  expect(pick(Array.from({ length: 9 }, () => [90, 90, 90] as [number, number, number])).length).toBe(4);
  expect(pick([])).toHaveLength(4);
});

it("gives the light the colour of the cover and never a grey one", () => {
  expect(hueOf([[128, 128, 128], [30, 60, 200], [220, 30, 30]])).toBe("#1e3cc8");
  expect(hueOf([[250, 250, 250], [12, 12, 14]])).toBe("paper");
  expect(PLAIN.cells).toHaveLength(PLAIN.side ** 2);
});
