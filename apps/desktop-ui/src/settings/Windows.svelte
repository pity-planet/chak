<script lang="ts">
  /** Windows at the edges, desktops, and the apps that slide in from the side. */
  import { onMount } from "svelte";
  import { call, subscribe, type OverState } from "../lib/api";
  import AppIcon from "../lib/AppIcon.svelte";
  import Switch from "../lib/Switch.svelte";
  import Mini from "../look/Mini.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import { mac, slidePrefs } from "./prefs.svelte";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  const prefs = slidePrefs(() => act);
  const p = $derived(prefs.now);
  let over = $state<OverState["items"]>([]);
  onMount(() => {
    const load = () => void call("over.list", {}).then((o) => (over = o.items), () => {});
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "over.changed") over = (payload as OverState).items; }, load);
    return () => void stop.then((f) => f());
  });
  const step = (direction: "previous" | "next") => act(() => call("desktop.step", { direction }));
</script>

{#if p}
  <div class="group">
    {#if mac}<Toggle of="snap" name="창을 화면 끝으로 끌어 크기 맞추기" why="가장자리에 놓으면 화면의 절반, 모서리에 놓으면 1/4 크기가 됩니다." checked={p.dragSnap} onchange={(dragSnap) => prefs.set({ dragSnap })} />{/if}
    <div class="row"><Mini of="desktops" /><span class="grow">데스크톱 전환<span class="why" id="why-desktops">이 앱이 {mac ? "macOS" : "Windows"} 단축키를 대신 눌러 데스크톱을 바꿉니다.</span></span>
      {#if p.desktopKeys}<button class="btn round" type="button" aria-label="이전 데스크톱" onclick={() => step("previous")}><Pix name="left" size={12} /></button><button class="btn round" type="button" aria-label="다음 데스크톱" onclick={() => step("next")}><Pix name="right" size={12} /></button>{/if}
      <Switch checked={p.desktopKeys} label="데스크톱 전환" describedby="why-desktops" onchange={(desktopKeys) => prefs.set({ desktopKeys })} /></div>
  </div>
{/if}
<h2>Slide Over 앱</h2>
<div class="group">
  {#each over as o (o.slot)}
    <div class="row"><AppIcon id={o.appId} name={o.appName} /><span class="grow">{o.appName}</span><button class="btn" type="button" aria-label={`${o.appName} 제거`} onclick={() => act(async () => { over = (await call("over.remove", { slot: o.slot })).items; })}>제거</button></div>
  {:else}<div class="row"><span class="grow dim">옆에 띄운 앱이 없습니다</span></div>{/each}
  <div class="row"><span class="grow">모두 원래 위치로</span><button class="btn" type="button" aria-label="Slide Over 앱을 모두 원래 위치로" disabled={!over.length} onclick={() => act(() => call("window.release_all_slots", {}))}>되돌리기</button></div>
</div>

<style> .round { display: grid; place-items: center; width: 30px; padding: 0; } </style>
