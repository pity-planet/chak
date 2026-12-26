/**
 * What every control of the app does in the same way, whatever page it is on:
 *
 * - The mark of what is chosen does not jump. It stretches over to the new place and draws itself together there.
 * - A switch, a slider and a list that is scrolled push the light they stand in, in the direction they move.
 * - A list that is scrolled shows beside it how far one is, for as long as it moves.
 *
 * It looks at the same attributes a screen reader reads, so no page has to do anything for it.
 */
import { push, still } from "./light.svelte";

const CHOSEN = ["aria-checked", "aria-current", "aria-selected"];
const on = (v: string | null) => v !== null && v !== "false";
interface Box { left: number; top: number; right: number; bottom: number }

/** Edges of the mark, as distances from the new place: at the old one, over both, home. */
export function stretch(from: Box, to: Box): string[] {
  const inset = (b: Box) => [b.top - to.top, to.right - b.right, to.bottom - b.bottom, b.left - to.left].map((v) => `${Math.round(v * 10) / 10}px`).join(" ");
  const across = Math.abs(from.left - to.left) > Math.abs(from.top - to.top);
  const both: Box = { left: Math.min(from.left, to.left), top: Math.min(from.top, to.top), right: Math.max(from.right, to.right), bottom: Math.max(from.bottom, to.bottom) };
  // Drawn out it gets thinner, as a drop does.
  const thin = across ? Math.min(3, (to.bottom - to.top) * 0.1) : Math.min(5, (to.right - to.left) * 0.04);
  if (across) { both.top += thin; both.bottom -= thin; } else { both.left += thin; both.right -= thin; }
  return [inset(from), inset(both), "0px"];
}

