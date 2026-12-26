<script lang="ts">
  /** A function that is still off, or a place where nothing is yet: its sign, its name, and the one thing to do. */
  import type { Name } from "./light";
  import { light } from "./light.svelte";
  import Pix, { type Pic } from "./Pix.svelte";
  let { pic, name, hue = "sky", why, note, label, disabled = false, onclick }: { pic: Pic; name: string; hue?: Name; why?: string; note?: string; label?: string; disabled?: boolean; onclick?: () => void } = $props();
</script>

<section data-tip {@attach light(() => ({ hue, x: 0.5, y: 0.34, rx: 0.8, ry: 0.95 }))}>
  <Pix name={pic} size={46} /><b>{name}</b>{#if note}<span class="note">{note}</span>{:else if why}<span class="why">{why}</span>{/if}
  {#if label && onclick}<button class="btn strong" type="button" {disabled} {onclick}>{label}</button>{/if}
</section>

<style>
  section { display: grid; justify-items: center; align-content: center; gap: 14px; min-height: 210px; margin: 6px 0 10px; padding: 26px 20px 24px; text-align: center; } b { font-size: 17px; font-weight: 700; } .btn { min-width: 96px; min-height: 36px; border-radius: 18px; }
</style>
