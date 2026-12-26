/** Puts the light of the app (light.ts) behind the words of an element, and moves all the lights of a window. */
import type { Attachment } from "svelte/attachments";
import { css, Light, type Hue, type Side } from "./light";

export interface Wish {
  hue: Hue;
  /** Where it rests, as parts of the element: 0, 0 is the upper left. */
  x?: number;
  y?: number;
  /** How far it reaches, as parts of the width and the height. */
  rx?: number;
  ry?: number;
  /** How bright it is at rest, on the ladder. */
  rest?: number;
  full?: number;
  root?: readonly Side[];
}
/** Quiet hues rest lower, so that silver does not look like fog. */
const REST: Partial<Record<Hue, number>> = { paper: 0.36, black: 0.27, steel: 0.38, clay: 0.4 };
/** Points to a cell. The window server enlarges the cells smoothly, and a light has no detail that could be lost. */
const CELL = 7, MOST = 8000;

const lamps = new Set<Lamp>();
const of = new WeakMap<Element, Lamp>();
let frame = 0, last = 0;
const root = () => document.documentElement.dataset;
export const still = () => root()["motion"] === "reduced" || matchMedia("(prefers-reduced-motion: reduce)").matches;
/** The plain looks and high contrast have no light. */
const lit = () => (root()["palette"] ?? "neutral") === "neutral" && root()["contrast"] !== "high";

class Lamp {
  readonly canvas = document.createElement("canvas");
  readonly pen = this.canvas.getContext("2d", { alpha: false });
  readonly light = new Light({ hue: "sky", x: 0, y: 0, rx: 1, ry: 1, rest: 0.5, full: 0.96, root: [] });
  wish: Wish = { hue: "sky" };
  /** What it was last asked for, with its size. */
  private told = "";
  width = 0;
  height = 0;
  /** Waits for its turn when a movement runs over many cards. */
  wait = 0;
  next: [number, number] | null = null;
  image: ImageData | null = null;
  cells = new Uint32Array(0);
  readonly size = new ResizeObserver(() => this.measure());

  readonly ground: boolean;

  constructor(readonly node: HTMLElement) {
    this.ground = node.classList.contains("ground");
    this.canvas.className = "glow";
    this.canvas.ariaHidden = "true";
    node.prepend(this.canvas);
    this.size.observe(node);
    lamps.add(this);
    of.set(node, this);
    this.measure();
  }
  free() {
    this.size.disconnect();
    this.canvas.remove();
    lamps.delete(this);
    of.delete(this.node);
  }
  measure() {
    const w = this.node.clientWidth, h = this.node.clientHeight;
    if (!w || !h || (w === this.width && h === this.height)) return;
    const first = !this.width;
    [this.width, this.height] = [w, h];
    const cell = Math.max(CELL, Math.sqrt((w * h) / MOST));
    const columns = Math.max(6, Math.ceil(w / cell)), rows = Math.max(6, Math.ceil(h / cell));
    if (columns !== this.canvas.width || rows !== this.canvas.height || !this.image) {
      [this.canvas.width, this.canvas.height] = [columns, rows];
      this.image = new ImageData(columns, rows);
      this.cells = new Uint32Array(this.image.data.buffer);
    }
    this.aim(this.wish, first);
  }
  /** A new place, hue or strength. The light goes there; the first time it is there already. */
  aim(wanted: Wish, at_once = false) {
    const wish = this.ground && placed ? { ...wanted, ...placed } : wanted;
    const { hue, x = 0.7, y = 0.24, rx = 1.02, ry = 0.96, rest = REST[hue] ?? 0.43, full = 0.98, root = [] } = wish;
    if (this.wish.hue !== hue || !this.node.dataset["light"]) {
      this.node.dataset["light"] = hue;
      // The light of a window gives its colours to everything that stands in the window.
      const { style } = this.ground ? document.documentElement : this.node;
      for (const [name, t] of [["--l1", 0.16], ["--l2", 0.3], ["--l3", 0.46], ["--l4", 0.66], ["--l5", 0.93]] as const) style.setProperty(name, css(hue, t));
    }
    this.wish = wanted;
    const spec = JSON.stringify([hue, x, y, rx, ry, rest, full, root, this.width, this.height]);
    // Told the same again, as with every second of a clock, there is nothing to draw.
    if (spec === this.told && !at_once) return;
    this.told = spec;
    this.light.spec = { hue, x: x * this.width, y: y * this.height, rx: Math.max(1, rx * this.width), ry: Math.max(1, ry * this.height), rest, full, root };
    if (at_once || still()) this.light.settle();
    if (this.width && !document.hidden) { this.draw(); wake(); }
  }
  draw() {
    if (!this.image || !this.pen || !lit()) return;
    this.light.paint(this.cells, this.canvas.width, this.canvas.height, this.width, this.height);
    this.pen.putImageData(this.image, 0, 0);
  }
  /** Whether anything of it is on the screen. */
  seen() {
    if (!this.width) return false;
    const b = this.node.getBoundingClientRect();
    return b.bottom > 0 && b.right > 0 && b.top < innerHeight && b.left < innerWidth;
  }
}

