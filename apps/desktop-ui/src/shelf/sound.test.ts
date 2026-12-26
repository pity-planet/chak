import { expect, it } from "vitest";
import { make, SOUNDS } from "./sound";

const loud = (a: Float32Array) => Math.sqrt(a.reduce((n, v) => n + v * v, 0) / a.length);

it("makes loops that are audible, never clip and close without a jump", () => {
  for (const [kind] of SOUNDS) {
    const a = make(kind, 8000, 3);
    expect(a.length).toBe(24000);
    expect(Math.max(...a.map(Math.abs))).toBeLessThanOrEqual(0.7001);
    expect(loud(a), kind).toBeGreaterThan(0.01);
    // The step from the last sample to the first is no larger than steps inside the loop get.
    const steps = Array.from({ length: 4000 }, (_, i) => Math.abs((a[i + 9000] ?? 0) - (a[i + 8999] ?? 0)));
    expect(Math.abs((a[0] ?? 0) - (a[a.length - 1] ?? 0)), kind).toBeLessThanOrEqual(Math.max(...steps) * 1.5 + 0.02);
  }
});
it("differs from sound to sound", () => {
  // Zero crossings tell a deep sound from a bright one.
  const cross = (k: "rain" | "brown") => { const a = make(k, 8000, 2); let n = 0; for (let i = 1; i < a.length; i++) if ((a[i] ?? 0) * (a[i - 1] ?? 0) < 0) n++; return n; };
  expect(cross("rain")).toBeGreaterThan(cross("brown") * 3);
});
