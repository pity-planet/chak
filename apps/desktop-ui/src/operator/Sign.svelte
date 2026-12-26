<script lang="ts">
  /** What a step does, to be seen: the app itself, the part of the screen a window goes to, or a sign of ours. */
  import type { Work } from "../lib/api";
  import AppIcon from "../lib/AppIcon.svelte";
  import Pix from "../look/Pix.svelte";
  import { appOf, sign } from "./shape";
  let { work, size = 20 }: { work: Work; size?: number } = $props();
  /** Squares of the same grid our signs have: left, top, width, height. */
  const PLACES: Record<string, [number, number, number, number]> = { left_half: [1, 2, 4, 7], right_half: [6, 2, 4, 7], top_half: [1, 2, 9, 3], bottom_half: [1, 6, 9, 3], maximize: [1, 2, 9, 7], center: [3, 4, 5, 3] };
  const app = $derived(appOf(work));
  const place = $derived(work.kind === "do" && work.action === "window.place" ? PLACES[String(work.args["place"])] : undefined);
</script>

{#if app}<AppIcon id={app} name="?" {size} />
{:else if place}<svg viewBox="0 0 11 11" width={size} height={size} aria-hidden="true" shape-rendering="crispEdges" fill="currentColor"><path d="M0 1h11v9H0zM1 2v7h9V2z" fill-rule="evenodd" /><rect x={place[0]} y={place[1]} width={place[2]} height={place[3]} /></svg>
{:else}<Pix name={sign(work)} {size} />{/if}

<style> svg { display: block; flex: none; } </style>
