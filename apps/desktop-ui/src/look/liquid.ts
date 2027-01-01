/**
 * The panel on Windows: it comes out of the frame of the screen as a drop and goes back into it, as `panel.rs` does it on
 * the Mac. The window is clear and larger than the form. Everything in it is cut to the outline, which is drawn anew for
 * every frame while it moves and costs nothing at rest.
 */
import { subscribe, type Flow } from "../lib/api";
import { beside, css, Form, outline, seed, springs, swell, whole, type Measures, type Shape } from "./drop";
import { pageHue } from "./hues";
import { DropLight, lit, type Aim } from "./lamp";
import type { Hue } from "./light";

/** The light of a page, where the page itself has it (Ground). The dial and the slider bring their own at once. */
export function glowOf(page: string): { hue: Hue; x: number; y: number; rx: number; ry: number; rest: number } | null {
  switch (page) {
    // A card has its light on its own face.
    case "dial": case "slider": case "pip": return null;
    case "now": case "palette": case "shot": return { hue: "sky", x: 0.5, y: 0.14, rx: 0.72, ry: 0.7, rest: 0.42 };
    case "confirm": return { hue: "steel", x: 0.8, y: 0.9, rx: 1.25, ry: 0.9, rest: 0.42 };
    case "challenge": return { hue: "clay", x: 0.24, y: 0.2, rx: 1.25, ry: 0.9, rest: 0.42 };
    case "drop": return { hue: "teal", x: 0.24, y: 0.05, rx: 1.25, ry: 0.5, rest: 0.42 };
    default: return { hue: pageHue(page), x: 0.22, y: 0.03, rx: 1.25, ry: 0.5, rest: page === "today" ? 0.3 : 0.42 };
  }
}
const NOTHING = "inset(50%)";
const same = (a: Shape, b: Shape) => a.kind === b.kind && a.edge === b.edge && Math.abs(a.w - b.w) < 1 && Math.abs(a.h - b.h) < 1;

