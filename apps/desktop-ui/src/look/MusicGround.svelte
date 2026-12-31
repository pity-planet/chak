<script lang="ts">
  import type { AmbientState } from "../lib/api";
  import { look, PLAIN } from "./cover";
  import { background, palette } from "./ground";

  let { s, set }: { s: AmbientState; set: (c: Partial<AmbientState["prefs"]>) => Promise<unknown> } = $props();
  const grounds = [["dark", "검정"], ["light", "흰색"], ["color", "컬러"]] as const;
  let album = $state(PLAIN.colours[0]!);
  $effect(() => {
    const cover = s.cover;
    if (!cover) { album = PLAIN.colours[0]!; return; }
    void look(cover).then(l => { if (cover === s.cover) album = l.colours[0]!; }).catch(() => { if (cover === s.cover) album = PLAIN.colours[0]!; });
  });
  const hex = $derived(background(s.prefs, album).toUpperCase());
  function choose(value: string) {
    if (/^#[0-9a-f]{6}$/i.test(value)) void set({ swatch: value });
  }
</script>

<div class="row"><span class="grow">바탕</span>
  <div class="seg" role="radiogroup" aria-label="바탕">
    {#each grounds as [ground, name] (ground)}
      <button type="button" role="radio" aria-checked={s.prefs.ground === ground} onclick={() => set({ ground })}>{name}</button>
    {/each}
  </div>
</div>
{#if s.prefs.ground === "color"}
  <div class="samples">
    <button type="button" aria-pressed={!s.prefs.swatch} onclick={() => set({ swatch: "" })}><i style:background={"rgb(" + album.join(" ") + ")"}></i>앨범에서</button>
    {#each palette as value (value)}
      <button type="button" aria-label={value} aria-pressed={s.prefs.swatch === value} onclick={() => choose(value)}><i style:background={value}></i></button>
    {/each}
    <label>직접 고르기<input type="color" value={hex} onchange={e => choose(e.currentTarget.value)} /></label>
    <input aria-label="색상 코드" maxlength="7" value={hex} oninput={e => choose(e.currentTarget.value)} onblur={e => e.currentTarget.value = hex} />
  </div>
{/if}

<style>
  .row { display:flex; align-items:center; gap:10px; min-height:46px; }
  .grow { flex:1; }
  .seg { display:flex; gap:2px; border-radius:12px; padding:3px; background:#8882; }
  .seg button { cursor:pointer; border:0; background:transparent; color:inherit; padding:6px 12px; font:inherit; border-radius:9px; }
  .seg button[aria-checked=true] { background:var(--selected, #fff); color:var(--on-selected, #111); box-shadow:0 1px 4px #0002; }
  .samples, button, label { display:flex; align-items:center; gap:6px; }
  .samples { flex-wrap:wrap; padding:8px 0 12px; font-size:12px; }
  .samples button { background:none; color:inherit; border:0; padding:3px; font:inherit; border-radius:20px; }
  i, input[type=color] { display:block; width:22px; height:22px; border-radius:50%; border:0; padding:0; overflow:hidden; box-shadow:inset 0 0 0 1px #8885; }
  button[aria-pressed=true] i { outline:2px solid currentColor; outline-offset:2px; }
  input[type=color]::-webkit-color-swatch-wrapper { padding:0; }
  input[type=color]::-webkit-color-swatch { border:none; }
  input:not([type]) { width:9ch; padding:6px; border:0; border-radius:8px; color:inherit; background:#8882; font:inherit; font-variant-numeric:tabular-nums; }
</style>
