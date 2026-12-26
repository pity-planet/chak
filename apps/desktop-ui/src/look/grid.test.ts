import { expect, it } from "vitest";
import { step } from "./grid";

it("goes along the lines and up and down the columns", () => {
  expect(step(0, "ArrowRight", 2, 8)).toBe(1);
  expect(step(0, "ArrowDown", 2, 8)).toBe(2);
  expect(step(5, "ArrowUp", 2, 8)).toBe(3);
  expect(step(3, "Tab", 2, 8)).toBeNull();
});
it("comes in again at the other side", () => {
  expect(step(7, "ArrowRight", 2, 8)).toBe(0);
  expect(step(7, "ArrowDown", 2, 8)).toBe(1);
  expect(step(0, "ArrowUp", 2, 8)).toBe(6);
  expect(step(4, "Home", 2, 8)).toBe(0);
});
it("steps over the gap in a last line that is not full", () => {
  expect(step(1, "ArrowUp", 2, 7)).toBe(5);
  expect(step(5, "ArrowDown", 2, 7)).toBe(1);
});
