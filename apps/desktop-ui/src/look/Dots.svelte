<script lang="ts">
  import { dots, ROWS } from "./dots";
  /** A number in dots. `label` is what a screen reader says; without it the number itself. */
  let { text, size = 44, label }: { text: string; size?: number; label?: string } = $props();
  const d = $derived(dots(text));
</script>

<svg role="img" aria-label={label ?? text} viewBox={`0 0 ${d.columns} ${ROWS}`} style:height={`${size}px`} style:width={`${(size / ROWS) * d.columns}px`}><path d={d.path} /></svg>

<style>
  svg { display: block; flex: none; max-width: 100%; overflow: visible; }
  path { fill: none; stroke: currentColor; stroke-width: 0.8; stroke-linecap: round; }
  :global(:root[data-palette="lcd"]) path, :global(:root[data-palette="pixel"]) path, :global(:root[data-palette="amber"]) path, :global(:root[data-palette="blue"]) path { stroke-width: 0.96; stroke-linecap: square; stroke-dasharray: none; }
</style>
