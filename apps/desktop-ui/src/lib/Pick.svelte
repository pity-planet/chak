<script lang="ts" generics="T extends string">
  /** A choice between things that can be seen: pictures to press, each with one or two words below. */
  import type { Snippet } from "svelte";
  let { label, value, options, picture, disabled = false, onpick }: { label: string; value: T; options: readonly (readonly [T, string])[]; picture: Snippet<[T]>; disabled?: boolean; onpick: (id: T) => void } = $props();
</script>

<div class="pick" role="radiogroup" aria-label={label}>
  {#each options as [id, name] (id)}<button type="button" role="radio" aria-checked={value === id} {disabled} onclick={() => onpick(id)}><span class="face">{@render picture(id)}</span><small>{name}</small></button>{/each}
</div>

<style>
  .pick { display: flex; flex-wrap: wrap; gap: 6px; } button { display: grid; flex: 1; justify-items: center; gap: 6px; min-width: 74px; padding: 0 0 2px; border: 0; background: none; color: inherit; }
  .face { position: relative; display: grid; place-items: center; width: 100%; height: 62px; border-radius: 16px; background: color-mix(in srgb, var(--text), transparent 91%); transition: background-color var(--press); }
  .face::after { content: ""; position: absolute; inset: 0; border: 2px solid var(--selected); border-radius: 16px; opacity: 0; transition: opacity 160ms; } [aria-checked="true"] .face::after { opacity: 1; }
  button:hover:not(:disabled) .face { background: color-mix(in srgb, var(--text), transparent 85%); } small { font-size: 12px; } [aria-checked="true"] small { font-weight: 650; } button:disabled { opacity: 0.5; }
</style>
