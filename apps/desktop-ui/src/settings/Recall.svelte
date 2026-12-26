<script lang="ts">
  /** What the memory of copies keeps, for how long, and from which apps it takes nothing. */
  import { onMount } from "svelte";
  import { call, subscribe, type AppInfo, type RecallState } from "../lib/api";
  import State from "../lib/State.svelte";
  import Switch from "../lib/Switch.svelte";
  import Twice from "../lib/Twice.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  let s = $state<RecallState | null>(null);
  let apps = $state<AppInfo[]>([]);
  /** What would be lost is asked for right where it was chosen. */
  let asking = $state<{ text: string; no: string; yes: string; go: () => Promise<void> } | null>(null);
  const load = async () => { s = await call("recall.status", {}); };
  onMount(() => {
    void act(load);
    void call("apps.list", {}).then((l) => (apps = l), () => {});
    const stop = subscribe(({ type }) => { if (type === "recall.changed") void load().catch(() => {}); }, () => void load().catch(() => {}));
    return () => void stop.then((f) => f());
  });
  const set = (c: Partial<RecallState["prefs"]>, sure = false): Promise<void> => act(async () => {
    if (!s) return;
    asking = null;
    if (!sure && ((c.days && c.days < s.prefs.days) || (c.megabytes && c.megabytes < s.prefs.megabytes))) {
      const { count } = await call("recall.preview_limit", { days: c.days ?? s.prefs.days, megabytes: c.megabytes ?? s.prefs.megabytes });
      if (count) { s = { ...s }; asking = { text: `복사 기록 ${count}개가 삭제됩니다`, no: "취소", yes: "삭제", go: () => set(c, true) }; return; }
    }
    s = await call("recall.set", { ...$state.snapshot(s.prefs), ...c });
    if (c.clipboard === false && s.count) asking = { text: `저장된 복사 기록 ${s.count}개도 삭제할까요?`, no: "유지", yes: "모두 삭제", go: () => act(async () => { asking = null; await call("recall.clear", {}); await load(); }) };
  });
  const size = (b: number) => (b < 1000 ? `${b}B` : b < 1_000_000 ? `${Math.round(b / 1000)}KB` : `${(b / 1_000_000).toFixed(1)}MB`);
</script>

{#if s}
  <div class="group">
    <div class="row"><span class="grow">복사한 내용 저장<span class="note">{s.count}개 · {size(s.bytes)}{s.leftOut ? ` · 민감한 내용 ${s.leftOut}개는 저장하지 않음` : ""}</span></span>{#if s.prefs.clipboard && !s.listening}<State tone="wait" text="멈춤" />{/if}<Switch checked={s.prefs.clipboard} label="복사한 내용 저장" onchange={(clipboard) => set({ clipboard })} /></div>
    {#if s.prefs.clipboard}<Toggle name="복사한 파일의 위치도 저장" checked={s.prefs.fileRefs} onchange={(fileRefs) => set({ fileRefs })} />{/if}
    <label class="row"><span class="grow">보관 기간</span><select class="btn" value={String(s.prefs.days)} onchange={(e) => set({ days: Number(e.currentTarget.value) })}>{#each [7, 30, 90, 365] as d (d)}<option value={String(d)}>{d}일</option>{/each}</select></label>
    <label class="row"><span class="grow">최대 크기</span><select class="btn" value={String(s.prefs.megabytes)} onchange={(e) => set({ megabytes: Number(e.currentTarget.value) })}>{#each [10, 50, 200, 1000] as m (m)}<option value={String(m)}>{m}MB</option>{/each}</select></label>
    {#if asking}<div class="row" role="alert"><span class="grow">{asking.text}</span><button class="btn" type="button" data-esc onclick={() => (asking = null)}>{asking.no}</button><button class="btn strong" type="button" onclick={asking.go}>{asking.yes}</button></div>{/if}
  </div>
  <h2>저장하지 않을 앱</h2>
  <div class="group">
    {#each s.prefs.excluded as [id, name] (id)}<div class="row"><span class="grow">{name}</span><button class="x" type="button" aria-label={`${name} 다시 저장`} title="제거" onclick={() => set({ excluded: s?.prefs.excluded.filter(([x]) => x !== id) ?? [] })}><Pix name="close" size={11} /></button></div>{/each}
    <div class="row"><span class="grow"></span><select class="btn" aria-label="저장하지 않을 앱 추가" value="" onchange={(e) => { const a = apps.find((x) => x.id === e.currentTarget.value); e.currentTarget.value = ""; if (a && s) void set({ excluded: [...s.prefs.excluded.filter(([x]) => x !== a.id), [a.id, a.name]] }); }}><option value="">앱 추가</option>{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select></div>
  </div>
  <h2>저장한 기록</h2>
  <div class="group">
    <div class="row"><span class="grow">파일 추가</span><button class="btn" type="button" onclick={() => act(async () => { const r = await call("recall.add_files", {}); return r.count ? `파일 ${r.count}개를 추가했습니다.` : ""; })}>선택…</button></div>
    <div class="row"><span class="grow">내보내기</span><button class="btn" type="button" onclick={() => act(async () => { const r = await call("recall.export", {}); return r.saved ? `${r.count}개를 내보냈습니다.` : ""; })}>내보내기…</button></div>
    <div class="row"><span class="grow">저장 위치 바꾸기</span><button class="btn" type="button" onclick={() => act(async () => ((await call("recall.migrate", {})) ? "저장 위치를 바꿨습니다." : ""))}>선택…</button></div>
    <div class="row"><span class="grow">검색 색인 다시 만들기<span class="why">검색 결과가 이상할 때만 누르세요.</span></span><button class="btn" type="button" onclick={() => act(async () => { await call("recall.rebuild", {}); return "다시 만들었습니다."; })}>다시 만들기</button></div>
    <div class="row"><span class="grow">모두 삭제</span><Twice label="삭제" ask="정말 모두 삭제할까요?" disabled={!s.count} onclick={() => act(async () => { await call("recall.clear", {}); await load(); })} /></div>
  </div>
{/if}
