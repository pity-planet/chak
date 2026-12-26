import { expect, test } from "vitest";
import { sliceAt } from "./Ring.svelte";

test("the slice is the one in the direction of the pointer, however far away", () => {
  expect([[0, -100], [100, 0], [0, 100], [-100, 0], [-900, 5]].map(([x, y]) => sliceAt(x!, y!, 8, 40))).toEqual([0, 2, 4, 6, 6]);
  // Just left of the top still belongs to the first one.
  expect(sliceAt(-20, -100, 8, 40)).toBe(0);
  expect(sliceAt(10, 10, 8, 40)).toBe(-1);
  expect(sliceAt(100, 0, 0, 40)).toBe(-1);
});
