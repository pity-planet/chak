/**
 * The forms of the app as outlines, and how they come and go: drops that swell out of the frame of the screen, stay
 * joined to it by two hollows, or fall off it and become a window. The same measures and springs as in `blob.rs`,
 * `flow.rs` and `drip.rs` of `crates/platform-macos`, where they are explained; there the window server moves them, here
 * the page does. All lengths are points, counted from the upper left.
 */
import radius from "./corner.json";

export type P = readonly [number, number];
type Curve = readonly [P, P, P];
/** Where a piece of an outline begins, and its curves of two handles and an end each. */
export interface Piece { start: P; curves: Curve[] }
type Place = (along: number, away: number) => P;
type Step = { to: P; by?: readonly [P, P] };

/** A quarter of a circle as one curve. */
const ROUND = 0.5523;
/** The one curve of the app: every corner and every hollow has this radius. */
export const CORNER = radius;
/** How much further than a circle a corner of the Mac reaches along both sides. */
const SOFT = 0.528665;
/** Room beside a form for the whole curve of its hollow, beside a quarter and beside a bulge. */
export const END = 31, ROOM = 32, BULGE_ROOM = 10;
const HOLLOW = 15;
const clamp = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v));

/** Along the side before the corner, and along the one after it, in radii: as a circle, and as the Mac does it. */
const CIRCLE: readonly P[] = [[1, 0], [0.8697, 0], [0.7407, 0.0254], [0.6202, 0.0749], [0.3728, 0.1765], [0.1765, 0.3728], [0.0749, 0.6202], [0.0254, 0.7407], [0, 0.8697], [0, 1]];
const SYSTEM: readonly P[] = [[1 + SOFT, 0], [1.088493, 0], [0.868407, 0], [0.631494, 0.074911], [0.372824, 0.16906], [0.16906, 0.372824], [0.074911, 0.631494], [0, 0.868407], [0, 1.088493], [0, 1 + SOFT]];

/** Gives the quarters of circles the curve of the Mac, as far as the straight pieces beside them have room. */
function soften(steps: readonly Step[], ends: number): Step[] {
  const straight = (i: number) => {
    const s = steps[i], before = steps[i - 1];
    return s && before && !s.by ? Math.hypot(s.to[0] - before.to[0], s.to[1] - before.to[1]) / 2 : 0;
  };
  const out: Step[] = [];
  steps.forEach((s, i) => {
    if (!s.by || !i) { out.push({ ...s }); return; }
    const from = steps[i - 1]!.to, p = s.to, a = s.by[0];
    const r = Math.abs(p[0] - from[0]);
    if (r < 0.05 || Math.abs(p[1] - from[1]) < 0.05) { out.push({ to: p }); return; }
    const before = i === 1 ? ends : straight(i - 1), after = i + 1 === steps.length ? ends : straight(i + 1);
    const k = clamp(Math.min(before, after) / (SOFT * r), 0, 1);
    const tip: P = Math.abs(a[1] - from[1]) < 1e-9 ? [p[0], from[1]] : [from[0], p[1]];
    const at = (n: number): P => {
      const [x, y] = [0, 1].map((j) => CIRCLE[n]![j]! + (SYSTEM[n]![j]! - CIRCLE[n]![j]!) * k) as [number, number];
      return [tip[0] + (from[0] - tip[0]) * x + (p[0] - tip[0]) * y, tip[1] + (from[1] - tip[1]) * x + (p[1] - tip[1]) * y];
    };
    const last = out.at(-1)!;
    if (last.by) out.push({ to: at(0) }); else last.to = at(0);
    for (const n of [1, 4, 7]) out.push({ by: [at(n), at(n + 1)], to: at(n + 2) });
  });
  return out;
}
function trace(steps: readonly Step[], place: Place): Piece {
  const at = (p: P) => place(p[0], p[1]);
  let last = steps[0]!.to;
  const curves = steps.slice(1).map(({ to, by }): Curve => {
    const from = last, third = (k: number): P => at([from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k]);
    last = to;
    return by ? [at(by[0]), at(by[1]), at(to)] : [third(1 / 3), third(2 / 3), at(to)];
  });
  return { start: at(steps[0]!.to), curves };
}