/** Set by a page that has something for the light of the window to stand on, such as a timer. */
let placed: Partial<Wish> | null = null;
export function place(at: Partial<Wish> | null) {
  placed = at;
  for (const l of lamps) if (l.ground) l.aim(l.wish);
}

function tick(now: number) {
  frame = 0;
  const seconds = Math.min(0.05, Math.max(0.001, (now - last) / 1000));
  last = now;
  let moving = false;
  for (const l of lamps) {
    if (l.next) {
      l.wait -= seconds;
      moving = true;
      if (l.wait > 0) continue;
      l.light.enter(l.next[0], l.next[1], l.width, l.height);
      l.next = null;
    }
    if (l.light.step(seconds)) { moving = true; l.draw(); }
    else if (l.canvas.dataset["moving"]) l.draw();
    if (l.light.length > 0.5) l.canvas.dataset["moving"] = "1"; else delete l.canvas.dataset["moving"];
  }
  if (moving && !document.hidden) frame = requestAnimationFrame(tick);
  else if (document.hidden) for (const l of lamps) { l.light.settle(); l.draw(); }
}
function wake() { if (!frame && !document.hidden) { last = performance.now() - 16; frame = requestAnimationFrame(tick); } }

/** Gives an element its light: `{@attach light("steel")}`, or a function when place and strength follow a value. */
export function light(wish: Hue | Wish | (() => Hue | Wish)): Attachment<HTMLElement> {
  return (node) => {
    const lamp = new Lamp(node);
    let first = true;
    $effect(() => {
      const w = typeof wish === "function" ? wish() : wish;
      lamp.aim(typeof w === "string" ? { hue: w } : w, first);
      first = false;
    });
    return () => lamp.free();
  };
}

/** Lets the light run through everything that can be seen, towards (x, y). What lies further along the way is later. */
export function flow(x: number, y: number) {
  if (still() || document.hidden || !lit()) return;
  const seen = [...lamps].filter((l) => l.seen()).map((lamp) => { const b = lamp.node.getBoundingClientRect(); return { lamp, along: (b.left + b.width / 2) * x + (b.top + b.height / 2) * y }; });
  const first = Math.min(...seen.map((s) => s.along));
  for (const { lamp, along } of seen) {
    lamp.wait = lamp.ground ? 0 : 0.03 + Math.min(0.24, (along - first) * 0.0005);
    lamp.next = [x, y];
  }
  wake();
}
/** Pushes the light an element stands in, or that of the whole window, in points a second. */
export function push(el: Element | null, x: number, y: number) {
  if (still() || !lit()) return;
  let lamp: Lamp | undefined;
  for (let e = el; e && !lamp; e = e.parentElement) lamp = of.get(e);
  lamp ??= [...lamps].find((l) => l.ground);
  if (!lamp || lamp.next) return;
  // Many small shoves, as from a wheel, must not add up to a blow.
  const { front } = lamp.light, most = 1500, before = Math.hypot(front.vx, front.vy), k = Math.max(0.1, 1 - before / most);
  lamp.light.push(x * k, y * k);
  wake();
}

/** Where an element stands, as parts of the window. For a light that stays with what is chosen. */
export function placeOf(el: Element | null | undefined): { x: number; y: number } | null {
  const b = el?.getBoundingClientRect();
  return b?.width ? { x: (b.left + b.width / 2) / innerWidth, y: (b.top + b.height / 2) / innerHeight } : null;
}

/** Which way a panel comes in from the edge it hangs on: -1 from the right, 1 from the left. */
let side = -1;
export const entry = () => side;
export const setEntry = (edge: "left" | "right") => void (side = edge === "left" ? 1 : -1);

if (typeof document !== "undefined") {
  // Another look of the whole window: every light is drawn anew, or not at all.
  new MutationObserver(() => { for (const l of lamps) l.draw(); }).observe(document.documentElement, { attributeFilter: ["data-theme", "data-palette", "data-contrast", "data-motion"] });
  document.addEventListener("visibilitychange", () => { if (document.hidden) return; for (const l of lamps) { l.light.settle(); l.draw(); } wake(); });
}
