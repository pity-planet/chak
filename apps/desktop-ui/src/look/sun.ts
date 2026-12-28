/** Where the parts of a disk lie in the rings: the opened folder in the middle, what is in it around it, and so on out. */
import type { Part } from "../lib/api";
import type { Name } from "./light";

export interface Arc { part: Part; /** Parts of a turn. */ from: number; to: number; /** 0: the ring next to the middle. */ ring: number; hue: Name; /** The part of the first ring it belongs to. */ top: number; /** The folder it lies in. */ inside: number }
/** What is seen: which stretch of the circle fills the whole of it, and how many rings further out it starts. */
export interface View { from: number; to: number; ring: number }
export const WHOLE: View = { from: 0, to: 1, ring: 0 };
export const RINGS = 5, SIZE = 400;
const HUES: readonly Name[] = ["sky", "teal", "sun", "ember", "coral", "rose", "lilac", "violet", "ink"];
/** The inner edge of each ring; they get thinner the further out they lie. */
const EDGE = [62, 101, 132, 157, 178, 196];

export function arcs(part: Part, whole = part.size): Arc[] {
  const out: Arc[] = [];
  const add = (p: Part, from: number, ring: number, hue: Name | null, top: number) => {
    let at = from;
    p.parts.forEach((c, i) => {
      const to = at + c.size / Math.max(1, whole), own = hue ?? (c.id > 0 ? (HUES[i % HUES.length] ?? "sky") : "steel"), first = hue ? top : i;
      // Thinner than this nobody can see or press it.
      if (to - at > 0.0016) {
        out.push({ part: c, from: at, to, ring, hue: own, top: first, inside: p.id });
        if (ring + 1 < RINGS) add(c, at, ring + 1, own, first);
      }
      at = to;
    });
  };
  add(part, 0, 0, null, 0);
  return out;
}
const radius = (ring: number) => {
  const r = Math.min(RINGS, Math.max(-1, ring)), low = Math.floor(r);
  const edge = (i: number) => (i < 0 ? 0 : (EDGE[i] ?? 196));
  return edge(low) + (edge(low + 1) - edge(low)) * (r - low);
};
/** The outline of one part as it is seen now, or nothing when it lies outside. */
export function outline(a: View, v: View = WHOLE): string {
  const wide = v.to - v.from, c = SIZE / 2;
  const from = Math.min(1, Math.max(0, (a.from - v.from) / wide)), to = Math.min(1, Math.max(0, (a.to - v.from) / wide));
  const inner = radius(a.ring - v.ring), outer = radius(a.ring - v.ring + 1) - 1.4;
  if (to - from <= 0 || outer - inner < 0.5 || outer <= EDGE[0]! * 0.2) return "";
  const at = (turn: number, r: number) => { const w = turn * 2 * Math.PI; return `${(c + Math.sin(w) * r).toFixed(1)} ${(c - Math.cos(w) * r).toFixed(1)}`; };
  // A little apart from its neighbours, by the same distance inside and outside.
  const gap = (r: number) => (to - from > 0.9999 ? 0 : Math.min((to - from) * 0.3, 0.7 / (2 * Math.PI * Math.max(8, r))));
  if (to - from > 0.9999) return `M${at(0, outer)}A${outer} ${outer} 0 1 1 ${at(0.5, outer)}A${outer} ${outer} 0 1 1 ${at(0, outer)}ZM${at(0, inner)}A${inner} ${inner} 0 1 0 ${at(0.5, inner)}A${inner} ${inner} 0 1 0 ${at(0, inner)}Z`;
  const big = to - from > 0.5 ? 1 : 0, gi = gap(inner), go = gap(outer);
  return `M${at(from + gi, inner)}L${at(from + go, outer)}A${outer.toFixed(1)} ${outer.toFixed(1)} 0 ${big} 1 ${at(to - go, outer)}L${at(to - gi, inner)}A${inner.toFixed(1)} ${inner.toFixed(1)} 0 ${big} 0 ${at(from + gi, inner)}Z`;
}
/** Going into a part: the new picture starts where that part was. Going out: the folder left behind starts by filling it. */
export function into(old: Arc[], id: number): View | null {
  const a = old.find((x) => x.part.id === id);
  // Seen through its own stretch the new picture is squeezed into it.
  return a ? { from: -a.from / (a.to - a.from), to: (1 - a.from) / (a.to - a.from), ring: -a.ring - 1 } : null;
}
export function outOf(now: Arc[], id: number): View | null {
  const a = now.find((x) => x.part.id === id);
  return a ? { from: a.from, to: a.to, ring: a.ring + 1 } : null;
}
export function between(v: View, t: number): View {
  // Which stretch is seen changes evenly in what it shows, not in its numbers, or large ones would rush by.
  const s = 1 - t, scale = 1 / ((1 / (v.to - v.from)) * s + t), shift = (-v.from / (v.to - v.from)) * s;
  return { from: -shift * scale, to: (1 - shift) * scale + 0, ring: v.ring * s };
}
