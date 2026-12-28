<script lang="ts">
  /** What takes up the disk, as rings of light: the opened folder in the middle, and further out what is in it. */
  import { untrack, type Snippet } from "svelte";
  import type { Part } from "../lib/api";
  import { css } from "./light";
  import { still } from "./light.svelte";
  import { arcs, between, into, outline, outOf, SIZE, WHOLE, type Arc, type View } from "./sun";
  let { part, over = $bindable(null), chosen, core, onopen, onup }: { part: Part; over: Part | null; chosen: ReadonlySet<number>; core: Snippet; /** With the folder it lies in: a file further out is not in the list yet. */ onopen: (p: Part, inside: number) => void; onup: () => void } = $props();

  const now = $derived(arcs(part));
  let view = $state<View>(WHOLE);
  let last: { id: number; arcs: Arc[] } | null = null;
  let frame = 0;
  // The picture grows out of the part that was pressed, and shrinks back into its place on the way out.
  $effect(() => {
    const next = now, id = part.id;
    untrack(() => {
      const before = last;
      last = { id, arcs: next };
      if (!before || before.id === id || still()) { view = WHOLE; return; }
      const start = into(before.arcs, id) ?? outOf(next, before.id);
      if (!start) { view = WHOLE; return; }
      cancelAnimationFrame(frame);
      const began = performance.now();
      const step = (t: number) => {
        const x = Math.min(1, Math.max(0, (t - began) / 380)), eased = 1 - (1 - x) ** 3;
        view = x < 1 ? between(start, eased) : WHOLE;
        if (x < 1) frame = requestAnimationFrame(step);
      };
      view = start;
      frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  });
  const aim = $derived(over ? now.find((a) => a.part === over || (a.part.id > 0 && a.part.id === over?.id)) : undefined);
  /** Deep near the middle, darker further out; what is pointed at and what it lies in shine. */
  function fill(a: Arc) {
    const on = aim && (a.part === aim.part || (a.ring < aim.ring && a.from <= aim.from + 1e-9 && a.to >= aim.to - 1e-9));
    if (a.part.kind === "small" || a.part.id <= 0) return css("steel", on ? 0.5 : 0.24);
    return css(a.hue, on ? 0.88 : 0.66 - a.ring * 0.085);
  }
</script>

<!-- The list next to it says the same and is what keys and screen readers use. -->
<div class="sun" aria-hidden="true">
  <svg role="presentation" viewBox={`0 0 ${SIZE} ${SIZE}`} onpointerleave={() => (over = null)}>
    {#each now as a, i (i)}
      {const d = $derived(outline(a, view))}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      {#if d}<path {d} fill={fill(a)} class={{ can: a.part.id > 0, dim: !!aim && a.top !== aim.top, picked: chosen.has(a.part.id) }} onpointermove={() => (over = a.part)} onclick={() => onopen(a.part, a.inside)} />{/if}
    {/each}
  </svg>
  <button type="button" class="core" tabindex="-1" onclick={onup} onpointerenter={() => (over = null)}>{@render core()}</button>
</div>

<style>
  .sun { position: relative; width: 100%; aspect-ratio: 1; }
  svg { display: block; width: 100%; height: 100%; overflow: visible; }
  path { transition: fill 140ms, opacity 140ms; fill-rule: evenodd; } .can { cursor: pointer; } .dim { opacity: 0.62; }
  .picked { stroke: var(--text); stroke-width: 2; }
  .core { position: absolute; left: 35.6%; top: 35.6%; display: grid; place-content: center; justify-items: center; gap: 2px; width: 28.8%; height: 28.8%; padding: 6px; border: 0; border-radius: 50%; background: #000; color: #fff; text-align: center; }
  .core :global(b) { max-width: 94px; overflow: hidden; font-size: 12px; font-weight: 600; text-overflow: ellipsis; white-space: nowrap; } .core :global(strong) { font-size: 21px; font-weight: 700; font-variant-numeric: tabular-nums; white-space: nowrap; } .core :global(small) { font-size: 10.5px; opacity: 0.8; }
</style>
