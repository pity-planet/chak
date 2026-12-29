<script lang="ts">
  /** Every function as a tile with its switch. A press on the tile goes to its page. */
  import { onMount } from "svelte";
  import { call, subscribe, type Module } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import Pix from "../look/Pix.svelte";
  import { pageOf, TILES, type Act, type PageId } from "./index";
  import { mac } from "./prefs.svelte";
  let { act, modules, go }: { act: Act; modules: Module[]; go: (page: PageId) => void } = $props();
  let missing = $state(false);
  /** Our Dock, which is a choice and not a function of its own; null where there is none. */
  let dock = $state<boolean | null>(null);
  let broken = $state(false);
  const on = (id: string) => modules.some((m) => m.id === id && m.enabled);
  const tiles = $derived(TILES.filter(([id, , page]) => modules.some((m) => m.id === id) && (mac || !pageOf(page).mac)));
  onMount(() => {
    const look = () => {
      void call("capabilities.snapshot", {}).then((all) => (missing = all.some((c) => c.state === "needs_permission")), () => {});
      void call("bar.get", {}).then((b) => (dock = b.on), () => {});
    };
    look();
    void call("app.status", {}).then((s) => (broken = s.storage.state === "recovered"), () => {});
    window.addEventListener("focus", look);
    const stop = subscribe(({ type }) => { if (type === "access.changed" || type === "bar.changed") look(); }, look);
    return () => { window.removeEventListener("focus", look); void stop.then((f) => f()); };
  });
  const set = (id: string, enabled: boolean) => act(() => call("modules.set", { id, enabled }));
  /** What may be switched on without a second thought: it changes no key and opens no way in from the network. */
  const given = mac ? [] : ["window", "system", "agent"];
  const first = $derived(modules.length > 0 && !modules.some((m) => m.enabled && !given.includes(m.id)));
  const all = () => act(async () => { for (const m of modules) if (m.built && m.id !== "keys" && m.id !== "remote") await call("modules.set", { id: m.id, enabled: true }); });
</script>

{#snippet tile(name: string, page: PageId, lit: boolean, able: boolean, change: (on: boolean) => void)}
  <div class={["tile", { lit }]}><button class="to" type="button" aria-label={`${name} 설정`} onclick={() => go(page)}></button><Pix name={pageOf(page).pic} size={20} /><Switch checked={lit} disabled={!able} label={name} onchange={change} /><b>{name}</b></div>
{/snippet}

{#if broken}<div class="group top"><div class="row"><span class="grow">저장된 데이터가 손상되어 새로 시작했습니다. 손상된 파일은 지우지 않았습니다.</span></div></div>{/if}
{#if missing}<div class="group top"><div class="row"><Pix name="guard" size={18} /><span class="grow">허용할 권한이 있습니다</span><button class="btn strong" type="button" onclick={() => go("permissions")}>권한 보기</button></div></div>{/if}
{#if first}<div class="group top"><div class="row"><Pix name="ok" size={18} /><span class="grow">추천 기능 모두 켜기</span><button class="btn strong" type="button" onclick={all}>켜기</button></div></div>{/if}
<div class="tiles">
  {#each tiles as [id, name, page] (id)}{@render tile(name, page, on(id), modules.some((m) => m.id === id && m.built), (enabled) => void set(id, enabled))}{/each}
  {#if dock !== null}{@render tile("Dock", "dock", dock && on("window"), on("window"), (next) => void act(async () => { dock = (await call("bar.set", { on: next })).on; }))}{/if}
</div>

<style>
  .top { margin-bottom: 10px; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(168px, 1fr)); gap: 8px; }
  .tile { position: relative; display: grid; grid-template-columns: 1fr auto; align-items: start; row-gap: 14px; padding: 14px 12px 12px 14px; border-radius: 20px; background: var(--surface); transition: background-color var(--press); } .tile:hover { background: color-mix(in srgb, var(--text), transparent 86%); }
  .tile b { grid-column: 1 / -1; font-weight: 600; } .tile > :global(svg) { margin-top: 4px; opacity: 0.55; transition: opacity 200ms; } .lit > :global(svg) { opacity: 1; } .tile:not(.lit) b { color: var(--dim); }
  /* The whole tile is the button; the switch lies on top of it. */
  .to { position: absolute; inset: 0; border: 0; border-radius: 20px; background: none; } .tile > :global([role="switch"]) { z-index: 1; }
  :global(:root[data-contrast="high"]) .tile, :global(:root:not([data-palette="neutral"])[data-palette]) .tile { border: 1.5px solid var(--text); }
</style>