class Liquid {
  private readonly under = document.createElement("div");
  private shape: Shape | null = null;
  private form = new Form([0, 0, 0, 0, 0]);
  /** How far the page is beside its place. */
  private ride = new Form([0, 0]);
  private light: DropLight | null = null;
  private turn = -1;
  private frame = 0;
  private last = 0;
  constructor(private readonly page: HTMLElement) {
    this.under.className = "under";
    document.body.prepend(this.under);
    document.documentElement.dataset["liquid"] = "";
    this.cut(NOTHING);
    addEventListener("resize", () => this.rest());
  }
  private cut(to: string) { document.body.style.clipPath = to; }
  private draw(m: Measures) { if (this.shape) this.cut(css([outline(this.shape, m)])); }
  /** At rest a window that is resized keeps its form. */
  private rest() {
    if (!this.shape || this.frame) return;
    this.shape = { ...this.shape, w: innerWidth, h: innerHeight };
    this.form = new Form(whole(this.shape));
    this.draw(whole(this.shape));
  }
  private dark() { this.light?.canvas.remove(); this.light = null; }
  private shine(flow: Flow, opening: boolean) {
    const g = lit() ? glowOf(flow.page) : null, { kind, edge, w, h } = this.shape!;
    if (!g || (kind !== "sheet" && kind !== "hang")) { this.dark(); return; }
    const home: Aim = { x: w * g.x, y: h * g.y, rx: w * g.rx, ry: h * g.ry, rest: g.rest };
    const start = kind === "hang" ? { x: w / 2, y: -30 } : { x: edge === "left" ? -30 : w + 30, y: h / 2 };
    const at: Aim = { ...start, rx: 120, ry: 110, rest: 0.5 };
    if (!this.light) {
      this.light = new DropLight(w, h, g.hue, opening ? at : home, [kind === "hang" ? "top" : edge!]);
      this.under.append(this.light.canvas);
    }
    this.light.aim(opening ? home : at);
  }
  private fade(el: HTMLElement, from: number, to: number, ms: number, delay = 0, easing = "cubic-bezier(0.2, 0.78, 0.2, 1)") {
    el.getAnimations().forEach((a) => a.cancel());
    el.animate([{ opacity: from }, { opacity: to }], { duration: ms, delay, easing, fill: "both" });
  }
  play(flow: Flow) {
    if (flow.turn <= this.turn) return;
    this.turn = flow.turn;
    const t = performance.now() / 1000, opening = flow.way === "come", body = document.body;
    if (flow.way === "none") { this.stop(); this.shape = null; this.cut(NOTHING); return; }
    const next: Shape = { kind: flow.kind, edge: flow.edge, w: flow.w, h: flow.h, from: flow.from ?? null };
    // The Dock gets wider and narrower with what stands in it, around the same middle.
    if (next.kind === "dock" && this.shape?.kind === "dock" && Math.abs(next.w - this.shape.w) >= 1 && flow.way === "come") {
      this.form.slide((next.w - this.shape.w) / 2);
      this.shape = next;
    }
    const goes_on = !flow.fresh && !!this.shape && same(this.shape, next);
    this.under.dataset["page"] = flow.page;
    if (!goes_on) {
      this.dark();
      this.shape = next;
      this.form = new Form(opening ? seed(next) : whole(next));
      this.ride = new Form(opening ? beside(next) : [0, 0]);
    }
    if (flow.reduce || flow.whole) {
      this.stop();
      if (opening) {
        this.form = new Form(whole(next));
        this.draw(whole(next));
        body.getAnimations().forEach((a) => a.cancel());
        this.fade(this.page, flow.whole ? 1 : 0, 1, flow.whole ? 1 : 80);
      } else this.fade(body, 1, 0, 60, 0, "linear");
      return;
    }
    // Already there: nothing has to move because of being told so again.
    if (opening && goes_on && !this.form.moving(t) && !body.getAnimations().length) { this.rest(); return; }
    const shown = goes_on ? Number(getComputedStyle(this.page).opacity) : 0;
    this.form.go(opening ? whole(next) : seed(next), springs(next.kind, opening), t);
    this.ride.go(opening ? [0, 0] : beside(next), opening ? [[250, 29], [250, 29]] : [[520, 45], [520, 45]], t);
    if (opening) {
      if (goes_on) this.fade(body, Number(getComputedStyle(body).opacity), 1, 120); else body.getAnimations().forEach((a) => a.cancel());
      // First the drop, then what is written on it.
      this.fade(this.page, shown, 1, 240, goes_on ? 0 : 100);
      const small = swell(next);
      if (small && !goes_on) {
        this.page.style.transformOrigin = `${small[1]}px 100%`;
        this.page.animate([{ scale: small[0] }, { scale: 1 }], { duration: 420, easing: "cubic-bezier(0.2, 0.9, 0.25, 1)" });
      }
    } else {
      // The drop goes back empty, and is seen until it is nearly in the edge.
      this.fade(this.page, 1, 0, 100);
      this.fade(body, 1, 0, 260, 0, "cubic-bezier(0.9, 0, 1, 0.6)");
    }
    this.shine(flow, opening);
    this.tick(opening);
  }
  private stop() { cancelAnimationFrame(this.frame); this.frame = 0; this.dark(); this.page.style.translate = ""; }
  private tick(opening: boolean) {
    cancelAnimationFrame(this.frame);
    this.last = performance.now();
    const step = (now: number) => {
      const t = now / 1000, [x, y] = this.ride.now(t)[0] as [number, number];
      this.draw(this.form.now(t)[0]);
      this.page.style.translate = Math.hypot(x, y) > 0.1 ? `${x}px ${y}px` : "";
      this.light?.step(Math.min(0.05, Math.max(0.001, (now - this.last) / 1000)));
      this.last = now;
      if (this.form.moving(t)) { this.frame = requestAnimationFrame(step); return; }
      this.stop();
      if (opening) this.rest();
      else { this.shape = null; this.cut(NOTHING); document.body.getAnimations().forEach((a) => a.cancel()); }
    };
    step(this.last);
  }
}

/** Lets the window of this page flow, as the host tells it. Answers how to end that. */
export function liquid(first: () => Promise<Flow | null>, event: "slide.flow" | "shelf.flow" | "pip.flow"): () => void {
  const page = document.getElementById("app");
  if (!page) return () => {};
  const l = new Liquid(page);
  // The host waits for this question before it shows the window for the first time.
  const ask = () => void first().then((f) => { if (f) l.play(f); }, () => {});
  const stop = subscribe(({ type, payload }) => { if (type === event) l.play(payload as Flow); }, ask);
  void stop.then(ask);
  return () => void stop.then((f) => f());
}
