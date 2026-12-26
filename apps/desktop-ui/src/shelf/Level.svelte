<script lang="ts">
  /** The light behind the figures of a timer. While it runs there is none; at the end all of it glows and beats three times. */
  import type { TimerView } from "../lib/api";
  import { css, type Name } from "../look/light";
  import { PEAK } from "./level";
  let { hue, phase, live }: {
    hue: Name; phase: TimerView["phase"];
    /** Whether anybody can see it. Nothing moves otherwise. */
    live: boolean;
  } = $props();
  let done = $state(false), was: TimerView["phase"] = "idle";
  // Only an end that came while this was here; one from long ago is not news.
  $effect(() => { if (phase !== "complete") done = false; else if (was === "running") done = true; was = phase; });
  $effect(() => {
    if (!done || !live) return;
    const over = setTimeout(() => (done = false), 3600);
    return () => clearTimeout(over);
  });
</script>

<span class={["level", { done, still: !live }]} aria-hidden="true" style:--a={css(hue, PEAK)} style:--b={css(hue, 0.27)} style:--glow={css(hue, 0.8)}></span>

<style>
  .level { position: absolute; inset: 0; z-index: 0; overflow: hidden; border-radius: inherit; pointer-events: none; background: linear-gradient(var(--a), var(--b)); opacity: 0; transition: opacity 300ms; } .done { opacity: 1; }
  .level::after { content: ""; position: absolute; inset: 0; background: radial-gradient(75% 95% at 50% 60%, var(--glow), transparent); opacity: 0; }
  .done::after { animation: beat 1.2s ease-in-out 3; } .done.still::after { animation-play-state: paused; }
  @keyframes beat { 50% { opacity: 0.75; } }
  /* Without colours it is plain ink. */
  :global(:root[data-contrast="high"]) .level, :global(:root:not([data-palette="neutral"])[data-palette]) .level { --a: color-mix(in srgb, currentColor, transparent 66%); --b: var(--a); --glow: transparent; }
</style>
