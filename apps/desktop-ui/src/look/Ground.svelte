<script lang="ts">
  /** The light behind a whole window. Every window has exactly one. */
  import type { Hue, Side } from "./light";
  import { light } from "./light.svelte";
  let { hue, x = 0.24, y = 0.05, rx = 1.25, ry = 0.5, rest = 0.42, full = 0.9, root = [] }: { hue: Hue; x?: number; y?: number; rx?: number; ry?: number; rest?: number; full?: number; root?: readonly Side[] } = $props();
</script>

<div class="ground" aria-hidden="true" {@attach light(() => ({ hue, x, y, rx, ry, rest, full, root }))}></div>

<style>
  .ground { position: fixed; inset: 0; z-index: -1; border-radius: var(--corner); }
</style>
