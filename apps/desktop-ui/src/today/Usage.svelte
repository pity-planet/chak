<script lang="ts">
  /** Time in apps: today by the hour, longer spans by the day or month. */
  import { onMount } from "svelte";
  import { call, type TodayState, type UsageReport } from "../lib/api";
  import { span } from "../look/cards";
  import Viz from "../look/Viz.svelte";
  let { act, s, onset }: { act: (work: () => Promise<string | void>) => Promise<void>; s: TodayState; onset: () => void } = $props();
  const RANGES = [[1, "오늘"], [7, "7일"], [30, "30일"], [365, "1년"]] as const;
  let range = $state<number>(1);
  let r = $state<UsageReport | null>(null);
  const load = async () => { r = s.usageOn ? await call("usage.report", { days: range }) : null; };
  onMount(() => { void act(load); });
  const total = $derived(r?.days.reduce((n, d) => n + d.total, 0) ?? 0);
  const counted = $derived(r?.days.filter((d) => d.total > 0).length ?? 0);
  /** Hours for one day, days for a week or month, months for a year. */
  const bars = $derived.by((): { values: number[]; ends: [string, string] } => {
    if (!r) return { values: [], ends: ["", ""] };
    if (range === 1) return { values: Array.from({ length: 24 }, (_, i) => r?.days[0]?.hours[i] ?? 0), ends: ["0시", "24시"] };
    if (range < 100) return { values: r.days.map((d) => d.total), ends: [r.days[0]?.day.slice(5).replace("-", ".") ?? "", "오늘"] };
    const months = new Map<string, number>();
    for (const d of r.days) months.set(d.day.slice(0, 7), (months.get(d.day.slice(0, 7)) ?? 0) + d.total);
    return { values: [...months.values()], ends: [`${[...months.keys()][0]?.replace("-", ".") ?? ""}`, "이번 달"] };
  });
</script>

{#if s.usageOn && r}
  <div class="seg four" role="radiogroup" aria-label="기간">{#each RANGES as [d, name] (d)}<button type="button" role="radio" aria-checked={range === d} onclick={() => { range = d; void act(load); }}>{name}</button>{/each}</div>
  {#if range > 1}<p class="line sum"><b>{span(total)}</b><span class="grow"></span><small>하루 평균 {span(counted ? total / counted : 0)}</small></p>{/if}
  <div role="img" aria-label={`${RANGES.find(([d]) => d === range)?.[1]} 사용 시간 ${span(total)}`}><Viz tall shape={{ kind: "bars", values: bars.values, ...(range === 1 ? { now: new Date().getHours() } : { now: bars.values.length - 1 }) }} /><p class="line ends"><small>{bars.ends[0]}</small><span class="grow"></span><small>{bars.ends[1]}</small></p></div>
  {#each r.apps.slice(0, 8) as a (a.id)}<p class="app"><span>{a.name}</span><i style:--v={`${(a.seconds / Math.max(1, r?.apps[0]?.seconds ?? 1)) * 100}%`}></i><small>{span(a.seconds)}</small></p>
  {:else}<p class="dim">아직 기록이 없습니다</p>{/each}
{:else}<div class="line"><span class="grow">사용 시간 기록이 꺼져 있습니다</span><button class="btn strong" type="button" onclick={onset}>설정</button></div>{/if}

<style>
  .grow { flex: 1; min-width: 0; } .sum b { font-size: 26px; font-weight: 400; } .ends { margin-top: 4px; }
  .four { display: grid; grid-template-columns: repeat(4, 1fr); }
  .app { display: grid; grid-template-columns: 96px 1fr auto; align-items: center; gap: 10px; } .app span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .app i { height: 6px; border-radius: 3px; background: linear-gradient(90deg, var(--lit) var(--v), var(--line) var(--v)); }
</style>
