<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { call, type DayItem } from "../lib/api";
  import { cityOf, isZone } from "./cities";
  import { live, today } from "./items";
  import Places from "./Places.svelte";
  import Undo from "./Undo.svelte";
  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let items = $state<DayItem[]>([]);
  let adding = $state(false);
  let gone = $state<string[]>([]);
  let title = $state("");
  let date = $state(today());
  let repeat = $state<DayItem["repeat"]>("none");
  let id = $state<string | null>(null);
  let zone = $state("");
  /** Days left by the calendar of the place that was chosen, which may be a day ahead or behind. */
  function left(d: DayItem): number | undefined {
    if (!d.zone || !d.next || d.left === undefined) return d.left;
    const there = new Intl.DateTimeFormat("en-CA", { timeZone: d.zone }).format(new Date());
    return Math.round((Date.parse(`${d.next}T00:00Z`) - Date.parse(`${there}T00:00Z`)) / 86_400_000);
  }
  const edit = (d: DayItem) => { id = d.id; title = d.title; date = d.date; repeat = d.repeat; zone = d.zone ?? ""; adding = true; };
  const done = () => { id = null; title = ""; date = today(); repeat = "none"; zone = ""; adding = false; };
  live("day", (l) => (items = l));
  const count = (n: number | undefined) => (n === undefined ? "?" : n === 0 ? "오늘" : n > 0 ? `D-${n}` : `D+${-n}`);
</script>

{#each items as d (d.id)}
  <div class="line"><b class={{ now: left(d) === 0 }}>{count(left(d))}</b><span class="grow">{d.title}<small>{d.next ? new Date(`${d.next}T00:00`).toLocaleDateString("ko-KR", { month: "long", day: "numeric", weekday: "short" }) : d.date}{{ none: "", weekly: " · 매주", monthly: " · 매월", yearly: " · 매년" }[d.repeat]}{d.zone ? ` · ${cityOf(d.zone)}` : ""}</small></span>
    <button class="x" type="button" aria-label={`${d.title} 편집`} onclick={() => edit(d)}><Pix name="pen" size={12} /></button><button class="x" type="button" aria-label={`${d.title} 삭제`} onclick={() => act(async () => { await call("items.delete", { id: d.id }); gone = [d.id]; })}><Pix name="close" size={9} /></button></div>
{/each}
{#if adding}
  <form onsubmit={(e) => { e.preventDefault(); void act(async () => { await call("items.put", { kind: "day", id, body: { title: title.trim(), date, repeat, ...(isZone(zone) ? { zone } : {}) } }); done(); }); }}>
    <input type="text" bind:value={title} maxlength="200" placeholder="이름" aria-label="D-day 이름" />
    <div class="line"><input type="date" bind:value={date} aria-label="날짜" /><select class="btn" bind:value={repeat} aria-label="반복"><option value="none">한 번</option><option value="yearly">매년</option><option value="monthly">매월</option><option value="weekly">매주</option></select>
</div>
    <Places value={zone} none="현재 위치의 날짜 기준" label="날짜 기준 도시" onpick={(z) => (zone = z)} />
    <div class="line two"><button class="btn" type="button" data-esc onclick={done}>취소</button><button class="btn strong" type="submit" disabled={!title.trim() || !date}>저장</button></div>
  </form>
{:else}<div class="line"><button class="btn" type="button" onclick={() => (adding = true)}>D-day 추가</button><Undo bind:ids={gone} {act} /></div>{/if}

<style>
  b { min-width: 58px; font-size: 17px; font-weight: 500; font-variant-numeric: tabular-nums; }
  .now { color: var(--good); }
  .grow { flex: 1; min-width: 0; }
  small { display: block; }
  form { display: grid; gap: 8px; } .two > .btn { flex: 1; min-height: 34px; }
  input[type="date"] { flex: 1; }
</style>
