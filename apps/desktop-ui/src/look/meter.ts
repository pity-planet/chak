/** The measures of the usage shape at the edge of the screen, as `meter.rs` on the Mac has them. Lengths along the edge and
    away from it, in points of a stage of 300 x 520. */
import { CORNER, END, limb, type Body, type Piece } from "./drop";

export const SIZE = [300, 520] as const, MIDDLE = SIZE[1] / 2, DEPTH = 58, ROW = 82, RING = 18, REACH = 218, SHEET = [272, 408] as const;

export const dotBody = (at: number): Body => ({ from: at - CORNER, to: at + CORNER, depth: CORNER / 2, at, thick: 24, reach: 0 });
/** The column beside a dot, moved as far as it needs to stay on the stage with what hangs below it. */
export function column(n: number, dot: number): [number, number] {
  const length = Math.max(1, n) * ROW + 12, from = Math.max(END, Math.min(dot - length / 2, SIZE[1] - length - 54));
  return [from, from + length];
}
export const center = (n: number, i: number, dot: number) => column(n, dot)[0] + 13 + RING + i * ROW;
export function ringsBody(n: number, i: number | null, was: number, dot: number): Body {
  const [from, to] = column(n, dot);
  return i === null
    ? { from, to, depth: DEPTH, at: Math.min(to - 30, Math.max(from + 30, was)), thick: 24, reach: 0 }
    : { from, to, depth: DEPTH, at: from + 6 + ROW * (i + 0.5), thick: ROW + 12, reach: REACH };
}
export const sheetBody = (): Body => ({ from: MIDDLE - SHEET[1] / 2 - 10, to: MIDDLE + SHEET[1] / 2 - 10, depth: SHEET[0], at: MIDDLE, thick: 24, reach: 0 });
export const list = (b: Body): number[] => [b.from, b.to, b.depth, b.at, b.thick, b.reach];
export const body = ([from = 0, to = 0, depth = 0, at = 0, thick = 0, reach = 0]: readonly number[]): Body => ({ from, to: Math.max(from, to), depth: Math.max(0, depth), at, thick: Math.max(0, thick), reach: Math.max(0, reach) });
/** The outline of a body at a side of the stage. */
export const shape = (b: Body, left: boolean): Piece => limb(b, (along, away) => [left ? away : SIZE[0] - away, along]);
/** Whether a point lies on the body or its arm, with a margin around them. */
export function covers(b: Body, along: number, away: number, m: number): boolean {
  const within = (v: number, from: number, to: number) => v >= from - m && v <= to + m;
  return (b.reach > 0 && within(along, b.at - b.thick / 2, b.at + b.thick / 2) && within(away, 0, b.depth + b.reach)) || (within(along, b.from, b.to) && within(away, 0, b.depth));
}
