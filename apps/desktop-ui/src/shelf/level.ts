/** How far the light behind a timer has risen, and in which hue. */
import type { TimerView } from "../lib/api";
import type { Name } from "../look/light";

/** The brightest the light gets behind figures: white must stay easy to read on it. */
export const PEAK = 0.56;
/** From 0 at the start to 1 at the end, `ran` seconds after the view was told. A stopwatch has no end and fills every minute. */
export function filled(v: TimerView | null, ran = 0): number {
  if (!v || v.phase === "idle" || v.phase === "complete") return 0;
  const p = v.plan;
  if (!p || p.kind === "stopwatch" || v.remaining === null) return ((v.elapsed + ran) % 60) / 60;
  const total = p.kind === "pomodoro" ? (v.resting ? p.restSeconds : p.workSeconds) : p.seconds;
  return total > 0 ? Math.min(1, Math.max(0, 1 - (v.remaining - ran) / total)) : 0;
}
export const hueOf = (v: TimerView | null): Name => (v?.resting || v?.plan?.kind === "break" ? "lime" : "ember");
/** What is left, in words that change once a minute. */
export function leftover(v: TimerView | null, ran = 0): string {
  if (!v || (v.phase !== "running" && v.phase !== "paused")) return "";
  const name = v.phase === "paused" ? "타이머 일시 정지" : hueOf(v) === "lime" ? "쉬는 시간" : "타이머";
  if (v.remaining === null) return `${name} ${Math.floor((v.elapsed + ran) / 60)}분 지남`;
  const left = Math.max(0, v.remaining - ran);
  return `${name} ${left < 60 ? "1분 미만" : `${Math.ceil(left / 60)}분`} 남음`;
}
