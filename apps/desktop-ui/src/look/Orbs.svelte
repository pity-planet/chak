<script lang="ts" module>
  import type { Snippet } from "svelte";
  import type { Hue } from "./light";
  export interface Orb { id: string; name: string; field: Hue; note?: string | undefined }
</script>

<script lang="ts">
  /** One large orb in the middle and up to eight around it, joined by thin necks. */
  import { light } from "./light.svelte";
  let { orbs, at, radius = 128, small = 62, big = 104, list = false, inside, onpick, onpoint }: {
    /** Its orbs are the answers of a search field, which keeps the keyboard. */
    list?: boolean;
    orbs: Orb[]; at: number; radius?: number; small?: number; big?: number; inside: Snippet<[Orb, number]>; onpick: (i: number, e: MouseEvent) => void; onpoint?: (i: number) => void;
  } = $props();
  const angle = (i: number) => (i / orbs.length) * 360 - 90;
  const now = $derived(orbs[at]);
</script>

<div class="orbs" style:--r={`${radius}px`} style:--s={`${small}px`} style:--b={`${big}px`}>
  {#each orbs as o, i (o.id)}
    <i class="neck" style:transform={`rotate(${angle(i)}deg)`} aria-hidden="true"></i>
    <button type="button" class={["orb", { now: i === at }]} {@attach light(() => ({ hue: o.field, x: 0.5, y: i === at ? 0.5 : 0.86, rx: 0.9, ry: 0.9, rest: i === at ? 0.66 : 0.43 }))} style:transform={`rotate(${angle(i)}deg) translateX(var(--r)) rotate(${-angle(i)}deg)`} style:animation-delay={`${i * 14}ms`} id={`orb-${i}`} role={list ? "option" : undefined} aria-selected={list ? i === at : undefined} tabindex={!list && i === at ? 0 : -1} aria-label={o.name} aria-current={!list && i === at ? "true" : undefined} title={o.name} onpointermove={() => onpoint?.(i)} onclick={(e) => onpick(i, e)}>{@render inside(o, small)}</button>
  {/each}
  {#if now}
    <button type="button" class="core" tabindex="-1" aria-hidden="true" {@attach light(() => ({ hue: now.field, x: 0.5 + 0.3 * Math.cos((angle(at) * Math.PI) / 180), y: 0.5 + 0.3 * Math.sin((angle(at) * Math.PI) / 180), rx: 0.95, ry: 0.95, rest: 0.62 }))} onclick={(e) => onpick(at, e)}>{@render inside(now, big)}</button>
    <p aria-hidden="true"><b>{now.name}</b>{#if now.note}<small>{now.note}</small>{/if}</p>
  {/if}
</div>

<style>
  .orbs { position: relative; display: grid; place-items: center; width: calc(2 * var(--r) + var(--s) + 12px); height: calc(2 * var(--r) + var(--s) + 12px); }
  .orbs > * { grid-area: 1 / 1; }
  .neck { width: calc(2 * var(--r)); height: 18px; background: linear-gradient(90deg, transparent 50%, var(--neck) 50%); mask: radial-gradient(60% 60% at 75% 50%, #0008, #000); }
  .orb, .core { display: grid; place-items: center; padding: 0; border: 4px solid var(--neck); border-radius: 50%; box-sizing: content-box; }
  .orb { width: var(--s); height: var(--s); animation: grow 200ms cubic-bezier(0.2, 0.78, 0.2, 1) backwards; }
  @keyframes grow { from { opacity: 0; scale: 0.6; } }
  .orb.now { border-color: #fff; }
  .core { width: var(--b); height: var(--b); transition: background-color 160ms; }
  .orb:hover { filter: brightness(1.08); } .orb:active, .core:active { scale: 0.96; }
  p { z-index: 2; display: grid; justify-items: center; max-width: 150px; margin-top: calc(var(--b) + 34px); padding: 1px 8px; border-radius: 9px; background: var(--shell); text-align: center; pointer-events: none; }
  b { max-width: 150px; overflow: hidden; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; } small { color: var(--dim); font-size: 11.5px; }
</style>
