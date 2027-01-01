<script lang="ts">
  /** A menu on Windows as the Mac shows it. The host asks for its size first, puts the window to the pointer and opens it. */
  import { onMount, tick } from "svelte";
  import { call, subscribe, type MenuFlow, type MenuLine } from "./lib/api";
  import { follow } from "./look/paint";

  let v = $state.raw<MenuFlow | null>(null);
  let open = $state(false), blink = $state(false);
  /** The chosen line, that of the menu behind it, and which menu the keys belong to. */
  let at = $state(-1), under = $state(-1), out = $state(false), inside = $state(false);
  let main: HTMLElement, side = $state<HTMLElement>(), done = false;
  const lines = $derived(v?.lines ?? []);
  const from = $derived(lines.findIndex((l) => l.sub.length));
  const behind = $derived(lines[from]?.sub ?? []);
  const place = (p: readonly [number, number] | null | undefined) => (p ? `translate:${p[0]}px ${p[1]}px` : "");

  async function take(next: MenuFlow | null) {
    if (!next || next.turn < (v?.turn ?? -1)) return;
    if (next.way === "gone") { open = false; out = false; return; }
    if (next.way === "lay") { open = blink = out = inside = done = false; at = under = -1; }
    v = next;
    await tick();
    if (next.way === "open") { open = true; main.focus(); return; }
    // The menu behind begins so that its first line is level with the one that opened it.
    const line = main.children[from] as HTMLElement | undefined;
    const sub = line && side ? [Math.max(0, line.offsetTop - 5), side.offsetWidth, side.offsetHeight] as const : null;
    void call("menu.size", { turn: next.turn, size: { w: main.offsetWidth, h: main.offsetHeight, sub } }).catch(() => {});
  }
  function answer(id: string | null) {
    if (done || !v) return;
    done = true;
    void call("menu.pick", { turn: v.turn, id }).catch(() => {});
  }
  function pick(l: MenuLine | undefined) {
    if (!l?.id || l.off || done) return;
    if (l.sub.length) { out = true; inside = true; if (under < 0) under = 0; return; }
    if (v?.reduce) return answer(l.id);
    // The line blinks once, as a sign that it was heard.
    blink = true;
    setTimeout(() => { blink = false; answer(l.id); }, 70);
  }
  const step = (all: readonly MenuLine[], now: number, by: number) => {
    for (let n = 1; n <= all.length; n++) { const i = (now < 0 && by < 0 ? all.length : now) + by * n, l = all[((i % all.length) + all.length) % all.length]; if (l?.id && !l.off) return all.indexOf(l); }
    return now;
  };
  function onKey(e: KeyboardEvent) {
    e.preventDefault();
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (by) { if (inside) under = step(behind, under, by); else { at = step(lines, at, by); out = false; } }
    else if (e.key === "ArrowRight") { if (!inside && at === from && from >= 0) pick(lines[at]); }
    else if (e.key === "ArrowLeft") { if (inside) { inside = out = false; under = -1; } }
    else if (e.key === "Enter" || e.key === " ") pick(inside ? behind[under] : lines[at]);
    else if (e.key === "Escape" || e.key === "Tab") answer(null);
  }
  function over(i: number, l: MenuLine) { inside = false; under = -1; at = l.id && !l.off ? i : -1; out = i === from; }
  onMount(() => {
    const paint = follow(["motion", "contrast"]);
    const ask = () => void call("menu.flow", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => { if (type === "menu.flow") void take(payload as MenuFlow); }, ask);
    // Only what hears the host can say that it is ready.
    void end.then(ask);
    return () => { paint(); void end.then((f) => f()); };
  });
</script>

<svelte:window onkeydown={onKey} />

{#snippet row(l: MenuLine, on: boolean, marks: boolean, id: string, enter: () => void)}
  {#if l.id}
    <!-- The keys are taken by the window. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div {id} class={["line", { on, off: l.off, marks }]} tabindex="-1" role={l.checked === undefined ? "menuitem" : "menuitemcheckbox"} aria-checked={l.checked} aria-disabled={l.off} aria-haspopup={l.sub.length ? "menu" : undefined} aria-expanded={l.sub.length ? out : undefined} onpointerenter={enter} onpointerup={() => pick(l)}>
      {#if marks}<span class="mark" aria-hidden="true">{#if l.checked}<svg viewBox="0 0 12 12"><path d="M2 6.6 4.7 9.4 10 2.8" /></svg>{/if}</span>{/if}<span class="text">{l.text}</span>{#if l.sub.length}<svg class="more" viewBox="0 0 8 12" aria-hidden="true"><path d="M2 2 6 6 2 10" /></svg>{/if}
    </div>
  {:else}<div class="rule" role="separator"></div>{/if}
{/snippet}

<!-- Pressing beside the menu closes it. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={["field", { open }]} onpointerdown={(e) => { if (e.target === e.currentTarget) answer(null); }}>
  <div class="menu" bind:this={main} role="menu" aria-label="메뉴" tabindex="-1" aria-activedescendant={at >= 0 ? `m${at}` : undefined} style={place(v?.main)} onpointerleave={() => { if (!out) at = -1; }}>
    {#each lines as l, i (i)}{@render row(l, i === at && !blink, lines.some((x) => x.checked !== undefined), `m${i}`, () => over(i, l))}{/each}
  </div>
  {#if behind.length}
    <div class={["menu", "side", { out }]} bind:this={side} role="menu" aria-label={lines[from]?.text} tabindex="-1" style={place(v?.sub)}>
      {#each behind as l, i (i)}{@render row(l, i === under && !blink, behind.some((x) => x.checked !== undefined), `s${i}`, () => { at = from; inside = true; under = l.id && !l.off ? i : -1; })}{/each}
    </div>
  {/if}
</div>

<style>
  .field { position: fixed; inset: 0; opacity: 0; transition: opacity 130ms ease-out; pointer-events: none; }
  /* It is there at once, and only goes away softly. */
  .field.open { opacity: 1; transition: none; pointer-events: auto; }
  .menu { --ground: #2a2a2cf7; --ink: #ffffffeb; --thin: #ffffff26; --edge: #ffffff2e; --frame: #0000008c; --shade: #00000073; position: absolute; left: 0; top: 0; min-width: 130px; padding: 5px; border-radius: 13px; background: var(--ground); color: var(--ink); box-shadow: inset 0 0 0 0.5px var(--edge), 0 0 0 0.5px var(--frame), 0 9px 24px var(--shade); font-size: 13px; line-height: 24px; white-space: nowrap; outline: none; }
  @media (prefers-color-scheme: light) { .menu { --ground: #f6f6f7fa; --ink: #000000d9; --thin: #0000001f; --edge: #ffffff99; --frame: #00000033; --shade: #00000040; } }
  .side { visibility: hidden; } .side.out { visibility: visible; }
  .line { display: flex; align-items: center; height: 24px; padding: 0 11px; border-radius: 8px; } .line.marks { padding-left: 6px; }
  .line.on { background: #0a82ff; color: #fff; } .line.off { opacity: 0.36; }
  .text { flex: 1; } .mark { display: grid; width: 17px; flex: none; }
  svg { width: 11px; height: 11px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; } .more { width: 7px; height: 11px; margin-left: 22px; margin-right: -2px; }
  .rule { height: 1px; margin: 5px 11px; background: var(--thin); }
  :global(:root[data-contrast="high"]) .menu { --ground: Canvas; --ink: CanvasText; --edge: CanvasText; --thin: CanvasText; } :global(:root[data-contrast="high"]) .line.off { opacity: 0.6; }
</style>