/** What hangs on a side: from, to, how deep, and how much of a drop it still is, from 1 to 0. `room` is the length of the side. */
export function hung(from: number, end: number, depth: number, drop: number, room: number, place: Place, corner = CORNER): Piece {
  const to = Math.max(end, from + 1), w = Math.max(0, depth), d = clamp(drop, 0, 1);
  const most = Math.min(w, (to - from) / 2), beside = Math.max(0, Math.min(from, room - to));
  let r = Math.min(corner + Math.max(0, most - corner) * d, most);
  let f = Math.min(CORNER + clamp(0.9 * w - CORNER, 0, 70) * d, w, beside);
  const over = (r + f) / Math.max(0.01, w);
  if (over > 1) { r /= over; f /= over; }
  const k = 1 - ROUND;
  return trace(soften([
    { to: [from - f, 0] },
    { by: [[from - f * k, 0], [from, f * k]], to: [from, f] },
    { to: [from, w - r] },
    { by: [[from, w - r * k], [from + r * k, w]], to: [from + r, w] },
    { to: [to - r, w] },
    { by: [[to - r * k, w], [to, w - r * k]], to: [to, w - r] },
    { to: [to, f] },
    { by: [[to, f * k], [to + f * k, 0]], to: [to + f, 0] },
  ], beside - f), place);
}
/** A body along the edge and an arm out of it that joins it with the same hollows. */
export interface Body { from: number; to: number; depth: number; at: number; thick: number; reach: number }
/** The outline of a body and its arm as one line. The steps are the same for every body, so that one bends into the next. */
export function limb({ from, to, depth: w, at, thick, reach }: Body, place: Place): Piece {
  const e = Math.max(0, reach), f = Math.min(CORNER, w / 2), r = Math.min(CORNER, w - f, Math.max(0, to - from) / 2);
  const hollow = Math.min(CORNER, e * 0.5), br = Math.min(CORNER, e * 0.5, thick / 2);
  // An arm close to an end takes the end along: the corner and the hollow between them shrink with the room there is.
  const inside = 1 - Math.min(1, e / (2 * CORNER)), left = (room: number) => Math.max(inside, Math.min(1, Math.max(0, room) / Math.max(1e-6, r + hollow)));
  const k0 = left(at - thick / 2 - from), k1 = left(to - at - thick / 2), [r0, h0, r1, h1] = [r * k0, hollow * k0, r * k1, hollow * k1];
  const b0 = Math.max(at - thick / 2, from + r0 + h0), b1 = Math.min(at + thick / 2, to - r1 - h1), k = 1 - ROUND;
  return trace(soften([
    { to: [from - f, 0] },
    { by: [[from - f * k, 0], [from, f * k]], to: [from, f] }, { to: [from, w - r0] },
    { by: [[from, w - r0 * k], [from + r0 * k, w]], to: [from + r0, w] }, { to: [b0 - h0, w] },
    { by: [[b0 - h0 * k, w], [b0, w + h0 * k]], to: [b0, w + h0] }, { to: [b0, w + e - br] },
    { by: [[b0, w + e - br * k], [b0 + br * k, w + e]], to: [b0 + br, w + e] }, { to: [b1 - br, w + e] },
    { by: [[b1 - br * k, w + e], [b1, w + e - br * k]], to: [b1, w + e - br] }, { to: [b1, w + h1] },
    { by: [[b1, w + h1 * k], [b1 + h1 * k, w]], to: [b1 + h1, w] }, { to: [to - r1, w] },
    { by: [[to - r1 * k, w], [to, w - r1 * k]], to: [to, w - r1] }, { to: [to, f] },
    { by: [[to, f * k], [to + f * k, 0]], to: [to + f, 0] },
  ], END - CORNER), place);
}
/** A window that stands free, with the same corners. */
export function card(x0: number, y0: number, w: number, h: number, radius: number): Piece {
  const x1 = x0 + w, y1 = y0 + h, r = clamp(radius, 0, Math.max(0, Math.min(w, h) / 2)), k = 1 - ROUND, m = x0 + w / 2;
  return trace(soften([
    { to: [m, y0] }, { to: [x1 - r, y0] },
    { by: [[x1 - r * k, y0], [x1, y0 + r * k]], to: [x1, y0 + r] }, { to: [x1, y1 - r] },
    { by: [[x1, y1 - r * k], [x1 - r * k, y1]], to: [x1 - r, y1] }, { to: [x0 + r, y1] },
    { by: [[x0 + r * k, y1], [x0, y1 - r * k]], to: [x0, y1 - r] }, { to: [x0, y0 + r] },
    { by: [[x0, y0 + r * k], [x0 + r * k, y0]], to: [x0 + r, y0] }, { to: [m, y0] },
  ], 0), (x, y) => [x, y]);
}

