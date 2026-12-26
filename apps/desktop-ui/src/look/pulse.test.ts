import { expect, it, vi } from "vitest";
import { Pulse, QUICK, run, SLOW, SOUND } from "./pulse";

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

it("wakes up only as often as there is something to draw", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  // Outside of a browser there is neither a window nor a screen, which here has sixty pictures a second.
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("requestAnimationFrame", (f: (now: number) => void) => setTimeout(() => f(performance.now()), 1000 / 60 - (performance.now() % (1000 / 60))));
  vi.stubGlobal("cancelAnimationFrame", (id: ReturnType<typeof setTimeout>) => clearTimeout(id));
  try {
    let one = 0, two = 0, seconds = 0;
    const p = new Pulse(), stops = [run((s) => { one++; seconds += s; p.step(s); }, p.rate), run(() => two++)];
    vi.advanceTimersByTime(3000);
    [one, two] = [0, 0]; seconds = 0;
    vi.advanceTimersByTime(4000);
    expect(one / 4).toBeCloseTo(SLOW, -1);
    expect(one / 4).toBeLessThan(SLOW + 1.1);
    expect(two / 4).toBeGreaterThan(QUICK - 4);
    expect(two / 4).toBeLessThan(QUICK + 1);
    expect(seconds).toBeCloseTo(4, 0);
    // With sound it is quick again.
    one = 0;
    for (let i = 0; i < 40; i++) { p.hear([1, 1, 1, 1, 1]); vi.advanceTimersByTime(100); }
    expect(one / 4).toBeGreaterThan(SOUND - 3);
    expect(one / 4).toBeLessThan(SOUND + 1.1);
    for (const stop of stops) stop();
    [one, two] = [0, 0];
    vi.advanceTimersByTime(1000);
    expect([one, two]).toEqual([0, 0]);
  } finally { vi.useRealTimers(); vi.unstubAllGlobals(); }
});
