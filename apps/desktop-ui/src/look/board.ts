/**
 * The figure of a song: its whole length in dots, filled with light as far as the song has come. Every dot has a life of
 * its own, so that one length turns into the next dot by dot, breathes with the sound and gives way under the pointer.
 * Nothing in here draws; `SongClock.svelte` does.
 */
import { grid, ROWS } from "./dots";

export interface Dot {
  /** Counted from the right, so that the seconds stay where they are when the minutes get another place. */
  col: number;
  row: number;
  /** How much of it is there, and where that goes. */
  now: number;
  to: number;
  speed: number;
  /** Seconds until it begins to change. */
  wait: number;
}
export class Board {
  dots: Dot[] = [];
  /** Columns of the figure that is written, and of the widest one still to be seen. */
  columns = 1;
  /** How far the light has come, as it is seen: it glides to another place instead of jumping. */
  front = 0;
  private text = "";

  /** Writes another figure. At once the first time and when nothing may move. */
  write(text: string, still = false) {
    if (text === this.text) return;
    const first = still || !this.text;
    this.text = text;
    const { on, columns } = grid(text);
    const wanted = new Set(on.map(([x, y]) => (columns - 1 - x) * ROWS + y));
    const have = new Map(this.dots.map((d) => [d.col * ROWS + d.row, d]));
    for (const key of wanted) {
      if (have.has(key)) continue;
      const d: Dot = { col: Math.floor(key / ROWS), row: key % ROWS, now: 0, to: 1, speed: 0, wait: 0 };
      have.set(key, d);
      this.dots.push(d);
    }
    this.columns = columns;
    for (const [key, d] of have) {
      const to = wanted.has(key) ? 1 : 0;
      // It runs through the figure from the left like a gust, the lower dots a little later.
      if (d.to !== to || d.now !== to) d.wait = first ? 0 : (columns - d.col) * 0.016 + d.row * 0.012;
      d.to = to;
      if (first) [d.now, d.speed, d.wait] = [to, 0, 0];
    }
    if (first) this.dots = this.dots.filter((d) => d.to);
  }
  /** Goes on by some seconds. Says whether anything still moves by itself. */
  step(seconds: number, share: number): boolean {
    let moves = false;
    // Steps that are too long would throw a spring off.
    const step = Math.min(seconds, 1 / 30);
    for (const d of this.dots) {
      if (d.wait > 0) { d.wait -= seconds; moves = true; continue; }
      if (d.now === d.to && !d.speed) continue;
      // A spring that goes a little over.
      d.speed += ((d.to - d.now) * 260 - d.speed * 19) * step;
      d.now += d.speed * step;
      if (Math.abs(d.to - d.now) < 0.004 && Math.abs(d.speed) < 0.05) [d.now, d.speed] = [d.to, 0];
      else moves = true;
    }
    if (this.dots.some((d) => !d.to && !d.now && d.wait <= 0)) this.dots = this.dots.filter((d) => d.to || d.now || d.wait > 0);
    const way = share - this.front;
    // While the song just goes on the light is where it is; after a jump it takes a moment.
    this.front = Math.abs(way) < 0.004 ? share : this.front + way * (1 - Math.exp(-9 * seconds));
    return moves || this.front !== share;
  }
}

/** How a dot is lit: how large it is, how bright, and how much it glows. `x` is its place from left to right in columns.
    `edge` is where the light has come to there, `loud` the sound under it, `beat` the beat, `near` how close the pointer
    is, from 0 to 1. */
export function shine(x: number, edge: number, loud: number, beat: number, near: number): { r: number; a: number; glow: number } {
  const filled = Math.min(1, Math.max(0, edge - x + 0.5));
  // The foremost dots are the hottest, and a beat runs back from them.
  const head = Math.exp(-((edge - x) ** 2) / 7) * (edge > 0 ? 1 : 0);
  return {
    r: 0.35 + filled * (0.035 + 0.075 * loud) + head * (0.03 + 0.06 * beat) + near * 0.09,
    a: 0.3 + 0.62 * filled + 0.08 * head + 0.16 * near * (1 - filled),
    glow: filled * (0.2 + 0.3 * loud + 0.2 * beat) + head * (0.5 + 0.3 * beat) + near * 0.25,
  };
}

/** A second is a small beat of its own while the last five run out. */
export function ending(left: number): number {
  if (!(left > 0 && left <= 5.2)) return 0;
  return Math.exp(-(1 - (left % 1)) * 5);
}
/** "1시간 12분", "42분"; nothing for less than a minute. */
export function span(seconds: number): string {
  const m = Math.floor(seconds / 60), h = Math.floor(m / 60);
  return h ? `${h}시간${m % 60 ? ` ${m % 60}분` : ""}` : m ? `${m}분` : "";
}
