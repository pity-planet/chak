/** Small things every place that shows a song needs. */
import { CommandError } from "../lib/api";

/** Minutes and seconds; hours only where there are any. */
export function length(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "-:--";
  const t = Math.floor(seconds), two = (n: number) => String(n).padStart(2, "0");
  return t >= 3600 ? `${Math.floor(t / 3600)}:${two(Math.floor(t / 60) % 60)}:${two(t % 60)}` : `${Math.floor(t / 60)}:${two(t % 60)}`;
}

type Rgb = readonly [number, number, number];
/** The colours of the squares as they are lit right now: from below as high as the sound under them goes, all of them on a
    beat. Finely cut it is a picture to be known again, so its colours are left nearly as they are. Squares without a
    colour stay dark glass. `level` is low to high and the beat. */
export function lit(cells: readonly (Rgb | null)[], side: number, level: ArrayLike<number>, phase: number, out: Uint8ClampedArray) {
  const fine = side > 20, base = fine ? 0.86 : 0.6, more = fine ? 0.14 : 0.4, hit = fine ? 0.12 : 0.22;
  for (let i = 0; i < side * side; i++) {
    const x = i % side, y = Math.floor(i / side), c = cells[i];
    const part = (x / (side - 1)) * 3, low = Math.min(2, Math.floor(part));
    const loud = level[low]! + (level[low + 1]! - level[low]!) * (part - low) + 0.07 * Math.sin(phase * 0.9 + x * 0.7);
    const under = Math.min(1, Math.max(0, (loud - (side - 1 - y) / side) / 0.3 + 0.5));
    const far = Math.hypot(x - (side - 1) / 2, y - (side - 1) / 2) / side;
    const gain = c ? base + more * under + hit * level[4]! * (1 - far) : 0.07 + 0.09 * under;
    for (let k = 0; k < 3; k++) out[i * 4 + k] = c ? c[k]! * gain : 255 * gain;
    out[i * 4 + 3] = 255;
  }
}

/** Why music did not do what was asked, in as few words as a tile has room for. */
export function reason(e: unknown): string {
  const code = e instanceof CommandError ? e.code : "";
  return { PermissionDenied: "설정에서 허용하세요", Timeout: "응답이 없습니다", NotFound: "재생할 곡이 없습니다", Unsupported: "사용할 수 없습니다" }[code] ?? "다시 시도하세요";
}

/** A month as rows of a calendar that begins on Sunday; the days of its neighbours are null. */
export function month(year: number, m: number): (string | null)[] {
  const two = (n: number) => String(n).padStart(2, "0"), before = new Date(year, m, 1).getDay(), days = new Date(year, m + 1, 0).getDate();
  const cells = [...Array<null>(before).fill(null), ...Array.from({ length: days }, (_, i) => `${year}-${two(m + 1)}-${two(i + 1)}`)];
  return [...cells, ...Array<null>((7 - (cells.length % 7)) % 7).fill(null)];
}
