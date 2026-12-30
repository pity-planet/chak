<script lang="ts">
  /** The menu of the side panel. The pill at its foot swells upward into a black sheet with the pages on it, and the light
      in the sheet goes to the one that is pointed at. */
  import { tick } from "svelte";
  import { step } from "./grid";
  import type { Name } from "./light";
  import { light } from "./light.svelte";
  import Pix, { type Pic } from "./Pix.svelte";
  let { pages, now, onpick, onclose }: { pages: readonly { id: string; name: string; pic: Pic; hue: Name }[]; /** The page that is open. */ now: string; onpick: (id: string) => void; onclose: () => void } = $props();
  const COLUMNS = 2;
  // svelte-ignore state_referenced_locally
  let at = $state(Math.max(0, pages.findIndex((p) => p.id === now)));
  let grid: HTMLElement;
  let buttons = $state<HTMLElement[]>([]);
  /** Where the light stands: on the pointed one, as parts of the sheet. */
  let spot = $state({ x: 0.3, y: 0.2 });
  $effect(() => {
    const b = buttons[at], sheet = grid.parentElement;
    if (!b || !sheet) return;
    // By what was laid out and not by what is seen: the sheet is still growing.
    spot = { x: (grid.offsetLeft + b.offsetLeft + b.offsetWidth * 0.32) / sheet.offsetWidth, y: (grid.offsetTop + b.offsetTop + b.offsetHeight / 2) / sheet.offsetHeight };
  });
  $effect(() => { const b = buttons[at]; void tick().then(() => b?.focus({ preventScroll: true })); });
  function key(e: KeyboardEvent) {
    const to = e.key === "Tab" ? step(at, e.shiftKey ? "ArrowLeft" : "ArrowRight", COLUMNS, pages.length) : step(at, e.key, COLUMNS, pages.length);
    if (e.key === "Escape") onclose();
    else if (to !== null) at = to;
    else return;
    e.preventDefault(); e.stopPropagation();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="veil" onclick={onclose}></div>
<div class="sheet" role="menu" aria-label="메뉴" tabindex="-1" onkeydown={key} {@attach light(() => ({ hue: pages[at]?.hue ?? "ink", ...spot, rx: 0.72, ry: 0.42, rest: 0.6 }))}>
  <div class="grid" bind:this={grid}>
    {#each pages as p, i (p.id)}
      <button bind:this={buttons[i]} type="button" role="menuitem" class={{ at: i === at }} tabindex={i === at ? 0 : -1} aria-current={p.id === now ? "page" : undefined} style:--i={pages.length - i} onpointermove={() => (at = i)} onclick={() => onpick(p.id)}><Pix name={p.pic} size={20} /><span>{p.name}</span></button>
    {/each}
  </div>
</div>

<style>
  .veil { position: absolute; inset: 0; z-index: 2; background: color-mix(in srgb, var(--shell), transparent 34%); animation: fade 160ms ease-out; }
  /* It holds the foot of the panel as well, so the pill stays where it was and closes it again. */
  .sheet { position: absolute; left: 8px; right: 8px; bottom: calc(6px + var(--foot, 0px)); z-index: 2; padding: 14px 10px 74px; border-radius: 30px; box-shadow: 0 -10px 40px #0009; animation: swell 300ms cubic-bezier(0.2, 0.86, 0.2, 1); }
  /* Hanging on the edge the panel ends above its hollow. */
  :global(:root:is([data-sheet="left"], [data-sheet="right"])) .sheet { --foot: var(--end); }
  /* From the pill, 116 by 48, in the middle of the foot. */
  @keyframes swell { from { clip-path: inset(calc(100% - 56px) calc(50% - 58px) 8px round 24px); } to { clip-path: inset(0 round 30px); } }
  @keyframes fade { from { opacity: 0; } }
  .grid { position: relative; display: grid; grid-template-columns: 1fr 1fr; gap: 4px; }
  button { display: flex; align-items: center; gap: 13px; min-width: 0; min-height: 58px; padding: 0 16px; border: 0; border-radius: var(--corner); background: none; color: inherit; font-size: 15px; font-weight: 550; text-align: left; animation: rise 260ms cubic-bezier(0.2, 0.78, 0.2, 1) backwards; animation-delay: calc(40ms + var(--i) * 12ms); } button :global(svg) { flex: none; }
  @keyframes rise { from { opacity: 0; transform: translateY(16px); } }
  span { min-width: 0; line-height: 1.2; } .at { background: var(--hover); font-weight: 700; } button:active { background: var(--surface); }
  [aria-current] span::after { content: ""; display: inline-block; width: 5px; height: 5px; margin-left: 7px; border-radius: 50%; background: currentColor; vertical-align: middle; }
</style>
