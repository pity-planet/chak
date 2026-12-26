<script lang="ts">
  /** How everything looks. */
  import { onMount } from "svelte";
  import { call, DEFAULT_SETTINGS, subscribe, type Settings } from "../lib/api";
  import Pick from "../lib/Pick.svelte";
  import Mini from "../look/Mini.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  /** Ground and ink of each look, for its picture. */
  const INKS: Record<Settings["palette"], [string, string]> = { neutral: ["#1f83b8", "#000000"], lcd: ["#b4c09a", "#1e2617"], amber: ["#1f1003", "#ffb52e"], blue: ["#b9bfd6", "#2523b8"], pixel: ["#eef0f4", "#c8321f"] };
  let s = $state<Settings | null>(null);
  onMount(() => {
    const load = () => void call("settings.get", {}).then((v) => (s = v), () => {});
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "settings.changed") s = payload as Settings; }, load);
    return () => void stop.then((f) => f());
  });
  const set = (key: keyof Settings, value: string) => act(async () => { s = await call("settings.set", { key, value }); });
</script>

{#if s}
  <div class="group">
    <div class="row picks"><Pick label="화면 모드" value={s.theme} options={[["dark", "다크"], ["light", "라이트"], ["system", "시스템 설정"]] as const} onpick={(v) => set("theme", v)}>{#snippet picture(id)}<Mini of={id === "dark" ? "dark" : id === "light" ? "paper" : "auto"} size={58} />{/snippet}</Pick></div>
    <div class="row picks"><Pick label="색" value={s.palette} options={[["neutral", "기본"], ["lcd", "흑백"], ["amber", "주황"], ["blue", "파랑"], ["pixel", "픽셀"]] as const} onpick={(v) => set("palette", v)}>{#snippet picture(id)}<span class="swatch" style:background={INKS[id][0]} style:color={INKS[id][1]}><Pix name="today" size={20} /></span>{/snippet}</Pick></div>
    <div class="row"><span class="grow">글자 크기</span><div class="seg letters" role="radiogroup" aria-label="글자 크기">{#each [["normal", "보통"], ["large", "크게"], ["larger", "더 크게"]] as const as [id, name] (id)}<button type="button" role="radio" aria-checked={s.textSize === id} aria-label={name} title={name} onclick={() => set("textSize", id)}>가</button>{/each}</div></div>
    <Toggle name="동작 줄이기" checked={s.motion === "reduced"} onchange={(on) => set("motion", on ? "reduced" : "system")} />
    <Toggle name="대비 증가" checked={s.contrast === "high"} onchange={(on) => set("contrast", on ? "high" : "system")} />
    <div class="row"><span class="grow">기본 설정으로 되돌리기</span><button class="btn" type="button" onclick={() => act(async () => { for (const [key, value] of Object.entries(DEFAULT_SETTINGS) as [keyof Settings, string][]) s = await call("settings.set", { key, value }); })}>되돌리기</button></div>
  </div>
{/if}

<style>
  .picks { display: block; padding: 12px; } .letters button:nth-child(2) { font-size: 1.2em; } .letters button:nth-child(3) { font-size: 1.42em; }
  .swatch { width: 42px; height: 42px; display: grid; place-items: center; border-radius: 12px; }
</style>
