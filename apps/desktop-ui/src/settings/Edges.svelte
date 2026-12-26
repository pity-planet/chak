<script lang="ts">
  /** What the pointer finds at the edges of the screen. */
  import { onMount } from "svelte";
  import { call, subscribe, type BarPrefs, type SlidePrefs } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import Mini, { type Scene } from "../look/Mini.svelte";
  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  const mac = navigator.userAgent.includes("Mac");
  let p = $state<SlidePrefs | null>(null), top = $state<BarPrefs["top"] | null>(null);
  onMount(() => {
    const load = () => { void call("slide.get", {}).then((v) => (p = v), () => {}); if (mac) void call("bar.get", {}).then((v) => (top = v.top), () => {}); };
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "slide.changed") p = payload as SlidePrefs; else if (type === "bar.changed") top = (payload as BarPrefs).top; }, load);
    return () => void stop.then((f) => f());
  });
  const set = (c: Partial<Omit<SlidePrefs, "floating">>) => act(async () => { p = await call("slide.set", c); });
  const HOW = [["push", "한 번 더 밀면"], ["touch", "닿으면 바로"], ["click", "클릭하면"]] as const;
  const TOP = [["now", "음악·타이머"], ["search", "검색"], ["notices", "알림 센터"], ["off", "사용 안 함"]] as const;
</script>

{#snippet sw(scene: Scene, name: string, checked: boolean, onchange: (on: boolean) => void, why = "")}
  <div class="row"><Mini of={scene} /><span class="grow">{name}{#if why}<span class="why" id={`edge-${scene}`}>{why}</span>{/if}</span><Switch {checked} label={name} {...why ? { describedby: `edge-${scene}` } : {}} {onchange} /></div>
{/snippet}

{#if p}
  {#if mac}
    <div class="group">
      <div class="row"><span class="grow">여는 방법<span class="why">{p.edgeCalls === "push" ? "가장자리에 닿으면 살짝 볼록해집니다. 그대로 한 번 더 밀면 열립니다." : p.edgeCalls === "touch" ? "지나가다 닿기만 해도 열립니다." : "가장자리를 클릭하면 열립니다."}</span></span><div class="seg" role="radiogroup" aria-label="여는 방법">{#each HOW as [id, name] (id)}<button type="button" role="radio" aria-checked={p.edgeCalls === id} onclick={() => set({ edgeCalls: id })}>{name}</button>{/each}</div></div>
    </div>
  {/if}
  <h2>무엇을 열까요</h2>
  <div class="group">
    {@render sw("edge", p.edgeOpensSlider ? "왼쪽은 밝기, 오른쪽은 음량" : "옆쪽 가장자리에서 옆 패널", p.edgeTrigger, (edgeTrigger) => set({ edgeTrigger }), "Slide Over에 넣은 앱이 있으면 그 앱이 먼저 나옵니다.")}
    {#if p.edgeTrigger}<div class="row"><span class="grow">옆쪽 가장자리</span><div class="seg" role="radiogroup" aria-label="옆쪽 가장자리">{#each [[false, "옆 패널"], [true, "음량·밝기"]] as const as [on, name] (name)}<button type="button" role="radio" aria-checked={p.edgeOpensSlider === on} onclick={() => set({ edgeOpensSlider: on })}>{name}</button>{/each}</div></div>{/if}
    {#if mac}
      {@render sw("corner", "위쪽 모서리에서 다이얼", p.cornerDial, (cornerDial) => set({ cornerDial }))}
      {#if top}<div class="row"><span class="grow">위쪽 가운데</span><div class="seg" role="radiogroup" aria-label="위쪽 가운데">{#each TOP as [id, name] (id)}<button type="button" role="radio" aria-checked={top === id} onclick={() => act(async () => { top = (await call("bar.set", { top: id })).top; })}>{name}</button>{/each}</div></div>{/if}
    {/if}
  </div>
  {#if mac}
    <h2>그 밖에</h2>
    <div class="group">
      {@render sw("right", "다른 곳을 누르면 Slide Over 넣기", p.overLeaves, (overLeaves) => set({ overLeaves }))}
      {@render sw("full", "전체 화면에서도 사용", p.overFullscreen, (overFullscreen) => set({ overFullscreen }))}
      {@render sw("screens", "연결된 모든 화면에서 사용", p.allDisplays, (allDisplays) => set({ allDisplays }))}
    </div>
  {/if}
{/if}

<style>.grow { flex: 1; }</style>
