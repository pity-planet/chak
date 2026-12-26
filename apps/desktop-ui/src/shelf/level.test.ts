import { expect, it } from "vitest";
import type { TimerPlan, TimerView } from "../lib/api";
import { colour } from "../look/light";
import { filled, hueOf, leftover, PEAK } from "./level";

const view = (plan: TimerPlan, elapsed: number, remaining: number | null, more: Partial<TimerView> = {}): TimerView => ({ plan, phase: "running", elapsed, remaining, resting: false, round: 1, revision: 1, ...more });

it("rises from empty to full, each part of a round by itself", () => {
  const ten = { kind: "countdown", seconds: 600 } as const, rounds = { kind: "pomodoro", workSeconds: 1500, restSeconds: 300, rounds: 4 } as const;
  expect([filled(view(ten, 0, 600)), filled(view(ten, 150, 450), 150), filled(view(ten, 599, 1), 9)]).toEqual([0, 0.5, 1]);
  expect(filled(view(rounds, 1575, 225, { resting: true }))).toBe(0.25);
  expect(filled(view({ kind: "stopwatch" }, 75, null), 15)).toBe(0.5);
  expect([filled(null), filled(view(ten, 0, 600, { phase: "idle" })), filled(view(ten, 600, 0, { phase: "complete" }))]).toEqual([0, 0, 0]);
});
it("is green for a break, also at its end, when nobody rests any more", () => {
  expect(hueOf(view({ kind: "break", seconds: 300 }, 300, 0, { phase: "complete" }))).toBe("lime");
  expect(hueOf(view({ kind: "countdown", seconds: 300 }, 0, 300))).toBe("ember");
});
it("says what is left in minutes", () => {
  const plan = { kind: "countdown", seconds: 600 } as const;
  expect(leftover(view(plan, 0, 600), 61)).toBe("타이머 9분 남음");
  expect(leftover(view(plan, 560, 40))).toBe("타이머 1분 미만 남음");
  expect(leftover(view(plan, 0, 600, { phase: "paused" }))).toBe("타이머 일시 정지 10분 남음");
  expect(leftover(view(plan, 600, 0, { phase: "complete" }))).toBe("");
});
it("never gets so bright that white figures are hard to read", () => {
  for (const hue of ["ember", "lime"] as const) {
    const [r, g, b] = colour(hue, PEAK).map((v) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; }) as [number, number, number];
    expect(1.05 / (0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05), hue).toBeGreaterThan(4.5);
  }
});