// ---- springs

export type Spring = readonly [stiff: number, damp: number];
export type Measures = readonly number[];
/** Where a spring let go at `x` with speed `v` is after `t` seconds on its way to `to`, and how fast. */
export function swing([stiff, damp]: Spring, t: number, x: number, v: number, to: number): [number, number] {
  const own = Math.sqrt(stiff), z = Math.min(damp / (2 * own), 0.999);
  const wave = own * Math.sqrt(1 - z * z), y = x - to, fade = Math.exp(-z * own * t), s = Math.sin(wave * t), c = Math.cos(wave * t);
  return [to + fade * (y * c + ((v + z * own * y) / wave) * s), fade * (v * c - ((z * own * v + stiff * y) / wave) * s)];
}
/** Some measures and the way they take to the next. A change of mind on the way goes on with the speed they have. */
export class Form {
  private at: Measures;
  private move: { from: Measures; speed: Measures; since: number; springs: readonly Spring[]; seconds: number } | null = null;
  constructor(at: Measures) { this.at = at; }
  /** The measures at a time in seconds and how fast they change. */
  now(t: number): [Measures, Measures] {
    const m = this.move, gone = m ? Math.max(0, t - m.since) : 0;
    if (!m || gone >= m.seconds) return [this.at, this.at.map(() => 0)];
    const all = this.at.map((to, i) => swing(m.springs[i]!, gone, m.from[i]!, m.speed[i]!, to));
    return [all.map((a) => a[0]), all.map((a) => a[1])];
  }
  /** Sends them to `to`, from where they are. Answers how long it takes until nothing of it can be seen any more. */
  go(to: Measures, springs: readonly Spring[] | null, t: number): number {
    const [from, speed] = this.now(t);
    this.at = to;
    const seconds = springs ? Math.max(...springs.map(([stiff, damp]) => { const own = Math.sqrt(stiff); return 7 / (own * Math.min(damp / (2 * own), 0.999)); })) : 0;
    this.move = springs ? { from, speed, since: t, springs, seconds } : null;
    return seconds;
  }
  /** Moves the first two of them, the ends along the side, while everything goes on as it was. */
  slide(by: number) {
    const to = (m: Measures) => m.map((v, i) => (i < 2 ? v + by : v));
    this.at = to(this.at);
    if (this.move) this.move = { ...this.move, from: to(this.move.from) };
  }
  moving(t: number) { return !!this.move && t - this.move.since < this.move.seconds; }
}

// ---- panels: what hangs on the frame

export type Kind = "card" | "circle" | "quarter" | "bulge" | "sheet" | "hang" | "rise" | "dock";
export type Edge = "left" | "right";
/** `from`: where the tile is that a card rises out of, along the Dock. */
export interface Shape { kind: Kind; edge: Edge | null; w: number; h: number; from?: P | null }

/** The form at rest. A card and a circle: two corners and how round it is. A quarter: its radius and the hollows. What
    hangs: from, to, depth, and how much of a drop it still is. */
