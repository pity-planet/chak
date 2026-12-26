<script lang="ts">
  /** Light that rises behind figures as time passes. At the end all of it glows and beats three times. */
  import type { TimerView } from "../lib/api";
  import { css, type Name } from "../look/light";
  import { still } from "../look/light.svelte";
  import { run } from "../look/pulse";
  import { PEAK } from "./level";
  let { share, hue, phase, live, crest = 5 }: {
    share: number; hue: Name; phase: TimerView["phase"];
    /** Whether anybody can see it. Nothing moves otherwise. */
    live: boolean;
    /** Height of the waves in points. */
    crest?: number;
  } = $props();
  let done = $state(false), was: TimerView["phase"] = "idle";
  // Only an end that came while this was here; one from long ago is not news.
  $effect(() => { if (phase !== "complete") done = false; else if (was === "running") done = true; was = phase; });
  $effect(() => {
    if (!done || !live) return;
    const over = setTimeout(() => (done = false), 3600);
    return () => clearTimeout(over);
  });
  /** In steps that can be seen: each is a movement, and one with every second would never let the page rest. */
  const up = $derived(done ? 1 : Math.round(share * 240) / 240);
  /** The waves drift to the left and those behind them to the right, once around in so many seconds. */
  const WAYS = [["far", 8.3], ["near", 5.2]] as const;
  let waves = $state<SVGSVGElement[]>([]), at = 0;
  const drifts = $derived(live && up > 0 && phase !== "idle" && phase !== "paused");
  // Moved by hand ten times a second. They are that soft, and an animation would have the page drawn anew sixty times,
  // which for a timer goes on for hours.
  $effect(() => {
    if (!drifts || still()) return;
    return run((seconds) => {
      at += seconds;
      WAYS.forEach(([, round], i) => { const part = (at / round) % 1; waves[i]?.style.setProperty("transform", `translateX(${-50 * (i ? part : 1 - part)}%)`); });
    }, () => 10);
  });
</script>

<span class={["level", phase, { done, still: !live, none: up <= 0 }]} aria-hidden="true" style:--c={`${crest}px`} style:--h1={css(hue, PEAK)} style:--h2={css(hue, 0.27)} style:--h3={css(hue, 0.8)} style:--up={up}>
  <span class="light" style:transform={`translateY(${(1 - up) * 100}%)`}>
    {#each WAYS as [w], i (w)}<svg bind:this={waves[i]} class={w} viewBox="0 0 200 30" preserveAspectRatio="none"><path d="M0 10Q25 -6 50 10T100 10T150 10T200 10V30H0z" /></svg>{/each}
  </span>
</span>

<style>
  /* Bright where it has risen to and deep below, however high that is; its heart is in the middle. */
  .level { --a: var(--h1); --b: var(--h2); --glow: var(--h3); position: absolute; inset: 0; z-index: 0; overflow: hidden; border-radius: inherit; pointer-events: none; }
  /* As tall as the place and its waves, so that it is out of sight when empty and covers everything when full. */
  .light { position: absolute; inset: calc(-2 * var(--c)) 0 0; mask: linear-gradient(90deg, #000a, #000 36% 64%, #000a); transition: transform 600ms var(--go), opacity 300ms; } .idle .light { transition-duration: 140ms; }
  .light::before { content: ""; position: absolute; inset: calc(2 * var(--c)) 0 0; background: linear-gradient(var(--a), var(--b) calc(100% * var(--up) + 8px)); }
  .none .light { opacity: 0; }
  /* They reach down into the light, so that no seam is seen, and their edge is soft. */
  svg { position: absolute; left: 0; top: 0; width: 200%; height: calc(3 * var(--c)); filter: blur(calc(0.16 * var(--c))); transform-origin: 50% 100%; } .running svg { will-change: transform; } path { fill: var(--a); }
  .far { opacity: 0.6; mask: linear-gradient(#000 34%, transparent 62%); } .far path { fill: var(--glow); } .near { top: calc(0.6 * var(--c)); height: calc(2.1 * var(--c)); }
  .paused .light { opacity: 0.55; } .paused svg { scale: 1 0.5; }
  .level::after { content: ""; position: absolute; inset: 0; background: radial-gradient(75% 95% at 50% 60%, var(--glow), transparent); opacity: 0; }
  .done::after { animation: beat 1.2s ease-in-out 3; } .done.still::after { animation-play-state: paused; }
  @keyframes beat { 50% { opacity: 0.75; } }
  /* Without colours it is a plain level in the ink. */
  :global(:root[data-contrast="high"]) .level, :global(:root:not([data-palette="neutral"])[data-palette]) .level { --a: color-mix(in srgb, currentColor, transparent 66%); --b: var(--a); --glow: transparent; }
</style>
