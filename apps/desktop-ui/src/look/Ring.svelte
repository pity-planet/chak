<script lang="ts" module>
  import type { Pic } from "./Pix.svelte";
  /** One slice: what it is called, a picture of ours or the icon of an app, and why it cannot be chosen now. */
  export interface Slice { id: string; label: string; pic?: Pic | undefined; app?: string | undefined; off?: string | undefined }
  /** Which slice lies in the direction of a point counted from the middle; none in the middle itself. */
  export function sliceAt(x: number, y: number, n: number, inner: number): number {
    if (!n || Math.hypot(x, y) < inner) return -1;
    const turn = (Math.atan2(x, -y) / (2 * Math.PI) + 1) % 1;
    return Math.round(turn * n) % n;
  }
</script>

<script lang="ts">
  /** The ring: slices around a middle, with the light under the one that is pointed at. The same one for files, for apps
      and under the pointer. Pointer, wheel and arrow keys turn it, and every slice is felt on the trackpad. */
  import type { Snippet } from "svelte";
  import AppIcon from "../lib/AppIcon.svelte";
  import { tick } from "../lib/tick";
  import type { Hue } from "./light";
  import { light } from "./light.svelte";
  import Pix from "./Pix.svelte";
  let { slices, aim = $bindable(-1), hue = "teal", name, full = false, list = false, core, rim, onpick, onwander }: {
    slices: Slice[]; aim?: number; hue?: Hue; name: string;
    /** Lit as a whole, because something is held over it. */
    full?: boolean;
    /** The slices are the answers of a search field, which keeps the keyboard. */
    list?: boolean;
    core: Snippet; rim?: Snippet; onpick: (i: number, e?: MouseEvent) => void;
    /** Whether the slice stays pointed at when the pointer leaves the ring. */
    onwander?: () => void;
  } = $props();
  const C = 150, INNER = 65, OUTER = 146;
  const middle = (i: number, r: number) => { const a = ((i * 360) / slices.length - 90) * (Math.PI / 180); return [C + Math.cos(a) * r, C + Math.sin(a) * r] as const; };
  /** A slice between two radii, a little apart from its neighbours. */
  function shape(i: number) {
    const n = slices.length;
    const at = (deg: number, r: number) => { const a = ((deg - 90) * Math.PI) / 180; return `${(C + Math.cos(a) * r).toFixed(1)} ${(C + Math.sin(a) * r).toFixed(1)}`; };
    const w = 360 / n, a = i * w - w / 2, b = a + w, big = w > 180 ? 1 : 0, g1 = 57 / INNER, g2 = 57 / OUTER;
    return `M${at(a + g1, INNER)}L${at(a + g2, OUTER)}A${OUTER} ${OUTER} 0 ${big} 1 ${at(b - g2, OUTER)}L${at(b - g1, INNER)}A${INNER} ${INNER} 0 ${big} 0 ${at(a + g1, INNER)}Z`;
  }
  let felt = -1;
  $effect(() => { const now = aim; if (now >= 0 && now !== felt) tick(); felt = now; });
  const usable = (i: number) => !!slices[i] && !slices[i]?.off;
  function go(by: number) {
    for (let k = 1, i = aim < 0 ? (by > 0 ? -1 : slices.length) : aim; k <= slices.length; k++) {
      i = (i + by + slices.length) % slices.length;
      if (usable(i)) { aim = i; return; }
    }
  }
  let rolled = 0;
  function wheel(e: WheelEvent) { e.preventDefault(); rolled += Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY; if (Math.abs(rolled) >= 34) { go(Math.sign(rolled)); rolled = 0; } }
  function key(e: KeyboardEvent) {
    const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!by || list) return;
    e.preventDefault();
    go(by);
    (e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("[data-slice]")[aim]?.focus();
  }
  const seat = () => { const [x, y] = aim >= 0 ? middle(aim, 104) : [150, 62]; return { hue, x: x / 300, y: y / 300, rx: full ? 1.15 : 0.78, ry: full ? 1.15 : 0.78, rest: 0.5 }; };
  /** With a picture the name stands below it, and long names get two lines. */
  const long = $derived(slices.some((s) => s.pic || s.app));
</script>

<div class={["disc", { full }]} onwheel={wheel} {@attach light(seat)}>
  <svg viewBox="0 0 300 300" aria-hidden="true">
    {#each slices as s, i (s.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <path class={{ aim: aim === i && !s.off, off: !!s.off }} d={shape(i)} onpointermove={() => (aim = i)} onpointerleave={() => { if (!onwander) aim = -1; else onwander(); }} onclick={(e) => { if (!s.off) onpick(i, e); }} />
    {/each}
    {@render rim?.()}
  </svg>
  <div class="labels" role={list ? "listbox" : "toolbar"} id={list ? "palette-list" : undefined} tabindex="-1" onkeydown={key} aria-label={name}>
    {#each slices as s, i (s.id)}
      {const at = $derived(middle(i, 106))}
      <button data-slice id={list ? `orb-${i}` : undefined} role={list ? "option" : undefined} aria-selected={list ? i === aim : undefined} tabindex={list ? -1 : 0} type="button" class={{ aim: aim === i && !s.off, long }} style:left={`${at[0]}px`} style:top={`${at[1]}px`} disabled={!!s.off} title={s.off ?? s.label} aria-label={s.label}
        onfocus={() => { if (!list) aim = i; }} onpointerenter={() => (aim = i)} onclick={(e) => onpick(i, e)}>{#if s.app}<AppIcon id={s.app} name={s.label} size={40} />{:else if s.pic}<Pix name={s.pic} size={22} />{/if}{#if !s.app}<span>{s.label}</span>{/if}</button>
    {/each}
  </div>
  <div class="core">{@render core()}</div>
</div>

<style>
  .disc { position: relative; width: 300px; height: 300px; border-radius: 50%; }
  svg { position: absolute; inset: 0; } path { fill: #ffffff14; transition: fill 120ms; } path.aim { fill: #fff; } path.off { fill: #ffffff09; } .full path { fill: #ffffff2b; }
  .labels { pointer-events: none; } button { position: absolute; display: grid; justify-items: center; gap: 5px; padding: 3px; transform: translate(-50%, -50%); border: 0; background: none; color: #fff; font-size: 14px; font-weight: 700; line-height: 1.12; white-space: nowrap; transition: color 120ms; pointer-events: auto; } button.aim { color: #0a0c11; } button:disabled { color: #ffffff70; font-weight: 500; } button:focus-visible { outline: none; }
  .long { font-size: 11.5px; } .long span { max-width: 66px; white-space: normal; text-align: center; word-break: keep-all; }
  .core { position: absolute; left: 92px; top: 92px; width: 116px; height: 116px; }
  .core > :global(*) { width: 100%; height: 100%; display: grid; align-content: center; justify-items: center; gap: 4px; padding: 6px; border: 0; border-radius: 50%; background: #000; color: #fff; text-align: center; transition: background-color 120ms, transform 120ms; } .core > :global(button:active) { transform: scale(0.95); } .full .core > :global(*) { background: #fff; color: #0a0c11; }
  .core :global(b) { max-width: 100px; font-size: 20px; font-weight: 700; line-height: 1.15; word-break: keep-all; } .core :global(small) { max-width: 90px; overflow: hidden; color: inherit; font-size: 12px; opacity: 0.8; text-overflow: ellipsis; white-space: nowrap; }
</style>
