/** Nothing but the colours of the cover, spreading over the whole screen: a small picture that is enlarged softly. */
import type { Rgb } from "./cover";

/** Points across; the browser makes them smooth. */
export const ACROSS = 96;
/** Where each colour lies and how far it reaches, in parts of the screen, and how it wanders. */
const SPOTS = [
  { x: 0.36, y: 0.35, rx: 0.62, ry: 0.85, dx: 0.09, dy: 0.08, pace: 0.21 },
  { x: 0.8, y: 0.52, rx: 0.56, ry: 0.8, dx: -0.08, dy: 0.1, pace: 0.17 },
  { x: 0.57, y: 0.87, rx: 0.52, ry: 0.7, dx: 0.06, dy: -0.09, pace: 0.19 },
  { x: 0.5, y: 0.67, rx: 0.27, ry: 0.38, dx: -0.05, dy: -0.06, pace: 0.26 },
] as const;
const mix = (c: Rgb, to: number, part: number) => c.map((v) => Math.round(v + (to - v) * part)) as Rgb;
const ink = ([r, g, b]: Rgb, a: number) => `rgb(${r} ${g} ${b} / ${a})`;

/** The ground under the colours: nearly white, or the first colour in the dark. */
export const ground = (colours: readonly Rgb[], pale: boolean): Rgb => (pale ? [246, 245, 243] : mix(colours[0] ?? [40, 40, 40], 0, 0.62));

/** `level` lets the colours swell with the sound. */
export function wash(pen: CanvasRenderingContext2D, colours: readonly Rgb[], phase: number, level: ArrayLike<number>, pale: boolean) {
  const { width: w, height: h } = pen.canvas;
  pen.setTransform(1, 0, 0, 1, 0, 0);
  pen.fillStyle = ink(ground(colours, pale), 1);
  pen.fillRect(0, 0, w, h);
  SPOTS.forEach((s, i) => {
    const c = colours[(i + 1) % Math.max(1, colours.length)] ?? [128, 128, 128];
    const swell = 1 + 0.16 * (level[i] ?? 0), x = s.x + s.dx * Math.sin(phase * s.pace + i), y = s.y + s.dy * Math.cos(phase * s.pace * 0.8 + i * 1.7);
    pen.setTransform(s.rx * w * swell, 0, 0, s.ry * h * swell, x * w, y * h);
    const g = pen.createRadialGradient(0, 0, 0, 0, 0, 1), strong = pale ? 0.62 : 0.92, own = i === 3 ? mix(c, 255, pale ? 0.35 : 0.3) : c;
    g.addColorStop(0, ink(own, strong)); g.addColorStop(0.5, ink(own, strong * 0.55)); g.addColorStop(1, ink(own, 0));
    pen.fillStyle = g;
    pen.fillRect(-1, -1, 2, 2);
  });
}
