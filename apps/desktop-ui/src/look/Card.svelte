<script lang="ts">
  /** One card at a glance. The same markup serves the grid, the pile, the carousel and the opened card. */
  import Dots from "./Dots.svelte";
  import { seat } from "./hues";
  import { light } from "./light.svelte";
  import Pix from "./Pix.svelte";
  import Viz from "./Viz.svelte";
  import type { Glance } from "./cards";
  let { g, size = 40, lead = false }: { g: Glance; size?: number; lead?: boolean } = $props();
</script>

<div class={["card", { lead }]} {@attach !lead && light(() => seat(g))}>
  <header><b>{g.name}</b><span>{g.sub}</span></header>
  <div class={["mid", { dial: lead && g.figure && g.shape?.kind === "ring" }]}>
    {#if g.figure}<p class="figure"><Dots text={g.figure} {size} label={`${g.name} ${g.figure}${g.unit ?? ""}`} />{#if g.unit}<small>{g.unit}</small>{/if}</p>{/if}
    {#if g.words}<p class="words">{g.words}</p>{:else if lead && !g.figure}<Pix name={g.pic} size={76} />{/if}
    {#if g.shape}<Viz shape={g.shape} />{/if}
  </div>
  <footer><span>{g.foot}</span>{#if g.right}<span>{g.right}</span>{/if}</footer>
</div>

<style>
  .card { display: flex; flex-direction: column; gap: 8px; height: 100%; padding: 14px 16px 12px; text-align: left; }
  header { display: grid; line-height: 1.22; } header b { font-size: 15px; font-weight: 700; letter-spacing: -0.01em; }
  header span { overflow: hidden; color: var(--dim); font-size: 14px; font-weight: 550; text-overflow: ellipsis; white-space: nowrap; }
  .mid { display: grid; flex: 1; align-content: center; justify-items: center; gap: 10px; min-height: 0; }
  .mid > :global(svg) { max-height: 40px; }
  .figure { display: flex; align-items: flex-start; gap: 5px; } .figure small { font-size: 12px; font-weight: 550; }
  .dial { position: relative; justify-self: center; } .lead .mid.dial > :global(svg) { width: 236px; max-height: none; } .dial .figure { position: absolute; inset: 0; justify-content: center; align-items: center; }
  .words { display: -webkit-box; width: 100%; overflow: hidden; font-size: 14px; line-height: 1.4; -webkit-box-orient: vertical; -webkit-line-clamp: 4; line-clamp: 4; white-space: pre-line; }
  footer { display: flex; justify-content: space-between; gap: 8px; min-height: 17px; font-size: 12px; }
  footer span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lead { height: auto; gap: 14px; padding: 20px 22px 18px; overflow: visible; } .lead header b, .lead header span { font-size: 21px; } .lead .mid { min-height: 150px; gap: 20px; } .lead .mid > :global(svg) { max-height: 120px; } .lead .words { -webkit-line-clamp: 8; line-clamp: 8; font-size: 16px; }
</style>