export function whole({ kind, w, h }: Shape): Measures {
  switch (kind) {
    case "card": return [0, 0, w, h, Math.min(CORNER, w / 2, h / 2)];
    case "circle": return [0, 0, w, h, Math.min(w, h) / 2];
    case "quarter": return [w - ROOM, HOLLOW, 0, 0, 0];
    case "bulge": return [END, h - END, w - BULGE_ROOM, 0, 0];
    case "sheet": return [END, h - END, w, 0, 0];
    case "hang": case "rise": case "dock": return [END, w - END, h, 0, 0];
  }
}
/** The drop it begins as, at the edge it comes from. */
export function seed({ kind, edge, w, h, from }: Shape): Measures {
  switch (kind) {
    case "quarter": return [2, 1, 0, 0, 0];
    case "bulge": return [h / 2 - 20, h / 2 + 20, 0, 1, 0];
    case "sheet": return [h / 2 - 34, h / 2 + 34, 0, 1, 0];
    case "hang": return [w / 2 - 46, w / 2 + 46, 0, 1, 0];
    case "dock": return [w / 2 - 70, w / 2 + 70, 0, 1, 0];
    case "rise": return from ? [from[0], from[1], 1, 1, 0] : [w * 0.35, w * 0.65, 1, 1, 0];
    case "circle": return [w * 0.4, h * 0.4, w * 0.6, h * 0.6, w * 0.1];
    case "card": {
      if (edge) return [edge === "left" ? 0 : w - 8, h / 2 - 46, edge === "left" ? 8 : w, h / 2 + 46, CORNER];
      const half = Math.min(90, w * 0.2), y = h * 0.14;
      return [w / 2 - half, y - 17, w / 2 + half, y + 17, 17];
    }
  }
}
/** The side in front is on a stiffer spring than the sides that only widen, and it stays a drop until it is nearly there. */
export function springs(kind: Kind, opening: boolean): readonly Spring[] {
  const ahead: Spring = [250, 29], after: Spring = [170, 25.5], lively: Spring = [290, 25], back: Spring = [520, 45], round: Spring = [112, 20.4];
  if (kind === "dock") return opening ? [[160, 24.5], [160, 24.5], [260, 27], [120, 21], [120, 21]] : Array<Spring>(5).fill([420, 40]);
  // Up first, then wide.
  if (kind === "rise") return opening ? [[210, 27], [210, 27], [240, 29], round, round] : Array<Spring>(5).fill([330, 34]);
  if (!opening) return [back, back, back, back, back];
  if (kind === "sheet" || kind === "hang") return [after, after, ahead, round, round];
  if (kind === "card") return [ahead, after, ahead, after, after];
  return kind === "circle" ? [ahead, ahead, ahead, ahead, ahead] : [lively, lively, lively, lively, lively];
}
/** How small the page begins on a drop that rises, and the point along the lower edge it grows from. */
export function swell({ kind, w, from }: Shape): [scale: number, x: number] | null {
  return kind === "dock" ? [0.86, w / 2] : kind === "rise" ? [0.55, from ? (from[0] + from[1]) / 2 : w / 2] : null;
}
/** How far beside its place the page begins: it rides on the drop, always behind its front. */
export function beside({ kind, edge, w, h }: Shape): P {
  if (kind === "sheet") return [edge === "left" ? -0.3 * w : 0.3 * w, 0];
  return kind === "hang" ? [0, -0.3 * h] : [0, 0];
}
function quarter(edge: Edge | null, w: number, m: Measures): Piece {
  const r = Math.max(0.5, m[0]!), f = Math.max(0, m[1]!);
  const at = (x: number, y: number): P => [edge === "left" ? x : w - x, y];
  // Where the hollow leaves the edge, and where it runs into the disc.
  const far = Math.sqrt((r + f) ** 2 - f * f), tx = (r * f) / (r + f), ty = (r * far) / (r + f);
  const points: P[] = [[0, 0], [0, far]], turn = Math.asin(clamp(far / (r + f), -1, 1)), steps = 10;
  for (let i = 1; i <= steps; i++) { const a = Math.PI + (turn * i) / steps; points.push([f + f * Math.cos(a), far + f * Math.sin(a)]); }
  const from = Math.atan2(ty, tx), to = Math.atan2(tx, ty);
  for (let i = 1; i <= 32; i++) { const a = from + ((to - from) * i) / 32; points.push([r * Math.cos(a), r * Math.sin(a)]); }
  for (let i = steps - 1; i >= 0; i--) { const a = Math.PI + (turn * i) / steps; points.push([far + f * Math.sin(a), f + f * Math.cos(a)]); }
  return trace(points.map((to) => ({ to })), at);
}
/** The outline for some measures. */
export function outline(s: Shape, m: Measures): Piece {
  const { kind, edge, w, h } = s;
  switch (kind) {
    case "card": case "circle": {
      const x = Math.max(0, m[0]!), y = Math.max(0, m[1]!);
      return card(x, y, Math.max(0.5, Math.min(w, m[2]!) - x), Math.max(0.5, Math.min(h, m[3]!) - y), m[4]!);
    }
    case "quarter": return quarter(edge, w, m);
    case "hang": return hung(m[0]!, m[1]!, m[2]!, m[3]!, w, (along, away) => [along, away]);
    case "rise": case "dock": return hung(m[0]!, m[1]!, m[2]!, m[3]!, w, (along, away) => [along, h - away]);
    default: return hung(m[0]!, m[1]!, m[2]!, m[3]!, h, (along, away) => [edge === "left" ? away : w - away, along]);
  }
}

