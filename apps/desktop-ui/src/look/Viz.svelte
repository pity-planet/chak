<script lang="ts" module>
  /** Small drawings of one real value or a short list of them. Nothing here is decoration: no data, no drawing. */
  export type Shape =
    | { kind: "scale"; at: number }
    | { kind: "slider"; at: number }
    | { kind: "wave"; at: number }
    | { kind: "arc"; at: number; from?: string; to?: string }
    | { kind: "bars"; values: number[]; now?: number }
    | { kind: "marks"; at: number[]; now: number }
    | { kind: "beads"; on: boolean[] }
    | { kind: "matrix"; rows: (boolean | null)[][] }
    | { kind: "ring"; at: number }
    | { kind: "fan"; at: number };
</script>

<script lang="ts">
  let { shape, tall = false }: { shape: Shape; tall?: boolean } = $props();
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const at = $derived("at" in shape && typeof shape.at === "number" ? clamp(shape.at) : 0);
  /** Two sine lines that cross where the value stands, as long as the value is. */
  const wave = (phase: number, upTo: number) => {
    let d = "";
    for (let x = 0; x <= upTo * 200; x += 4) d += `${d ? "L" : "M"}${x} ${(20 + Math.sin((x / 200) * Math.PI * 4 + phase) * 9 * Math.sin((x / 200) * Math.PI)).toFixed(1)}`;
    return d;
  };
  const point = (deg: number, r: number) => [100 + Math.cos((deg * Math.PI) / 180) * r, 100 + Math.sin((deg * Math.PI) / 180) * r] as const;
  const wedge = (v: number) => {
    const [x, y] = point(-90 + v * 359.9, 88);
    return `M100 100V12A88 88 0 ${v > 0.5 ? 1 : 0} 1 ${x} ${y}Z`;
  };
</script>

