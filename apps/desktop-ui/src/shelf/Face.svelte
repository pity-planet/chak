<script lang="ts">
  /** One tile in the picture of the Dock. */
  import { onMount } from "svelte";
  import { clock as hm } from "../look/cards";
  import Dots from "../look/Dots.svelte";
  import Pix from "../look/Pix.svelte";
  import { FACES, type Tile } from "./tiles";
  let { t, clock }: { t: Tile; clock: "led" | "round" | "plain" } = $props();
  let now = $state(new Date());
  onMount(() => {
    if (t !== "clock") return;
    const beat = setInterval(() => { if (!document.hidden) now = new Date(); }, 5000);
    return () => clearInterval(beat);
  });
</script>

{#if t === "line"}<span class="line"></span>
{:else}<span class={["face", t === "clock" && clock]} style:width={`${FACES[t][2]}px`}>{#if t === "clock"}{#if clock === "led"}<Dots text={hm(now)} size={20} />{:else}<b>{hm(now)}</b>{/if}{:else}<Pix name={FACES[t][0]} size={16} />{/if}<small>{FACES[t][1]}</small></span>{/if}

<style>
  .face { display: grid; grid-template-rows: 22px 13px; place-items: center; align-content: center; gap: 3px; height: 52px; border-radius: 13px; background: #ffffff1f; color: #fff; }
  small { max-width: 100%; padding: 0 5px; overflow: hidden; font-size: 10.5px; line-height: 13px; text-overflow: ellipsis; white-space: nowrap; }
  b { font-size: 18px; font-weight: 500; line-height: 22px; font-variant-numeric: tabular-nums; } .led { color: #8fd4ff; } .round b { color: #ff7462; font-family: ui-rounded, "SF Pro Rounded", -apple-system, sans-serif; font-weight: 800; } .led small, .round small { color: #fff; }
  .line { display: block; width: 17px; height: 52px; padding: 8px; background: #ffffff66 content-box; }
</style>
