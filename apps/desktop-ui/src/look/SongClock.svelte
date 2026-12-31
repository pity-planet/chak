<script lang="ts">
  import type { Track } from "../lib/api";
  import { length } from "./song";
  import Dots from "./Dots.svelte";
  let { track, position = null, active = false, exact, still = false, aim = null, held = false, pale = false }: {
    track: Track; active?: boolean; position?: number | null;
    exact: () => number | null;
    still?: boolean;
    /** The place under the pointer, from 0 to 1, and whether it is being pulled. */
    aim?: number | null; held?: boolean;
    /** On a white ground everything is dark instead. */
    pale?: boolean;
  } = $props();
  const total = $derived(track.seconds ?? 0);
  const second = $derived(Math.max(0, Math.floor(position ?? exact() ?? 0)));
  const pointed = $derived(aim === null ? null : length(aim * total));
  function localTime() {
    const now = new Date();
    return [now.getHours(), now.getMinutes()].map(n => String(n).padStart(2, "0")).join(":");
  }
  let text = $state(localTime());
  let high = $state(0);
  $effect(() => {
    if (!active || still) return;
    let timer: number;
    function refresh() {
      text = localTime();
      timer = window.setTimeout(refresh, 60000 - Date.now() % 60000);
    }
    refresh();
    return () => clearTimeout(timer);
  });
</script>

<div class={["clock", { held, pale }]} data-area data-clock>
  <span>{length(second)}</span>
  <div class="dots" bind:clientHeight={high}><Dots {text} size={high} /></div>
  <span>-{length(Math.max(0, Math.floor(total) - second))}</span>
    {#if pointed !== null}<b style:left={`${(aim ?? 0) * 100}%`}>{pointed}</b>{/if}
</div>

<style>
  .clock {
    position:relative;
    display:grid;
    grid-template-columns: 1fr auto 1fr;
    align-items:center;
    width:min(68cqh, 74cqw);
    font:600 clamp(12px,2.35cqh,32px)/1 Pretendard,sans-serif;
    font-variant-numeric:tabular-nums;
    white-space:nowrap;
  }
  .dots { height:min(var(--high, 12cqh), 10cqw); display:flex; justify-content:center; width:min(42cqh, 40cqw); }
  span:last-of-type { text-align:right; }
  .pale b { color:#fff; background:#000; }
  b { position:absolute; bottom:100%; transform:translateX(-50%); padding:6px 12px; background:#fff; color:#000; border-radius:20px; }
  .held b { scale:1.1; }
</style>
