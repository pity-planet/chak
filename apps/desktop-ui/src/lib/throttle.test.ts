import { expect, it } from "vitest";
import { latest, turn } from "./throttle";

it("drops values in between but always sends the last one", async () => {
  const sent: number[] = [];
  const push = latest<number>(async (v) => void sent.push(v), 20);
  for (let i = 1; i <= 50; i++) push(i);
  await new Promise((r) => setTimeout(r, 80));
  expect(sent[0]).toBe(1);
  expect(sent.at(-1)).toBe(50);
  expect(sent.length).toBeLessThan(5);
});

it("turns the short way across the top", () => {
  expect(turn(350, 10)).toBe(20);
  expect(turn(10, 350)).toBe(-20);
  expect(turn(90, 90)).toBe(0);
});