// ---- drops that fall off the frame

export type Side = "left" | "right" | "top" | "bottom";
/** From and to along the side, the near and the far end away from it, and how round it is: 0 as the window, 1 as can be. */
export type Drop = Measures;
export const GATHER: readonly Spring[] = [[260, 27], [260, 27], [190, 24], [260, 25], [260, 27]];
export const GO: readonly Spring[] = [[185, 26], [185, 26], [142, 22.4], [230, 28.5], [128, 21.8]];
export const BACK: readonly Spring[] = [[330, 35], [330, 35], [400, 38], [300, 34], [420, 40]];
export const HOME: readonly Spring[] = [[420, 40], [420, 40], [420, 40], [420, 40], [420, 40]];
/** Seconds until the gathered drop goes, until it covers a window, and until one that comes back is taken in. */
export const TURN = 0.13, COVER = 0.07, TAKEN = 0.21;
export const hidden = (at: number): Drop => [at - 24, at + 24, -20, 1, 1];
export const gathered = (at: number, gap: number): Drop => [at - 27, at + 27, Math.min(4, gap - 2), Math.min(54, 34 + gap * 0.5), 1];
/** The corner of a drop in points. */
export function corner(d: Drop, radius: number): number {
  const most = Math.max(0, Math.min(d[1]! - d[0]!, d[3]! - d[2]!) / 2), least = Math.min(radius, most);
  return least + (most - least) * clamp(d[4]!, 0, 1);
}
const smooth = (v: number) => { const x = clamp(v, 0, 1); return x * x * (3 - 2 * x); };
/** What joins the drop to the side, as (along, away): two hollows while it hangs there, a neck that gets thinner as it
    leaves. At `snap` it breaks, and both ends are drawn back. `root.at` is where it stands on the side. */
