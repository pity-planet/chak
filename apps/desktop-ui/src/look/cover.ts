/** What the scenes take from a cover: the hue of the light and a coarse picture of it. Nothing leaves the page. */
import type { Hue } from "./light";

export type Rgb = [number, number, number];
export interface Look { /** Its main colours. */ colours: Rgb[]; hue: Hue; cells: (Rgb | null)[]; /** Squares to a side. */ side: number }
/** Into how many squares a side is cut. With the finest anybody knows the cover again. */
export const SIDES = { coarse: 16, medium: 32, fine: 56 } as const;
/** Two soft eyes for when there is no cover to draw. */
const EYES = ["................", "................", "................", "...##......##...", "..####....####..", "..####....####..", "..####....####..", "..####....####..", "...##......##...", "................", "................", "................", "................", "................", "................", "................"];
export const PLAIN: Look = { colours: [[190, 40, 84], [255, 122, 138], [250, 176, 120], [255, 214, 190]], hue: "rose", side: 16, cells: EYES.flatMap((r) => [...r].map((c): Rgb | null => (c === "#" ? [255, 86, 92] : null))) };
const far = (a: Rgb, b: Rgb) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** The four colours that make up most of the picture, vivid ones first, no two alike. */
export function pick(pixels: Rgb[]): Rgb[] {
  const bins = new Map<number, { n: number; sum: Rgb }>();
  for (const p of pixels) {
    const key = (p[0] >> 6) * 16 + (p[1] >> 6) * 4 + (p[2] >> 6);
    const b = bins.get(key) ?? { n: 0, sum: [0, 0, 0] };
    b.n++;
    p.forEach((v, i) => (b.sum[i] = (b.sum[i] ?? 0) + v));
    bins.set(key, b);
  }
  const ranked = [...bins.values()].map(({ n, sum }) => {
    const c = sum.map((v) => Math.round(v / n)) as Rgb;
    return { c, score: n * (0.35 + (Math.max(...c) - Math.min(...c)) / 255) };
  }).sort((a, b) => b.score - a.score);
  const out: Rgb[] = [];
  for (const { c } of ranked) if (out.length < 4 && out.every((o) => far(o, c) > 60)) out.push(c);
  // A cover of one colour still gets light and shade.
  if (!out.length) out.push([120, 120, 120]);
  const base = out[0] as Rgb;
  for (const k of [1.5, 0.55, 1.9]) if (out.length < 4) out.push(base.map((v) => Math.min(255, Math.round(v * k + (k > 1 ? 24 : 0)))) as Rgb);
  return out;
}

/** The hue of the light for a cover: its main colour, passing over greys. A cover without any colour gets silver. */
export function hueOf(colours: Rgb[]): Hue {
  const main = colours.find((c) => Math.max(...c) - Math.min(...c) >= 44);
  return main ? `#${main.map((v) => v.toString(16).padStart(2, "0")).join("")}` : "paper";
}

export async function look(src: string, side = 16): Promise<Look> {
  const img = new Image();
  img.src = src;
  await img.decode();
  const canvas = document.createElement("canvas");
  const c = canvas.getContext("2d", { willReadFrequently: true });
  if (!c) return PLAIN;
  // Halved until it is small enough, so that every square is the mean of all that lies in it and lines stay lines.
  let n = side;
  while (n * 2 <= Math.min(img.naturalWidth, img.naturalHeight)) n *= 2;
  canvas.width = canvas.height = n;
  c.imageSmoothingQuality = "high";
  c.drawImage(img, 0, 0, n, n);
  for (; n > side; n /= 2) c.drawImage(canvas, 0, 0, n, n, 0, 0, n / 2, n / 2);
  const d = c.getImageData(0, 0, side, side).data;
  const pixels = Array.from({ length: side * side }, (_, i): Rgb => [d[i * 4] ?? 0, d[i * 4 + 1] ?? 0, d[i * 4 + 2] ?? 0]);
  const colours = pick(pixels);
  return { colours, hue: hueOf(colours), cells: pixels, side };
}