function move(from: Element, to: Element) {
  const a = from.getBoundingClientRect(), b = to.getBoundingClientRect();
  if (!a.width || !b.width) return;
  const dx = b.left + b.width / 2 - a.left - a.width / 2, dy = b.top + b.height / 2 - a.top - a.height / 2, far = Math.hypot(dx, dy);
  if (far < 1) return;
  const quick = to.getAttribute("role") === "option";
  // Far apart, for example after a search, a long stripe over everything in between would only be in the way.
  if (far < 420) {
    const [start, both, home] = stretch(a, b);
    to.animate([{ inset: start, easing: "cubic-bezier(0.3, 0, 0.5, 1)" }, { inset: both, offset: 0.4, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" }, { inset: home }] as unknown as Keyframe[], { duration: quick ? 190 : 300, pseudoElement: "::before" });
  }
  const speed = Math.min(1100, 260 + far * 3.4);
  push(to, (dx / far) * speed, (dy / far) * speed);
}

/** Seconds of rest before a tip comes. */
const REST = 650;
/** The words that belong to a line: hidden in it for the screen reader, shown to whoever rests on it. */
function tips(body: HTMLElement) {
  const tip = document.createElement("div");
  tip.className = "tip"; tip.ariaHidden = "true";
  body.append(tip);
  let over: Element | null = null, timer = 0;
  /** A title is borrowed while the pointer rests on it: the sign of the system would come on top of ours. */
  let lent: [HTMLElement, string] | null = null;
  const give = () => { if (lent && !lent[0].title) lent[0].title = lent[1]; lent = null; };
  const words = (l: Element) => (lent?.[0] === l ? lent[1] : (l as HTMLElement).title || l.querySelector(".why")?.textContent?.trim() || "");
  const hide = () => { clearTimeout(timer); over = null; tip.classList.remove("on"); };
  const show = (line: Element, x: number, y: number) => {
    const text = words(line);
    if (!text || !line.isConnected) return;
    tip.textContent = text;
    const { width: w, height: h } = tip.getBoundingClientRect();
    tip.style.left = `${Math.min(innerWidth - w - 12, Math.max(12, x - w / 2))}px`;
    tip.style.top = `${y + 20 + h > innerHeight - 8 ? y - h - 14 : y + 20}px`;
    tip.classList.add("on");
  };
  const lineOf = (e: Event) => {
    const el = e.target as Element | null, l = lent?.[0].contains(el) ? lent[0] : el?.closest?.<HTMLElement>("[title], .row, [data-tip]");
    return l && words(l) ? l : null;
  };
  body.addEventListener("pointermove", (e) => {
    const line = lineOf(e);
    if (line !== over) {
      hide();
      if (lent?.[0] !== line) give();
      over = line;
      if (line?.title) { lent = [line, line.title]; line.removeAttribute("title"); }
    }
    if (!line || tip.classList.contains("on")) return;
    clearTimeout(timer);
    timer = window.setTimeout(() => show(line, e.clientX, e.clientY), REST);
  }, { passive: true });
  body.addEventListener("focusin", (e) => {
    const line = lineOf(e), el = e.target as Element;
    hide();
    // From the keyboard; a press already did what it says.
    if (!line || !el.matches(":focus-visible")) return;
    over = line;
    const b = el.getBoundingClientRect();
    timer = window.setTimeout(() => show(line, b.left + b.width / 2, b.bottom - 14), REST);
  });
  for (const type of ["pointerdown", "keydown", "scroll", "focusout", "pointerleave"]) body.addEventListener(type, hide, { capture: true, passive: true });
}

/** How far down one is. It lies over the list and takes no room from it, so that both margins stay the same. */
function rolls(body: HTMLElement) {
  const bar = document.createElement("div");
  bar.className = "roll"; bar.ariaHidden = "true";
  body.append(bar);
  let timer = 0;
  return (el: Element) => {
    const far = el.scrollHeight - el.clientHeight;
    if (far < 2) return;
    // Clear of the round corners at both ends.
    const b = el.getBoundingClientRect(), way = b.height - 24, long = Math.max(24, (way * el.clientHeight) / el.scrollHeight);
    Object.assign(bar.style, { left: `${b.right - 7}px`, top: `${b.top + 12 + ((way - long) * Math.min(far, Math.max(0, el.scrollTop))) / far}px`, height: `${long}px` });
    bar.classList.add("on");
    clearTimeout(timer);
    timer = window.setTimeout(() => bar.classList.remove("on"), 700);
  };
}

const WAY: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
/** A short choice is one stop for Tab, and the arrow keys go through it, as everywhere on a desktop. */
function choices(body: HTMLElement) {
  const inside = (el: Element) => [...(el.closest('[role="radiogroup"]')?.querySelectorAll<HTMLButtonElement>('[role="radio"]:not(:disabled)') ?? [])];
  body.addEventListener("keydown", (e) => {
    const by = WAY[e.key], el = e.target as Element;
    if (!by || e.altKey || e.metaKey || e.ctrlKey || el.getAttribute("role") !== "radio") return;
    const all = inside(el), to = all[(all.indexOf(el as HTMLButtonElement) + by + all.length) % all.length];
    e.preventDefault();
    e.stopPropagation();
    to?.focus();
    to?.click();
  }, { capture: true });
  return (el: Element) => {
    const all = inside(el), chosen = all.find((r) => r.getAttribute("aria-checked") === "true") ?? all[0];
    for (const r of all) r.tabIndex = r === chosen ? 0 : -1;
  };
}

const STOP = 'button:not(:disabled, [tabindex="-1"]), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex="0"]';
/** When what had the keyboard goes away, the thing that stands in its place gets it. Nobody starts again at the top. */
function hold(body: HTMLElement) {
  let had: Element | null = null, path: [Element, number][] = [];
  body.addEventListener("focusin", (e) => {
    had = e.target as Element;
    path = [];
    for (let n = had; n !== body && n.parentElement; n = n.parentElement) path.push([n.parentElement, [...n.parentElement.children].indexOf(n)]);
  });
  new MutationObserver(() => {
    if (!had || had.isConnected) return;
    had = null;
    if (document.activeElement && document.activeElement !== document.body) return;
    for (const [up, at] of path) {
      if (!up.isConnected) continue;
      const near = up.children[Math.min(at, up.children.length - 1)];
      const to = near?.matches(STOP) ? near : (near?.querySelector(STOP) ?? up.querySelector(STOP));
      if (to instanceof HTMLElement) return to.focus({ preventScroll: true });
    }
  }).observe(body, { subtree: true, childList: true });
}

/** Escape takes back what was opened last: the button that closes it carries `data-esc`. False when there is none, and
    the window itself may go. */
export function back(): boolean {
  const last = [...document.querySelectorAll<HTMLElement>("[data-esc]")].filter((b) => b.offsetParent).at(-1);
  last?.click();
  return !!last;
}

export function enliven(body: HTMLElement) {
  tips(body);
  hold(body);
  const stops = choices(body);
  const roll = rolls(body);
  new MutationObserver((records) => {
    const gone = new Map<Element, Element>(), come: Element[] = [];
    for (const r of records) {
      const el = r.target as Element, now = on(el.getAttribute(r.attributeName ?? "")), was = on(r.oldValue);
      if (now === was) continue;
      if (el.getAttribute("role") === "switch") { push(el, now ? 760 : -760, 0); continue; }
      if (el.getAttribute("role") === "radio") stops(el);
      if (el.getAttribute("role") === "checkbox" || !el.parentElement) continue;
      if (now) come.push(el); else gone.set(el.parentElement, el);
    }
    if (still()) return;
    for (const el of come) { const from = gone.get(el.parentElement!); if (from && from !== el) move(from, el); }
  }).observe(body, { subtree: true, attributes: true, attributeOldValue: true, attributeFilter: CHOSEN });

  // The groove of a slider is lit up to its knob.
  const fill = (el: HTMLInputElement) => { const min = Number(el.min || 0), max = Number(el.max || 100); el.style.setProperty("--v", String((el.valueAsNumber - min) / (max - min || 1))); };
  const ranges = (n: Node) => { if (n instanceof Element) for (const el of n.matches('input[type="range"]') ? [n] : n.querySelectorAll('input[type="range"]')) fill(el as HTMLInputElement); };
  const groups = (n: Node) => { if (n instanceof Element) for (const g of n.matches('[role="radiogroup"]') ? [n] : n.querySelectorAll('[role="radiogroup"]')) stops(g); };
  ranges(body);
  // Svelte puts the value in after the element, so it is read a moment later.
  new MutationObserver((records) => { const added = records.flatMap((r) => [...r.addedNodes]); if (added.length) queueMicrotask(() => added.forEach((n) => { ranges(n); groups(n); })); }).observe(body, { subtree: true, childList: true });

  const at = new WeakMap<Element, number>();
  body.addEventListener("input", (e) => {
    const el = e.target;
    if (!(el instanceof HTMLInputElement) || el.type !== "range") return;
    fill(el);
    const part = (el.valueAsNumber - Number(el.min || 0)) / (Number(el.max || 100) - Number(el.min || 0) || 1);
    push(el, Math.max(-700, Math.min(700, (part - (at.get(el) ?? part)) * 5200)), 0);
    at.set(el, part);
  }, { capture: true });
  body.addEventListener("scroll", (e) => {
    const el = e.target;
    if (!(el instanceof Element)) return;
    const by = el.scrollTop - (at.get(el) ?? el.scrollTop);
    at.set(el, el.scrollTop);
    if (by) roll(el);
    // The page goes up when it is scrolled down, and the light goes with the page.
    if (Math.abs(by) > 1) push(el, 0, Math.max(-260, Math.min(260, -by * 7)));
  }, { capture: true, passive: true });
}
