<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { call, type DayEvent, type TodayState } from "../lib/api";
  import { clock } from "../look/cards";
  import { dayName, today } from "./items";
  import { understand } from "./understand";
  import Undo from "./Undo.svelte";
  let { act, s, reload }: { act: (work: () => Promise<string | void>) => Promise<void>; s: TodayState; reload: () => Promise<void> } = $props();
  const blank = () => ({ title: "", day: today(), start: "", end: "" });
  let plan = $state(blank());
  /** Set by hand: then the words in the line change it no more. */
  let mine = $state(false);
  let editing = $state<string | null>(null);
  let gone = $state<string[]>([]);
  /** One of the calendar that was taken away: put back as a new one with the same words. */
  let lost = $state<DayEvent | null>(null);
  const at = (t: number | null) => (t === null ? "" : clock(new Date(t * 1000)));
  const days = $derived([...new Set(s.schedule.events.map((e) => e.day))].sort().map((day) => ({ day, events: s.schedule.events.filter((e) => e.day === day) })));
  /** What is written says when, as in the line on the first screen. */
  const meant = $derived.by(() => { const m = editing ? null : understand(plan.title, new Date()); return m?.kind === "event" ? m : null; });
  const ready = $derived(mine || editing || !meant ? { title: plan.title.trim(), day: plan.day, start: plan.start, end: plan.end } : { title: meant.title, day: meant.day, start: meant.start ?? "", end: meant.end ?? "" });
  function touch(change: Partial<typeof plan>) { plan = { ...plan, ...(mine ? {} : { day: ready.day, start: ready.start, end: ready.end }), ...change }; mine = true; }
  const leave = () => { plan = blank(); mine = false; editing = null; };
  function edit(e: DayEvent) { editing = e.uid; mine = true; plan = { title: e.title, day: e.day, start: at(e.startUnix), end: e.endUnix && e.endUnix !== e.startUnix ? at(e.endUnix) : "" }; setTimeout(() => document.querySelector<HTMLInputElement>(".new input")?.focus()); }
  const save = () => act(async () => {
    const r = ready, title = (mine && !editing && meant ? meant.title : r.title) || plan.title.trim();
    const body = { title, day: r.day, start: r.start || null, end: r.start ? r.end || null : null };
    if (editing) await call("items.put", { kind: "event", id: editing, body }); else await call("agenda.add", body);
    const shown = r.day <= (days.at(-1)?.day ?? today()); leave(); await reload();
    return shown ? undefined : `${dayName(r.day)}에 추가했습니다`;
  });
  const remove = (e: DayEvent) => act(async () => { await call("agenda.remove", { id: e.uid }); if (e.uid.startsWith("event-")) gone = [e.uid]; else lost = e; await reload(); });
  const back = () => act(async () => { const e = lost; lost = null; if (e) await call("agenda.add", { title: e.title, day: e.day, start: e.allDay ? null : at(e.startUnix), end: e.allDay || !e.endUnix || at(e.endUnix) < at(e.startUnix) ? null : at(e.endUnix) }); await reload(); });
</script>

<form class="new" onsubmit={(e) => { e.preventDefault(); void save(); }}>
  <div class="line"><input type="text" data-first bind:value={plan.title} maxlength="200" placeholder="내일 3시 회의" aria-label={editing ? "일정 이름" : "새 일정"} />{#if !editing}<button class="btn" type="submit" disabled={!ready.title || !ready.day}>추가</button>{/if}</div>
  {#if plan.title.trim()}<div class="line wrap when"><input type="date" value={ready.day} onchange={(e) => touch({ day: e.currentTarget.value })} aria-label="날짜" required /><input type="time" value={ready.start} onchange={(e) => touch({ start: e.currentTarget.value })} aria-label="시작 시간 (비워 두면 종일)" /><input type="time" value={ready.end} onchange={(e) => touch({ end: e.currentTarget.value })} disabled={!ready.start} aria-label="끝 시간" /></div>{/if}
  {#if editing}<div class="line two"><button class="btn" type="button" data-esc onclick={leave}>취소</button><button class="btn strong" type="submit" disabled={!ready.title || !ready.day}>저장</button></div>{/if}
</form>
{#each days as g (g.day)}
  <h3>{dayName(g.day)}</h3>
  {#each g.events as e, i (`${e.uid}-${i}`)}
    <p class="line"><span class="time">{e.allDay ? "종일" : at(e.startUnix)}{#if !e.allDay && e.endUnix && e.endUnix !== e.startUnix}<small>{at(e.endUnix)}</small>{/if}</span><span class="grow">{e.title}{#if e.location}<small>{e.location}</small>{/if}</span>
      {#if e.uid.startsWith("event-")}<button class="x" type="button" aria-label={`${e.title} 편집`} title="편집" onclick={() => edit(e)}><Pix name="pen" size={12} /></button>{:else if e.uid.startsWith("mac-")}<button class="x" type="button" aria-label={`${e.title}, 캘린더에서 보기`} title="캘린더에서 보기" onclick={() => act(async () => { await call("apps.launch", { id: "com.apple.iCal" }); })}><Pix name="out" size={12} /></button>{/if}
      {#if e.own}<button class="x" type="button" aria-label={`${e.title} 삭제`} title="삭제" onclick={() => remove(e)}><Pix name="close" size={9} /></button>{/if}</p>
  {/each}
{:else}<p class="dim">일주일 동안 일정이 없습니다</p>{/each}
{#each s.schedule.unreadable as name (name)}<p class="bad">{name === "맥 캘린더" ? "맥 캘린더를 읽지 못했습니다" : `‘${name}’ 파일을 읽지 못했습니다`}</p>{/each}
{#if gone.length || lost}<div class="line"><Undo bind:ids={gone} {act} />{#if lost}<button class="btn" type="button" onclick={back}>삭제 취소</button>{/if}</div>{/if}

<style>
  .time { min-width: 48px; font-variant-numeric: tabular-nums; } .grow { flex: 1; min-width: 0; } small { display: block; } .when input { flex: 1; } p.line { min-height: 32px; }
  .new { display: grid; gap: 8px; } .bad { color: var(--bad); } .two > .btn { flex: 1; min-height: 34px; }
</style>
