<script lang="ts">
  /** Where the side panel hangs and how it stands there. */
  import type { SlidePrefs } from "../lib/api";
  import Pick from "../lib/Pick.svelte";
  import Mini from "../look/Mini.svelte";
  import type { Act } from "./index";
  import { mac, slidePrefs } from "./prefs.svelte";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  const prefs = slidePrefs(() => act);
  const p = $derived(prefs.now);
</script>

{#if p}
  <div class="group">
    <div class="row picks"><Pick label="패널 위치" value={p.edge} options={[["left", "왼쪽"], ["right", "오른쪽"]] as const} onpick={(edge) => prefs.set({ edge })}>{#snippet picture(id)}<Mini of={id} size={58} />{/snippet}</Pick></div>
    <label class="row"><Mini of="wide" /><span class="grow">패널 너비</span><input type="range" min="320" max="640" step="16" value={p.width} aria-label="패널 너비" aria-valuetext={`${Math.round((p.width - 320) / 3.2)}%`} onchange={(e) => prefs.set({ width: e.currentTarget.valueAsNumber })} /></label>
    <label class="row"><Mini of="screens" /><span class="grow">패널을 열 화면</span><select class="btn" value={p.monitor} onchange={(e) => prefs.set({ monitor: e.currentTarget.value as SlidePrefs["monitor"] })}><option value="pointer">마우스가 있는 화면</option><option value="window">현재 창이 있는 화면</option><option value="primary">주 화면</option></select></label>
    {#if mac}<Toggle of="full" name="전체 화면 앱 위에도 표시" checked={p.overFullscreen} onchange={(overFullscreen) => prefs.set({ overFullscreen })} />{/if}
    <Toggle name="고정" why="다른 곳을 눌러도 닫히지 않습니다." checked={p.pinned} onchange={(pinned) => prefs.set({ pinned })} />
    <Toggle name="별도 창으로 분리" checked={p.mode === "floating"} onchange={(on) => prefs.set({ mode: on ? "floating" : "docked" })} />
  </div>
{/if}

<style> .picks { display: block; padding: 12px; } </style>
