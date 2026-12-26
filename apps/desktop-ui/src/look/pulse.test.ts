import { expect, it } from "vitest";
import { Pulse } from "./pulse";

const go = (p: Pulse, seconds: number, levels?: number[]) => { for (let i = 0; i < seconds * 30; i++) { if (levels) p.hear(levels); p.step(1 / 30); } };

it("rises with the sound at once and falls slowly after it", () => {
  const p = new Pulse();
  go(p, 1, [0, 0, 0, 0, 0]);
  p.hear([1, 0, 0, 0, 1]);
  for (let i = 0; i < 3; i++) p.step(1 / 30);
  expect(p.level[0]).toBeGreaterThan(0.75);
  p.hear([0, 0, 0, 0, 0]);
  for (let i = 0; i < 3; i++) p.step(1 / 30);
  expect(p.level[0]).toBeGreaterThan(0.4);
  go(p, 1.2, [0, 0, 0, 0, 0]);
  expect(p.level[0]).toBeLessThan(0.02);
});

it("moves by itself when nothing is heard, without a beat and without a jump", () => {
  const p = new Pulse();
  go(p, 5);
  const seen: number[] = [];
  let before = p.level[0] ?? 0, phase = p.phase;
  for (let i = 0; i < 600; i++) {
    p.step(1 / 30);
    const now = p.level[0] ?? 0;
    expect(Math.abs(now - before)).toBeLessThan(0.03);
    expect(p.phase).toBeGreaterThan(phase);
    [before, phase] = [now, p.phase];
    seen.push(now);
  }
  expect(Math.max(...seen) - Math.min(...seen)).toBeGreaterThan(0.1);
  expect(p.level[4]).toBe(0);
});

it("keeps to the range whatever arrives", () => {
  const p = new Pulse();
  go(p, 2, [9, -4, 0.5]);
  expect([...p.level].every((v) => v >= 0 && v <= 1)).toBe(true);
});
