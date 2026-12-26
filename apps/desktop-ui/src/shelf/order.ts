/** Where things stand in the Dock, and where one that is dragged comes to stand. */
import type { ShelfItem } from "../lib/api";
import type { Tile } from "./tiles";

export interface Spot { x: number; y: number }

/** Places of things in rows, as the page lays them out itself. */
export function laid(widths: readonly number[], gap: number, wide: number, tall: number): Spot[] {
  let x = 0, y = 0;
  return widths.map((w) => {
    if (x > 0 && x + w > wide + 0.5) { x = 0; y += tall; }
    const at = { x, y };
    x += w + gap;
    return at;
  });
}
const put = <T>(list: readonly T[], at: number, one: T) => [...list.slice(0, at), one, ...list.slice(at)];
export const without = <T>(list: readonly T[], at: number) => list.filter((_, i) => i !== at);
export const moved = <T>(list: readonly T[], from: number, to: number): T[] => (from in list ? put(without(list, from), to, list[from]!) : [...list]);

/** The place among `others` where one of the width `own` would stand nearest to `at`. */
export function landing(others: readonly number[], own: number, gap: number, wide: number, tall: number, at: Spot, first = 0, last = others.length): number {
  let best = first, least = Infinity;
  for (let to = first; to <= last; to++) {
    const s = laid(put(others, to, own), gap, wide, tall)[to]!, far = Math.hypot(s.x - at.x, s.y - at.y);
    if (far < least) [best, least] = [to, far];
  }
  return best;
}
/** How far each thing gives way: to one that comes in among the others, or to nothing when it has left. */
export function room(widths: readonly number[], from: number, to: number | null, own: number, gap: number, wide: number, tall: number): Spot[] {
  const others = from < 0 ? [...widths] : without(widths, from);
  const old = laid(widths, gap, wide, tall), next = laid(to === null ? others : put(others, to, own), gap, wide, tall);
  return widths.map((_, i) => {
    if (i === from) return { x: 0, y: 0 };
    const j = from >= 0 && i > from ? i - 1 : i, n = next[to !== null && j >= to ? j + 1 : j]!, o = old[i]!;
    return { x: n.x - o.x, y: n.y - o.y };
  });
}

/** Moves a tile that is seen. Between the seen ones may be others that have nothing to show now; they stay in the list. */
export function movedAmong(all: readonly string[], seen: readonly number[], from: number, to: number): string[] {
  const own = seen[from], rest = without(seen, from), before = rest[to - 1], after = rest[to];
  if (own === undefined || (before === undefined && after === undefined)) return [...all];
  const at = before !== undefined ? before + 1 : after!;
  return moved(all, own, at > own ? at - 1 : at);
}
export interface Seat { t: Tile; /** Its place in the whole list. */ at: number }

// ---- what the system Dock holds, in the user's own order
/** The name of an entry in that order. Windows, lines and the trash have none: they keep their place. */
export const keyOf = (i: ShelfItem) => (i.kind === "app" || i.kind === "place" ? `${i.kind}:${i.appId ?? i.name}` : null);
export interface Placed { it: ShelfItem; /** Its place in the system Dock, which is how it is asked for. */ at: number }
/** Between two lines the known ones come first, in the user's order, then new ones, then what has a fixed place. */
export function ordered(items: readonly ShelfItem[], order: readonly string[]): Placed[] {
  const rank = new Map(order.map((k, i) => [k, i]));
  const of = ({ it }: Placed) => { const k = keyOf(it); return k === null ? order.length + 1 : (rank.get(k) ?? order.length); };
  const out: Placed[] = [];
  let part: Placed[] = [];
  const close = () => { out.push(...part.sort((a, b) => of(a) - of(b) || a.at - b.at)); part = []; };
  items.forEach((it, at) => { if (it.kind === "line") { close(); out.push({ it, at }); } else part.push({ it, at }); });
  close();
  return out;
}
/** How far an entry can go: up to the next line or fixed thing. */
export function reach(list: readonly Placed[], at: number): [number, number] {
  let first = at, last = at;
  const free = (i: number) => { const p = list[i]; return !!p && keyOf(p.it) !== null; };
  while (free(first - 1)) first--;
  while (free(last + 1)) last++;
  return [first, last];
}
/** The order to keep. An app that is not there now keeps its place behind the one it followed. */
export function remembered(before: readonly string[], now: readonly string[]): string[] {
  const out = [...new Set(now)];
  before.forEach((k, i) => { if (!out.includes(k)) out.splice(i ? out.indexOf(before[i - 1]!) + 1 : 0, 0, k); });
  return out.slice(0, 200);
}
