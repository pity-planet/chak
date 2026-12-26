import type { DialJob } from "../lib/api";
import type { Name } from "./light";
import type { Pic } from "./Pix.svelte";

/** What the dial can hold: name, picture and light. */
export const JOBS: Record<DialJob, readonly [string, Pic, Name]> = {
  volume: ["음량", "volume", "sky"],
  brightness: ["밝기", "brightness", "sun"],
  timer: ["타이머", "timer", "ember"],
  tracks: ["곡 넘기기", "music", "rose"],
  desktops: ["데스크톱", "windows", "ink"],
};
export const ALL = Object.keys(JOBS) as DialJob[];

/** Degrees between two steps of what has no value in between. */
export const STEP = 45;
/** Turned by some degrees: whether that makes a step, forward or back, and what is left over. One at a time, however hard
    it was turned. */
export function stepped(was: number, by: number): [number, number] {
  const now = was + by;
  return Math.abs(now) < STEP ? [0, now] : [Math.sign(now), 0];
}
