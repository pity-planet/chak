<script lang="ts" module>
  export type Scene = "left" | "right" | "full" | "edge" | "slider" | "corner" | "press" | "screens" | "snap" | "pick" | "desktops" | "light" | "plain" | "dark" | "paper" | "auto" | "clear" | "tiles" | "hide" | "follow" | "wide";
</script>

<script lang="ts">
  /** A small screen that shows what a setting does, so that nobody has to read it. */
  let { of: s, size = 46 }: { of: Scene; size?: number } = $props();
  const id = $props.id();
  /** Black with one light in it, as the real things are. */
  const lit = $derived(s === "light" ? [33, 11, 21] : s === "dark" ? [12, 6, 27] : s === "auto" ? [32, 6, 24] : null);
  const night = $derived(lit ? `url(#${id})` : undefined);
  const pointer = (x: number, y: number) => `M${x} ${y}v9l2.4-2.1 1.6 3.4 1.7-.8-1.6-3.3h3.1z`;
</script>

<svg viewBox={s === "light" || s === "plain" ? "8 0 46 30" : "0 0 46 30"} width={size} height={(size * 30) / 46} aria-hidden="true">
  {#if lit}<radialGradient {id} gradientUnits="userSpaceOnUse" cx={lit[0]} cy={lit[1]} r={lit[2]}><stop offset="0" stop-color="var(--l5, #9bd)" /><stop offset="0.34" stop-color="var(--l3, #456)" /><stop offset="0.7" stop-color="var(--l1, #123)" /><stop offset="1" stop-color="#000" /></radialGradient>{/if}
  {#if s === "screens"}<rect class="frame" x="1" y="5" width="24" height="17" rx="3.5" /><rect class="frame" x="21" y="9" width="24" height="17" rx="3.5" /><path class="lit" d="M20 10v7q-4 0-4-3.500t4-3.500zM45 14v7q-4 0-4-3.500t4-3.500z" />
  {:else if s === "desktops"}<rect class="soft" x="1" y="8" width="11" height="14" rx="2.5" /><rect class="lit" x="15" y="5" width="16" height="20" rx="3" /><rect class="soft" x="34" y="8" width="11" height="14" rx="2.5" />
  {:else if s === "light" || s === "plain"}
    <path class="soft" style:fill={night} d="M46 0H16A30 30 0 0 0 46 30z" />
    {#each [18, 34, 50, 66] as a (a)}<line class="mark" x1={46 - 23 * Math.cos((a * Math.PI) / 180)} y1={23 * Math.sin((a * Math.PI) / 180)} x2={46 - 27 * Math.cos((a * Math.PI) / 180)} y2={27 * Math.sin((a * Math.PI) / 180)} />{/each}
  {:else if s === "clear" || s === "tiles"}
    {#if s === "tiles"}<path class="floor" d="M2 30q3 0 3-3v-9q0-4 4-4h28q4 0 4 4v9q0 3 3 3z" />{/if}
    {#each [0, 1, 2] as i (i)}<rect class="lit" x={9 + i * 6.4} y="18" width="5" height="5" rx="1.5" />{/each}
    {#if s === "tiles"}<rect class="soft" x="29" y="17.5" width="9" height="6" rx="2" />{:else}<rect class="lit" x="28.2" y="18" width="5" height="5" rx="1.5" /><rect class="lit" x="34.6" y="18" width="5" height="5" rx="1.5" />{/if}
  {:else}
    <rect class={["frame", { filled: s === "full", paper: s === "paper" }]} style:fill={night} x="1" y="1" width="44" height="28" rx="5" />
    {#if s === "left"}<path class="lit" d="M1.5 5q0 2 2 2h8q3 0 3 3v10q0 3-3 3h-8q-2 0-2 2z" />
    {:else if s === "right" || s === "full" || s === "wide"}<path class="lit" d="M44.5 5q0 2-2 2h-8q-3 0-3 3v10q0 3 3 3h8q2 0 2 2z" />{#if s === "wide"}<path class="line" d="M27 15H9m3.5-3.500L9 15l3.5 3.5" />{/if}
    {:else if s === "edge"}<path class="lit" d="M44.5 8q0 2-2 2t-2.5 2.500v5q0 2.5 2.5 2.500t2 2z" /><path class="hand" d={pointer(33, 13)} />
    {:else if s === "slider"}<path class="lit" d="M44.5 5q0 2-2 2-4 0-4 4v8q0 4 4 4 2 0 2 2z" /><line class="ink" x1="41.5" x2="41.5" y1="11" y2="19" />
    {:else if s === "corner"}<path class="lit" d="M44.5 17.500q0-2-2-2.300A13 13 0 0 1 30.3 3.500Q30 1.5 28 1.500h12q4.5 0 4.5 4.500z" /><path class="hand" d={pointer(34, 7)} />
    {:else if s === "press"}<path class="hand" d={pointer(22, 12)} /><path class="line" d="M17 13l-3-1M19 9l-1.5-2.500M23 8V5M27 9.500l2-2.5" />
    {:else if s === "snap"}<rect class="lit" x="23" y="3" width="20" height="24" rx="3" /><path class="line" d="M7 15h10m-3.5-3.500L17 15l-3.5 3.5" />
    {:else if s === "pick"}<line class="mark" x1="8" x2="38" y1="9" y2="9" /><rect class="lit" x="7" y="12" width="20" height="6" rx="1.5" /><line class="mark" x1="8" x2="32" y1="21.5" y2="21.5" />
    {:else if s === "auto"}<path class="paper" d="M6 2h17v26H6q-4.5 0-4.5-4.500v-17Q1.5 2 6 2z" />
    {:else if s === "hide"}<rect class="lit" x="11" y="21" width="24" height="5" rx="2.5" /><path class="line" d="M23 8v8m-3-3 3 3 3-3" />
    {:else if s === "follow"}<rect class="soft" x="6" y="7" width="14" height="10" rx="2" /><rect class="lit" x="24" y="12" width="15" height="11" rx="2" />{/if}
  {/if}
</svg>

<style>
  svg { flex: none; display: block; overflow: visible; }
  .frame { fill: #ffffff14; stroke: var(--text); stroke-width: 1.4; opacity: 0.85; } .filled { fill: color-mix(in srgb, var(--l3, #456), transparent 30%); } .paper { fill: #f2f2ef; opacity: 0.95; }
  .lit { fill: var(--l5, var(--text)); } .soft { fill: color-mix(in srgb, var(--text), transparent 72%); } .floor { fill: #000; }
  .line, .mark { fill: none; stroke: var(--text); stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; } .mark { opacity: 0.6; } .ink { stroke: #0a0c11; stroke-width: 1.8; stroke-linecap: round; }
  .hand { fill: #fff; stroke: #0a0c11; stroke-width: 0.8; stroke-linejoin: round; }
</style>
