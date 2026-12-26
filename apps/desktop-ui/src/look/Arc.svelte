<script lang="ts">
  /** The half dial at the foot of a panel: turns through a short list, one step per notch. Drag, wheel, arrows or click. */
  import { tick } from "../lib/tick";
  let { count, at, label, name, onstep }: { count: number; at: number; label: string; name: (i: number) => string; onstep: (next: number) => void } = $props();
  const go = (n: number) => { const to = Math.min(count - 1, Math.max(0, n)); if (to !== at) { tick(); onstep(to); } };
  let rolled = 0;
  function wheel(e: WheelEvent) {
    e.preventDefault();
    rolled += Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (Math.abs(rolled) < 40) return;
    go(at + Math.sign(rolled));
    rolled = 0;
  }
  function grab(e: PointerEvent) {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    const from = e.clientX;
    const began = at;
    let moved = false;
    el.setPointerCapture(e.pointerId);
    const move = (p: PointerEvent) => { const by = Math.round((from - p.clientX) / 22); if (by || moved) { moved = true; go(began + by); } };
    el.addEventListener("pointermove", move);
    const end = (p: PointerEvent) => {
      el.removeEventListener("pointermove", move);
      if (!moved) { const b = el.getBoundingClientRect(); go(at + (p.clientX > b.left + b.width / 2 ? 1 : -1)); }
    };
    el.addEventListener("pointerup", end, { once: true });
    el.addEventListener("pointercancel", () => el.removeEventListener("pointermove", move), { once: true });
  }
  function key(e: KeyboardEvent) {
    const by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key];
    if (e.key === "Home") go(0); else if (e.key === "End") go(count - 1); else if (by) go(at + by); else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div class="arc" role="slider" tabindex="0" aria-label={label} aria-valuemin="1" aria-valuemax={count} aria-valuenow={at + 1} aria-valuetext={name(at)} onwheel={wheel} onpointerdown={grab} onkeydown={key}>
  <svg viewBox="0 0 160 54" aria-hidden="true">
    <g style:transform={`rotate(${-at * 4}deg)`}>{#each { length: 47 } as _, i (i)}<line x1="80" x2="80" y1="4" y2="13" transform={`rotate(${(i - 23) * 4} 80 90)`} opacity={Math.max(0.08, 1 - Math.abs(i - 23 - at) / 15)} />{/each}</g>
    <line class="now" x1="80" x2="80" y1="1" y2="16" /><circle class="now" cx="80" cy="25" r="1.6" />
  </svg>
  <b>{at + 1}</b>
</div>

<style>
  .arc { position: relative; width: 160px; height: 58px; touch-action: none; border-radius: 14px; }
  svg { display: block; width: 100%; overflow: hidden; }
  g { transform-origin: 80px 90px; transition: transform 160ms cubic-bezier(0.2, 0.78, 0.2, 1); }
  line { stroke: var(--text); stroke-width: 1.3; stroke-linecap: round; }
  line.now { stroke: var(--mark); stroke-width: 2; } circle.now { fill: var(--mark); }
  b { position: absolute; left: 50%; bottom: 2px; min-width: 22px; height: 22px; margin-left: -11px; border-radius: 11px; background: var(--mark); color: var(--on-mark); font-size: 12px; font-weight: 650; line-height: 22px; text-align: center; }
</style>