export function neck(d: Drop, radius: number, at: number, snap: number, root: { at: number }): Piece[] {
  const [a0, a1, near, far] = d as [number, number, number, number, number];
  const middle = (a0 + a1) / 2, half = Math.max(0, (a1 - a0) / 2);
  if (far <= 0.5 || half < 1) return [];
  const r = Math.max(0.01, corner(d, radius)), flat = half - r, k = Math.max(0, (near - 2) / snap);
  if (k >= 1) {
    const over = k - 1, both: Piece[] = [];
    const tip = (x: number, wide: number, foot: number, top: number) => both.push({ start: [x - wide, foot], curves: [
      [[x - wide * 0.45, foot], [x - wide * 0.42, top], [x, top]], [[x + wide * 0.42, top], [x + wide * 0.45, foot], [x + wide, foot]]] });
    const rest = 10 * (1 - over * 2.2);
    if (rest > 0.2) tip(root.at, 21, 0, rest);
    const own = 9 * (1 - over * 2.6);
    if (own > 0.2) {
      const wide = Math.min(15, half * 0.7), sag = Math.min(r, Math.max(0, wide - flat));
      tip(middle, wide, near + r - Math.sqrt(r * r - sag * sag) + 0.3, near - own);
    }
    return both;
  }
  const gone = 1 - (1 - k) ** 3, mix = (a: number, b: number) => a + (b - a) * gone;
  const hold = mix(flat + (r * Math.PI) / 2, Math.min(11, half * 0.6));
  const turn = clamp((hold - flat) / r, 0, Math.PI / 2), sin = Math.sin(turn), cos = Math.cos(turn);
  const b = hold <= flat ? hold : flat + r * sin;
  const y = Math.max(near + r * (1 - cos), Math.min(15, far * 0.55) * (1 - gone));
  const foot = mix(half + 16, 13), waist = b * (1 - k) ** 0.85;
  // Both handles together decide how thin it is in the middle.
  const reach = Math.max(6, (4 * (foot + b) - 8 * waist) / 3);
  let h1 = reach / (1 + cos);
  if (sin > 1e-3) h1 = clamp(h1, y * 0.35 * sin, Math.max((y * 0.8) / sin, y * 0.35));
  const h0 = Math.max(4, reach - h1 * cos), on = middle + (at - middle) * 0.25 * smooth(k * 2);
  root.at = on;
  const p: P = [middle - b, y], q: P = [middle + b, y], line = (n: number): P => [p[0] + (q[0] - p[0]) * n, y];
  return [{ start: [on - foot, 0], curves: [
    [[on - foot + h0, 0], [p[0] + h1 * cos, y - h1 * sin], p], [line(1 / 3), line(2 / 3), q],
    [[q[0] - h1 * cos, y - h1 * sin], [on + foot - h0, 0], [on + foot, 0]]] }];
}
/** Turns (along, away) into points of a window; `line` is where the side of the screen is in it. */
export function onto(side: Side, line: number): Place {
  switch (side) {
    case "top": return (along, away) => [along, line + away];
    case "bottom": return (along, away) => [along, line - away];
    case "left": return (along, away) => [line + away, along];
    case "right": return (along, away) => [line - away, along];
  }
}
/** A window as a drop at rest. */
export function asDrop(side: Side, line: number, [x, y, w, h]: readonly [number, number, number, number]): Drop {
  switch (side) {
    case "top": return [x, x + w, y - line, y + h - line, 0];
    case "bottom": return [x, x + w, line - y - h, line - y, 0];
    case "left": return [y, y + h, x - line, x + w - line, 0];
    case "right": return [y, y + h, line - x - w, line - x, 0];
  }
}
export function body(place: Place, d: Drop, radius: number): Piece {
  const p = place(d[0]!, d[2]!), q = place(Math.max(d[1]!, d[0]! + 1), Math.max(d[3]!, d[2]! + 1));
  return card(Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]), corner(d, radius));
}
export const placed = (place: Place, { start, curves }: Piece): Piece => ({ start: place(...start), curves: curves.map((c) => c.map((p) => place(...p)) as unknown as Curve) });

// ---- as text

/** Which way round it runs. Where two pieces lie over each other they have to run the same way, or there is a hole. */
export function area({ start, curves }: Piece): number {
  let sum = 0, last = start;
  for (const p of [...curves.map((c) => c[2]), start]) { sum += last[0] * p[1] - p[0] * last[1]; last = p; }
  return sum / 2;
}
function turned({ start, curves }: Piece): Piece {
  const from = (i: number) => (i ? curves[i - 1]![2] : start);
  return { start: curves.at(-1)![2], curves: curves.map((c, i): Curve => [c[1], c[0], from(i)]).reverse() };
}
const n = (v: number) => (Math.round(v * 100) / 100).toString();
/** All pieces as one path of CSS. */
export function css(pieces: readonly Piece[]): string {
  const all = pieces.map((p) => (area(p) < 0 ? turned(p) : p));
  return `path("${all.map(({ start, curves }) => `M${n(start[0])} ${n(start[1])}${curves.map((c) => `C${c.map((p) => `${n(p[0])} ${n(p[1])}`).join(" ")}`).join("")}Z`).join("")}")`;
}
