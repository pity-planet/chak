/** The light in a drop, before the page that has its own can be seen in it. As `Lamp` in `light.rs`. */
import { Light, type Hue, type Side } from "./light";

export interface Aim { x: number; y: number; rx: number; ry: number; rest: number }
/** Points to a cell; the browser enlarges the cells smoothly. */
const CELL = 7;

export class DropLight {
  readonly canvas = document.createElement("canvas");
  private readonly pen = this.canvas.getContext("2d", { alpha: false });
  private readonly light: Light;
  private readonly image: ImageData;
  private readonly cells: Uint32Array;
  private to: Aim;
  constructor(readonly w: number, readonly h: number, hue: Hue, from: Aim, root: readonly Side[], full = 0.9) {
    this.light = new Light({ hue, ...from, full, root });
    this.to = from;
    [this.canvas.width, this.canvas.height] = [Math.max(6, Math.ceil(w / CELL)), Math.max(6, Math.ceil(h / CELL))];
    this.canvas.className = "glow";
    this.canvas.ariaHidden = "true";
    this.image = new ImageData(this.canvas.width, this.canvas.height);
    this.cells = new Uint32Array(this.image.data.buffer);
    this.draw();
  }
  aim(to: Aim) { this.to = to; Object.assign(this.light.spec, { x: to.x, y: to.y }); }
  /** One moment further. How far it reaches and how bright it rests follow the wish softly. */
  step(seconds: number) {
    const s = this.light.spec, soft = 1 - Math.exp(-seconds / 0.08), slow = 1 - Math.exp(-seconds / 0.12);
    s.rx += (this.to.rx - s.rx) * soft;
    s.ry += (this.to.ry - s.ry) * soft;
    s.rest += (this.to.rest - s.rest) * slow;
    // One that goes out does not flare up on its way.
    s.full = Math.max(s.rest, 0.9 * Math.min(1, s.rest / Math.max(0.05, this.to.rest)));
    this.light.step(seconds);
    this.draw();
  }
  private draw() {
    this.light.paint(this.cells, this.canvas.width, this.canvas.height, this.w, this.h);
    this.pen?.putImageData(this.image, 0, 0);
  }
}
/** The plain looks, paper and high contrast have no light. */
export const lit = () => { const d = document.documentElement.dataset; return (d["palette"] ?? "neutral") === "neutral" && d["contrast"] !== "high" && d["theme"] !== "light"; };

/** The light of a small shape at a side: made when it is first wanted, and out again in the edge. The hue is that of the
    panels, so that whatever comes out of the frame looks alike. */
export class EdgeLight {
  private lamp: DropLight | null = null;
  private until = 0;
  private last = 0;
  constructor(private readonly home: HTMLElement, private readonly w: number, private readonly h: number, private readonly side: Side) {}
  aim(to: Aim) {
    if (!lit()) { this.off(); return; }
    if (!this.lamp) { this.lamp = new DropLight(this.w, this.h, "sky", { ...to, rest: 0 }, [this.side]); this.home.prepend(this.lamp.canvas); }
    this.lamp.aim(to);
    this.last = performance.now();
    this.until = this.last + 900;
  }
  /** One frame further. Answers whether it still moves. */
  step(): boolean {
    const now = performance.now();
    if (!this.lamp || now > this.until) return false;
    this.lamp.step(Math.min(0.05, Math.max(0.001, (now - this.last) / 1000)));
    this.last = now;
    return true;
  }
  off() { this.lamp?.canvas.remove(); this.lamp = null; this.until = 0; }
}
