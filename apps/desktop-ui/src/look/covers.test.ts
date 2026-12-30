import { expect, test } from "vitest";
import { orderedCovers } from "./covers";

test("a delayed cover does not move the preceding play to the front", () => {
  expect(orderedCovers(null, ["B", "A"])).toEqual([null, "B", "A"]);
  expect(orderedCovers("A", ["B", "A"])).toEqual(["A", "B", "A"]);
  expect(orderedCovers("A", ["A"])).toEqual(["A", "A"]);
});
