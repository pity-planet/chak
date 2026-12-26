/** Carries a tile with the pointer. The others make room; the list itself changes only when it is let go. */
import { tick } from "../lib/tick";
import { still } from "../look/light.svelte";
import { landing, laid, room, without, type Spot } from "./order";

export interface Load {
  item: HTMLElement;
  list: HTMLElement;
  /** Everything in the list as it stands, and the place of the item in it: -1 when it comes from outside. */
  all: HTMLElement[];
  from: number;
  /** The places it may take. */
  first?: number;
  last?: number;
  /** How much the list is scaled. */
  zoom?: number;
  /** One row without room above or below: the item stays in it, and only the way up leads out. */
  flat?: boolean;
  drop: (to: number) => void;
  /** Let go outside. Without it the item cannot leave. */
  lose?: () => void;
  lift?: () => void;
  end?: () => void;
}
interface Now { item: HTMLElement; from: number; to: number; out: boolean; /** On its way to its place. */ home: boolean; x: number; y: number; room: Spot[] }

const PULL = 6, HOLD = 400, BEYOND = 14, SETTLE = 160;

export class Carry {
  now = $state.raw<Now | null>(null);
  private stop: (() => void) | null = null;

  /** The transform of what stands at place `i`. */
  at(i: number): string | undefined {
    const n = this.now;
    if (!n) return undefined;
    if (i === n.from) return this.own;
    const r = n.room[i];
    return r && `translate(${r.x}px, ${r.y}px)`;
  }
  /** The transform of the thing that is carried. */
  get own(): string | undefined {
    const n = this.now;
    return n ? `translate(${n.x}px, ${n.y}px) scale(${n.home ? 1 : n.out && n.from >= 0 ? 0.6 : 1.04})` : undefined;
  }
  free() { this.stop?.(); this.now = null; }

  press(e: PointerEvent, load: Load) {
    const target = e.target as Element;
    if (e.button !== 0 || this.stop || target.closest("input, [role=slider]")) return;
    const { item, list, all, from, zoom = 1, flat = false } = load;
    const off = new AbortController(), on = { signal: off.signal }, grip = target.closest<HTMLElement>("button") ?? item;
    const pull = { x: 0, y: 0 };
    let wait = 0, plan: ((x: number, y: number) => void) | null = null;
    const done = () => { clearTimeout(wait); off.abort(); this.stop = null; if (plan) load.end?.(); };
    this.stop = done;
    // Also outside the window, as long as the button is down.
    grip.setPointerCapture(e.pointerId);

    const lift = () => {
      clearTimeout(wait);
      // WebKit measures inside something scaled in its own points, Chromium in those of the window.
      const box = list.getBoundingClientRect(), k = box.width / list.offsetWidth || 1, style = getComputedStyle(list);
      const [left, top, right, gap] = [style.paddingLeft, style.paddingTop, style.paddingRight, style.columnGap].map((v) => Number.parseFloat(v) || 0) as [number, number, number, number];
      const widths = all.map((el) => el.getBoundingClientRect().width / k), mine = item.getBoundingClientRect();
      const own = mine.width / k, tall = mine.height / k + gap, wide = flat ? Infinity : box.width / k - left - right;
      const start = { x: (mine.left - box.left) / k - left, y: (mine.top - box.top) / k - top };
      const others = from < 0 ? widths : without(widths, from);
      const edge = { l: (box.left / k) * zoom, r: (box.right / k) * zoom, t: (box.top / k) * zoom, b: (box.bottom / k) * zoom };
      const leaves = !!load.lose || from < 0;
      plan = (x, y) => {
        const dx = (x - e.clientX) / zoom, dy = (y - e.clientY) / zoom;
        const out = leaves && (y < edge.t - BEYOND || (!flat && (y > edge.b + BEYOND || x < edge.l - BEYOND || x > edge.r + BEYOND)));
        const was = this.now;
        const to = out ? (was?.to ?? from) : landing(others, own, gap, wide, tall, { x: start.x + dx, y: flat ? 0 : start.y + dy }, load.first, load.last);
        const same = was && was.to === to && was.out === out;
        if (was && !same) tick();
        this.now = { item, from, to, out, home: false, x: dx, y: flat ? 0 : dy, room: same ? was.room : room(widths, from, out ? null : to, own, gap, wide, tall) };
      };
      goal = (to) => { const s = laid([...others.slice(0, to), own, ...others.slice(to)], gap, wide, tall)[to]!; return { x: s.x - start.x, y: flat ? 0 : s.y - start.y }; };
      load.lift?.();
      tick(true);
      plan(e.clientX + pull.x, e.clientY + pull.y);
    };
    let goal: (to: number) => Spot = () => ({ x: 0, y: 0 });
    /** Glides to where it will stand, and only then is the list another one: nothing jumps. */
    const settle = (n: Now, to: Spot, after: () => void) => {
      off.abort();
      const end = () => { after(); done(); this.now = null; };
      this.stop = () => { clearTimeout(wait); done(); };
      if (still()) return end();
      this.now = { ...n, home: true, x: to.x, y: to.y };
      wait = window.setTimeout(end, SETTLE);
    };
    const back = () => {
      const n = this.now;
      if (!n) return done();
      settle({ ...n, out: false, room: n.room.map(() => ({ x: 0, y: 0 })) }, { x: 0, y: 0 }, () => {});
    };

    wait = window.setTimeout(lift, HOLD);
    addEventListener("pointermove", (m) => {
      if (m.pointerId !== e.pointerId) return;
      // The release never came, as after a press the input method has held back.
      if (!m.buttons) return back();
      [pull.x, pull.y] = [m.clientX - e.clientX, m.clientY - e.clientY];
      if (plan) plan(m.clientX, m.clientY);
      else if (Math.hypot(pull.x, pull.y) > PULL) lift();
    }, on);
    addEventListener("pointerup", (u) => {
      if (u.pointerId !== e.pointerId) return;
      const n = this.now;
      if (!n) return done();
      // The press that lifted it is not a press on it.
      const swallow = (c: Event) => { c.preventDefault(); c.stopImmediatePropagation(); };
      addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => removeEventListener("click", swallow, { capture: true }), 50);
      if (n.out && from < 0) back();
      else if (n.out) { load.lose?.(); done(); this.now = null; }
      else settle(n, goal(n.to), () => { if (n.to !== from) load.drop(n.to); });
    }, on);
    addEventListener("pointercancel", back, on);
    addEventListener("keydown", (k) => { if (k.key === "Escape" && plan) { k.preventDefault(); k.stopImmediatePropagation(); back(); } }, { ...on, capture: true });
  }
}
