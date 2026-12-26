import { expect, test } from "vitest";
import { stretch } from "./alive";
const box = (left: number, top: number, w = 60, h = 28) => ({ left, top, right: left + w, bottom: top + h });

test("the mark begins where it was, covers both places and ends at home", () => {
  const [start, both, home] = stretch(box(10, 5), box(130, 5, 80));
  // Above, right, below, left: 120 to the left of the new place, and as wide as before.
  expect(start).toBe("0px 140px 0px -120px");
  expect(both).toBe("2.8px 0px 2.8px -120px");
  expect(home).toBe("0px");
});
test("down a list it gets narrower on the way", () => {
  expect(stretch(box(0, 0, 200, 32), box(0, 96, 200, 32))[1]).toBe("-96px 5px 0px 5px");
});
