<script lang="ts">
  /** Apps that ask for a number before they open. */
  import { call, type AppInfo, type TodayState } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act, s, apps, reload }: { act: Act; s: TodayState; apps: AppInfo[]; reload: () => Promise<void> } = $props();
  const set = (c: Partial<TodayState["guard"]>) => act(async () => { await call("guard.set", { ...s.guard, ...c }); await reload(); });
</script>

<h2>열기 전 확인</h2>
<div class="group">
  <Toggle name="열기 전 확인" note="고른 앱은 숫자를 입력해야 열립니다" checked={s.guard.on} onchange={(on) => set({ on })} />
  {#each s.guard.apps as [id, name] (id)}<div class="row"><span class="grow">{name}</span><button class="x" type="button" aria-label={`${name} 제거`} title="제거" onclick={() => set({ apps: s.guard.apps.filter(([x]) => x !== id) })}><Pix name="close" size={11} /></button></div>{/each}
  <div class="row"><span class="grow"></span>
    <select class="btn" aria-label="확인할 앱 추가" value="" onchange={(e) => { const a = apps.find((x) => x.id === e.currentTarget.value); e.currentTarget.value = ""; if (a) void set({ apps: [...s.guard.apps, [a.id, a.name]], ...(s.guard.apps.length ? {} : { on: true }) }); }}>
      <option value="">앱 추가</option>{#each apps as a (a.id)}{#if !s.guard.apps.some(([x]) => x === a.id)}<option value={a.id}>{a.name}</option>{/if}{/each}</select>
    <select class="btn" aria-label="다시 확인하기까지의 시간" value={String(s.guard.minutes)} onchange={(e) => set({ minutes: Number(e.currentTarget.value) })}>{#each [5, 10, 30, 60] as m (m)}<option value={String(m)}>{m}분 뒤 다시 확인</option>{/each}</select></div>
</div>
