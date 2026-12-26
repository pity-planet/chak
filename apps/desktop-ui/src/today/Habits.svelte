<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { call, type HabitItem } from "../lib/api";
  import { dayAfter, live, today } from "./items";
  import Undo from "./Undo.svelte";
  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let items = $state<HabitItem[]>([]);
  let title = $state("");
  let days = $state([true, true, true, true, true, true, true]);
  let adding = $state(false);
  let gone = $state<string[]>([]);
  let editing = $state<HabitItem | null>(null);
  /** The days of this week up to today, to set right what was forgotten. */
  let done = $state<string[]>([]);
  const thisWeek = () => NAMES.map((n, i) => ({ n, day: dayAfter(i - weekday()) })).filter((d) => d.day <= today());
  const edit = (h: HabitItem) => { editing = h; done = [...h.done]; title = h.title; days = [...h.weekdays]; adding = true; };
  const finish = () => { void put(editing?.id ?? null, title.trim(), [...days], editing ? done : []); title = ""; days = days.map(() => true); editing = null; adding = false; };
  live("habit", (l) => (items = l));
  const NAMES = ["월", "화", "수", "목", "금", "토", "일"];
  const weekday = () => (new Date().getDay() + 6) % 7;
  const put = (id: string | null, title: string, weekdays: boolean[], done: string[]) => act(async () => { await call("items.put", { kind: "habit", id, body: { title, weekdays, done } }); });
  const toggle = (h: HabitItem) => { const t = today(); void put(h.id, h.title, h.weekdays, h.done.includes(t) ? h.done.filter((d) => d !== t) : [...h.done, t]); };
</script>

{#each items as h (h.id)}
  <div class="line">
    <label class={{ off: !h.weekdays[weekday()] }}><input type="checkbox" checked={h.doneToday} disabled={!h.weekdays[weekday()]} onchange={() => toggle(h)} /><span>{h.title}</span></label>
    <span class="week" role="img" aria-label={`이번 주 ${h.week.filter((d) => d).length}번`}>{#each h.week as d, i (i)}<i class={{ yes: d === true, rest: d === null }} title={NAMES[i]}></i>{/each}</span>
    <small>{h.streak}회 연속</small>
    <button class="x" type="button" aria-label={`${h.title} 편집`} onclick={() => edit(h)}><Pix name="pen" size={12} /></button>
    <button class="x" type="button" aria-label={`${h.title} 삭제`} onclick={() => act(async () => { await call("items.delete", { id: h.id }); gone = [h.id]; })}><Pix name="close" size={9} /></button>
  </div>
{/each}
{#if adding}
  <form onsubmit={(e) => { e.preventDefault(); finish(); }}>
    <input type="text" bind:value={title} maxlength="200" placeholder="습관 이름" aria-label="습관 이름" />
    <div class="weekdays" role="group" aria-label="반복할 요일">{#each NAMES as n, i (n)}<button type="button" aria-pressed={days[i]} onclick={() => (days[i] = !days[i])}>{n}</button>{/each}</div>
    {#if editing}<div class="line wrap" role="group" aria-label="이번 주에 완료한 날"><small class="grow">이번 주에 완료한 날</small>{#each thisWeek() as d (d.day)}<button class="btn" type="button" aria-pressed={done.includes(d.day)} onclick={() => (done = done.includes(d.day) ? done.filter((x) => x !== d.day) : [...done, d.day])}>{d.n}</button>{/each}</div>{/if}
    <div class="line two"><button class="btn" type="button" data-esc onclick={() => { adding = false; editing = null; title = ""; days = days.map(() => true); }}>취소</button><button class="btn strong" type="submit" disabled={!title.trim() || !days.includes(true)}>저장</button></div>
  </form>
{:else}<div class="line"><button class="btn" type="button" onclick={() => (adding = true)}>습관 추가</button><Undo bind:ids={gone} {act} /></div>{/if}

<style>
  .grow { flex: 1; } .wrap .btn { min-width: 32px; padding: 4px 8px; } .wrap [aria-pressed="true"] { background: var(--selected); color: var(--on-selected); font-weight: 650; }
  label { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 0; min-height: 34px; }
  .off { color: var(--dim); }
  .week { display: flex; gap: 3px; }
  .week i { width: 8px; height: 8px; border: 1px solid var(--dim); border-radius: 50%; }
  .week .yes { border-color: var(--lit); background: var(--lit); }
  .week .rest { opacity: 0.25; }
  small { min-width: 44px; text-align: right; font-variant-numeric: tabular-nums; }
  form { display: grid; gap: 8px; } .two > .btn { flex: 1; min-height: 34px; }
</style>
