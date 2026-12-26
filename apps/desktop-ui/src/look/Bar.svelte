<script lang="ts">
  /** The foot of a panel: a round button at each side and one control between them. */
  import type { Snippet } from "svelte";
  import Pix, { type Pic } from "./Pix.svelte";
  interface Side { pic: Pic; label: string; act: () => void; strong?: boolean }
  let { left, right, children }: { left: Side; right?: Side | undefined; children: Snippet } = $props();
</script>

<div class="foot" role="group" aria-label="이동">
  <button class={{ strong: left.strong }} type="button" aria-label={left.label} title={left.label} onclick={left.act}><Pix name={left.pic} size={20} /></button>
  <div>{@render children()}</div>
  {#if right}<button class={{ strong: right.strong }} type="button" aria-label={right.label} title={right.label} onclick={right.act}><Pix name={right.pic} size={20} /></button>{:else}<span></span>{/if}
</div>

<style>
  .foot { position: relative; z-index: 3; display: flex; flex: none; align-items: center; justify-content: space-between; min-height: 76px; padding: 8px 18px 14px; }
  button { width: 48px; height: 48px; display: grid; place-items: center; flex: none; border: 0; border-radius: 50%; background: var(--knob); box-shadow: 0 1px 3px #0000001a; transition: transform var(--press); }
  button:hover { background: color-mix(in srgb, var(--knob), var(--text) 7%); } button:active { transform: scale(0.94); } .strong { background: var(--selected); color: var(--on-selected); }
  div { display: grid; place-items: center; min-width: 0; } span { width: 48px; }
  :global(:root:not([data-palette="neutral"])[data-palette]) button { border: 1.5px solid var(--text); border-radius: 0; box-shadow: none; }
</style>
