/** Where in the song we are: told by the player, then counted here once a second while somebody can see it. */
import type { Track } from "../lib/api";

export function place(track: () => Track | null | undefined, seen: () => boolean): { readonly now: number | null; exact: () => number | null } {
  let now = $state<number | null>(null);
  /** What the player said last, and when. */
  let told = { from: 0, at: 0, end: 0, plays: false };
  const exact = () => Math.min(told.end, told.from + (told.plays ? (performance.now() - told.at) / 1000 : 0));
  $effect(() => {
    const t = track();
    if (t?.position == null) { now = null; return; }
    const from = t.position;
    told = { from, at: performance.now(), end: t.seconds ?? Infinity, plays: t.state === "playing" };
    const count = () => (now = exact());
    now = from;
    if (t.state !== "playing" || !seen()) return;
    const beat = setInterval(count, 1000);
    return () => clearInterval(beat);
  });
  return { get now() { return now; }, exact: () => (track()?.position == null ? null : exact()) };
}
