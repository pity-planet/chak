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
