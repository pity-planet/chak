<script lang="ts">
  import Opening from "./Opening.svelte";
  import type { SlidePrefs } from "../lib/api";
  /** The taskbar of Windows: at which side it is and whether it hides. Always as the system says it is. */
  import { onMount } from "svelte";
  import { call, type Taskbar } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import EdgePick from "../lib/Pick.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  let b = $state<Taskbar | null>(null), busy = $state(false);
  const load = () => void call("taskbar.get", {}).then((v) => (b = v), () => {});
  let prefs = $state<SlidePrefs | null>(null);
  onMount(() => {
    load();
    void call("slide.get", {}).then((v) => (prefs = v), () => {});
  });
  const opening = (change: Partial<Pick<SlidePrefs, "edgeCalls" | "pushEffort">>) => act(async () => {
    prefs = await call("slide.set", change);
  });
  const set = async (to: { edge?: Taskbar["edge"]; hides?: boolean; thin?: boolean }) => { if (busy) return; busy = true; await act(async () => { b = await call("taskbar.set", to); }); busy = false; load(); };
  const EDGES = [["bottom", "아래"], ["left", "왼쪽"], ["top", "위"], ["right", "오른쪽"]] as const;
</script>

{#if b}
  <div class="group" inert={busy}>
    {#if b.moves}<div class="row picks"><span class="grow">위치</span><EdgePick label="작업 표시줄 위치" value={b.edge} options={EDGES} onpick={(edge) => set({ edge })}>{#snippet picture(id)}<span class={["screen", id]}><i></i></span>{/snippet}</EdgePick></div>
    {:else}<div class="row"><span class="grow">위치<span class="why">이 Windows 버전에서는 옮길 수 없습니다. Windows를 업데이트하면 나타납니다.</span></span></div>{/if}
    {#if b.edge === "left" || b.edge === "right"}<div class="row"><span class="grow">얇게<span class="why" id="why-thin">양옆 여백을 줄이고 날짜를 시계 아래에 세로로 적습니다.</span></span><Switch checked={b.thin} label="작업 표시줄 얇게" describedby="why-thin" onchange={(thin) => set({ thin })} /></div>{/if}
    <div class="row"><span class="grow">자동으로 숨기기<span class="why" id="why-hides">{b.edge === "bottom" ? "마우스를 아래쪽 끝으로 가져가면 나타납니다." : "이 앱이 켜져 있는 동안만 숨깁니다. 포인터가 벗어나면 0.4초 뒤에 숨습니다."}</span></span><Switch checked={b.hides} label="작업 표시줄 자동으로 숨기기" describedby="why-hides" onchange={(hides) => set({ hides })} /></div>
    {#if b.edge !== "bottom" && prefs}
      <Opening p={prefs} set={opening} />
    {/if}
  </div>
{/if}

<style>
  .screen { position: relative; width: 52px; height: 34px; border-radius: 6px; background: color-mix(in srgb, var(--text), transparent 78%); overflow: hidden; }
  i { position: absolute; background: var(--text); } .bottom i, .top i { inset-inline: 0; height: 6px; } .bottom i { bottom: 0; } .top i { top: 0; } .left i, .right i { inset-block: 0; width: 6px; } .left i { left: 0; } .right i { right: 0; }
</style>
