<script lang="ts">
  /** Whether the time in apps is counted, for how long it is kept, and which apps are left out. */
  import { call, type AppInfo, type TodayState } from "../lib/api";
  import Twice from "../lib/Twice.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act, s, apps, reload }: { act: Act; s: TodayState; apps: AppInfo[]; reload: () => Promise<void> } = $props();
  const nameOf = (id: string) => apps.find((a) => a.id === id)?.name ?? id;
  const set = (c: Partial<{ on: boolean; excluded: string[]; keep: number }>) => act(async () => { await call("usage.set", { on: s.usageOn, excluded: $state.snapshot(s.excluded), keep: s.usageKeep, ...c }); await reload(); });
</script>

<h2>사용 시간</h2>
<div class="group">
  <Toggle name="사용 시간 기록" note="앱 이름과 시간만 이 컴퓨터에 저장합니다" checked={s.usageOn} onchange={(on) => set({ on })} />
  {#if s.usageOn}
    <label class="row"><span class="grow">보관 기간</span><select class="btn" value={String(s.usageKeep)} aria-label="보관 기간" onchange={(e) => set({ keep: Number(e.currentTarget.value) })}>{#each [30, 90, 366, 1096] as d (d)}<option value={String(d)}>{d === 366 ? "1년" : d === 1096 ? "3년" : `${d}일`}</option>{/each}</select></label>
    <div class="row"><span class="grow">기록하지 않을 앱</span><select class="btn" aria-label="기록하지 않을 앱 추가" value="" onchange={(e) => { const id = e.currentTarget.value; e.currentTarget.value = ""; if (id) void set({ excluded: [...s.excluded.filter((x) => x !== id), id] }); }}><option value="">앱 추가</option>{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select></div>
    {#each s.excluded as id (id)}<div class="row"><span class="grow">{nameOf(id)}</span><button class="x" type="button" aria-label={`${nameOf(id)} 다시 기록`} title="제거" onclick={() => set({ excluded: s.excluded.filter((x) => x !== id) })}><Pix name="close" size={11} /></button></div>{/each}
    <div class="row"><span class="grow">지금까지의 기록</span><Twice label="기록 삭제" ask="정말 삭제할까요?" onclick={() => act(async () => { await call("usage.clear", {}); return "삭제했습니다."; })} /></div>
  {/if}
</div>