{#if shape.kind === "scale"}
  <svg viewBox="0 0 200 40" class={{ tall }} aria-hidden="true">
    {#each { length: 41 } as _, i (i)}
      {const d = $derived(Math.abs(i / 40 - at))}
      <line x1={2 + i * 4.9} x2={2 + i * 4.9} y1={20 - 6 - Math.max(0, 11 - d * 90)} y2={20 + 6 + Math.max(0, 11 - d * 90)} class={{ hot: i === Math.round(at * 40) }} opacity={i === Math.round(at * 40) ? 1 : 0.45} />
    {/each}
  </svg>
{:else if shape.kind === "slider"}
  <svg viewBox="0 0 200 24" aria-hidden="true"><line x1="0" x2="200" y1="12" y2="12" opacity="0.4" /><line class="hot" x1="0" x2={at * 200} y1="12" y2="12" stroke-width="2.4" /><path class="mark" d={`M${Math.min(194, Math.max(6, at * 200))} 13l-6 -9h12z`} /></svg>
{:else if shape.kind === "wave"}
  <svg viewBox="0 0 200 40" aria-hidden="true"><line x1="0" x2="200" y1="20" y2="20" opacity="0.4" /><path class="curve" d={wave(0, at)} /><path class="curve thin" d={wave(Math.PI, at)} /><path class="mark" d={`M${Math.min(194, Math.max(6, at * 200))} 21l-6 -10h12z`} /></svg>
{:else if shape.kind === "arc"}
  {const x = $derived(40 + at * 120)}
  {const y = $derived(74 - Math.sin(at * Math.PI) * 58)}
  <svg viewBox="0 0 200 104" aria-hidden="true">
    <line x1="0" x2="200" y1="74" y2="74" opacity="0.35" /><path class="dotted" d="M0 92Q20 90 40 74M160 74Q180 90 200 92" />
    <path class="sun" d="M40 74C62 -3 138 -3 160 74" /><circle cx="40" cy="74" r="2.6" /><circle cx="160" cy="74" r="2.6" />
    {#if at > 0 && at < 1}<line x1={x} x2={x} y1={y} y2="74" /><circle class="halo" cx={x} cy={y} r="10" /><circle cx={x} cy={y} r="4" /><circle cx={x} cy="74" r="2.6" />{/if}
  </svg>
{:else if shape.kind === "bars"}
  {const top = $derived(Math.max(1, ...shape.values))}
  {const w = $derived(200 / shape.values.length)}
  <svg viewBox="0 0 200 60" class={{ tall }} preserveAspectRatio="none" aria-hidden="true">
    {#each shape.values as v, i (i)}<rect x={i * w + w * (i === shape.now ? 0.04 : 0.14)} width={w * (i === shape.now ? 0.92 : 0.72)} y={58 - Math.max(1.4, (v / top) * 56)} height={Math.max(1.4, (v / top) * 56)} opacity={i === shape.now ? 1 : v ? (shape.now === undefined ? 0.95 : 0.4) : 0.25} />{/each}
  </svg>
{:else if shape.kind === "marks"}
  <svg viewBox="0 0 200 44" class="wide" preserveAspectRatio="none" aria-hidden="true">
    {#each { length: 49 } as _, i (i)}<line x1={2 + i * 4.08} x2={2 + i * 4.08} y1="6" y2="44" opacity="0.28" />{/each}
    {#each shape.at as m, i (i)}<line x1={2 + clamp(m) * 196} x2={2 + clamp(m) * 196} y1="0" y2="44" stroke-width="2.4" />{/each}
    <line class="hot" x1={2 + clamp(shape.now) * 196} x2={2 + clamp(shape.now) * 196} y1="0" y2="44" stroke-width="2.6" /><path class="mark" d={`M${2 + clamp(shape.now) * 196 - 4} 0h8l-4 8z`} />
  </svg>
{:else if shape.kind === "beads"}
  <svg viewBox={`0 0 ${Math.max(6, shape.on.length) * 18} 18`} style:max-width={`${Math.max(6, shape.on.length) * 18}px`} aria-hidden="true">{#each shape.on as o, i (i)}<circle cx={9 + (i + Math.max(0, 6 - shape.on.length) / 2) * 18} cy="9" r={o ? 5.4 : 3} class={{ hot: o }} opacity={o ? 1 : 0.6} />{/each}</svg>
{:else if shape.kind === "matrix"}
  <svg viewBox={`0 0 126 ${Math.max(1, shape.rows.length) * 18}`} aria-hidden="true">{#each shape.rows as r, y (y)}{#each r as c, x (x)}<circle cx={9 + x * 18} cy={9 + y * 18} r={c ? 5.6 : 2.6} class={{ hot: c === true }} opacity={c === null ? 0.25 : c ? 1 : 0.6} />{/each}{/each}</svg>
{:else if shape.kind === "ring"}
  <svg viewBox="0 0 200 200" class="round" aria-hidden="true">{#each { length: 60 } as _, i (i)}<line x1="100" x2="100" y1={i / 60 < at ? 6 : 10} y2="20" stroke-width="2.4" class={{ hot: i / 60 < at }} opacity={i / 60 < at ? 1 : 0.35} transform={`rotate(${i * 6} 100 100)`} />{/each}</svg>
{:else}
  <svg viewBox="0 0 200 200" class="round" aria-hidden="true"><circle cx="100" cy="100" r="88" opacity="0.16" /><path class="fan" d={wedge(at)} /></svg>
{/if}

<style>
  svg { display: block; width: 100%; height: auto; overflow: visible; }
  .tall { height: 110px; } .wide { height: 44px; }
  .round { width: 100%; }
  line, .curve, .dotted, .sun { stroke: currentColor; stroke-width: 1.4; fill: none; stroke-linecap: round; }
  .sun { stroke-width: 2.4; } .thin { opacity: 0.55; } .dotted { stroke-dasharray: 0.1 6; stroke-width: 2.4; opacity: 0.6; }
  circle, rect { fill: currentColor; } .halo { opacity: 0.22; }
  line.hot, .curve { stroke: var(--lit); } circle.hot { fill: var(--lit); }
  .mark { fill: var(--lit); } .fan { fill: currentColor; opacity: 0.85; }
</style>
