<script lang="ts">
  /** Everything that can be chosen for the page 오늘: its signs, the weather, the lists of the Mac, and what it counts. */
  import { onMount } from "svelte";
  import { call, subscribe, type AppInfo, type TodayState } from "../lib/api";
  import { NAMES, ROW, row, type CardId } from "../look/cards";
  import Pix from "../look/Pix.svelte";
  import Connect from "../today/Connect.svelte";
  import { today, tomorrow } from "../today/dates";
  import AppTime from "./AppTime.svelte";
  import Calendars from "./Calendars.svelte";
  import Guard from "./Guard.svelte";
  import type { Act } from "./index";
  import Place from "./Place.svelte";
  let { act }: { act: Act } = $props();
  let s = $state<TodayState | null>(null);
  let apps = $state<AppInfo[]>([]);
  let out = $state<{ card: string | null; size: number }>({ card: null, size: 1 });
  const load = async () => { s = await call("focus.today", { today: today(), tomorrow: tomorrow() }); };
  onMount(() => {
    void act(load);
    void call("apps.list", {}).then((l) => (apps = l), () => {});
    void call("pip.get", {}).then((p) => (out = p), () => {});
    const stop = subscribe(({ type, payload }) => { if (type === "agenda.changed" || type === "focus.changed") void load().catch(() => {}); else if (type === "pip.changed") out = payload as typeof out; }, () => void load().catch(() => {}));
    return () => void stop.then((f) => f());
  });
  const signs = $derived(s ? row(s.layout) : []);
  const keep = (ids: readonly CardId[]) => act(async () => { await call("focus.layout", { widgets: ids.map((id) => ({ id, size: "1x1" as const })) }); await load(); });
  const move = (i: number, by: number) => { const l = [...signs]; l.splice(i + by, 0, ...l.splice(i, 1)); void keep(l); };
  /** Cards that say something by themselves (pip.rs). */
  const FLOATS: readonly (readonly [string, string])[] = [...(["clock", "alarm", "weather", "schedule", "timer", "checks", "habits", "days", "battery", "usage"] as const).map((id) => [id, NAMES[id]] as const), ["agent", "AI 작업"]];
  const float = (change: { card?: string; size?: number }) => act(async () => { out = await call("pip.set", change); });
</script>

{#if s}
  <h2>카드</h2>
  <div class="group chips">
    <div>{#each signs as id, i (id)}<span class="chip"><button type="button" aria-label={`${NAMES[id]} 앞으로`} disabled={i === 0} onclick={() => move(i, -1)}><Pix name="left" size={10} /></button><span>{NAMES[id]}</span><button type="button" aria-label={`${NAMES[id]} 뒤로`} disabled={i === signs.length - 1} onclick={() => move(i, 1)}><Pix name="right" size={10} /></button><button type="button" aria-label={`${NAMES[id]} 숨기기`} onclick={() => keep(signs.filter((x) => x !== id))}><Pix name="close" size={8} /></button></span>{/each}</div>
    {#if signs.length < ROW.length}<div>{#each ROW.filter((id) => !signs.includes(id)) as id (id)}<button class="btn" type="button" onclick={() => keep([...signs, id])}>+ {NAMES[id]}</button>{/each}</div>{/if}
  </div>
  <Place {act} />
  <h2>일정과 할 일</h2>
  <div class="group">
    {#if s.agenda.calendar}<div class="row"><span class="grow">맥 캘린더</span><Connect what="calendar" state={s.agenda.calendar} {act} /></div>{/if}
    {#if s.agenda.reminders}<div class="row"><span class="grow">미리 알림</span><Connect what="reminders" state={s.agenda.reminders} {act} /></div>{/if}
    <Calendars {act} links={s.schedule.links} reload={load} />
    {#each s.schedule.calendars as c, i (i)}<div class="row"><span class="grow">{c}</span><button class="x" type="button" aria-label={`${c} 제거`} title="제거" onclick={() => act(async () => { await call("calendar.remove", { index: i }); await load(); })}><Pix name="close" size={11} /></button></div>{/each}
    <div class="row"><span class="grow">일정 파일<span class="why">다른 캘린더에서 내보낸 .ics 파일을 읽습니다.</span></span><button class="btn" type="button" onclick={() => act(async () => { await call("calendar.add", {}); await load(); })}>추가…</button></div>
  </div>
  <AppTime {act} {s} {apps} reload={load} />
  <Guard {act} {s} {apps} reload={load} />
    <h2>화면에 띄울 카드</h2>
    <div class="group">
      <div class="row"><span class="grow">화면에 띄울 카드</span><select class="btn" aria-label="화면에 띄울 카드" value={out.card ?? ""} onchange={(e) => float({ card: e.currentTarget.value })}><option value="">없음</option>{#each FLOATS as [id, name] (id)}<option value={id}>{name}</option>{/each}</select></div>
      {#if out.card}<div class="row"><span class="grow">크기</span><div class="seg" role="radiogroup" aria-label="카드 크기">{#each ["작게", "보통", "크게"] as name, i (name)}<button type="button" role="radio" aria-checked={out.size === i} onclick={() => float({ size: i })}>{name}</button>{/each}</div></div>{/if}
    </div>
{/if}

<style>
  .chips { display: grid; gap: 10px; padding: 14px; } .chips div { display: flex; flex-wrap: wrap; gap: 7px; }
  .chip { display: inline-flex; align-items: center; min-height: 32px; border-radius: 16px; background: color-mix(in srgb, var(--text), transparent 87%); } .chip button { display: grid; place-items: center; width: 28px; height: 32px; padding: 0; border: 0; background: none; } .chip button:disabled { opacity: 0.3; }
</style>
