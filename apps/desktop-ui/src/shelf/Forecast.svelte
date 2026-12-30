<script lang="ts">
  import { onMount } from "svelte";
  import { call, type WeatherView, type DayEvent } from "../lib/api";
  import { tomorrow, dayOf } from "../today/dates";

  let { tile }: { tile: "calendar" | "weather" } = $props();
  let date = $state(new Date());
  let chosen = $state<string | null>(null);
  const currentDay = $derived(dayOf(date));
  const selected = $derived(chosen ?? currentDay);
  const first = $derived(new Date(date.getFullYear(), date.getMonth(), 1));
  const count = $derived(new Date(date.getFullYear(), date.getMonth() + 1, 0).getDate());
  let events = $state.raw<DayEvent[]>([]);
  let view = $state.raw<WeatherView | null>(null);
  const weather = $derived(view?.weather);
  const degree = (n: number) => Math.round(n) + "°";
  let error = $state("");
  onMount(() => {
    const update = async () => {
      const now = new Date();
      date = now;
      try {
        if (tile === "calendar") {
          const month = new Date(now.getFullYear(), now.getMonth(), 1);
          const until = dayOf(new Date(now.getFullYear(), now.getMonth() + 1, 1));
          if (chosen && (chosen < dayOf(month) || chosen >= until)) chosen = null;
          events = (await call("focus.today", { today: dayOf(month), tomorrow: tomorrow(), until })).schedule.events;
        } else view = await call("weather.get", {});
        error = "";
      } catch { error = tile === "calendar" ? "일정을 불러오지 못했습니다." : "날씨를 불러오지 못했습니다."; }
    };
    const resume = () => { if (!document.hidden) void update(); };
    document.addEventListener("visibilitychange", resume);
    void update();
    const timer = setInterval(() => { if (!document.hidden) void update(); }, 60_000);
    return () => { clearInterval(timer); document.removeEventListener("visibilitychange", resume); };
  });
</script>

{#if error}<p role="status">{error}</p>
{:else if tile === "calendar"}
  <strong>{first.toLocaleDateString("ko-KR", { year: "numeric", month: "long" })}</strong>
  <div class="month">
    {#each "일월화수목금토" as label}<small>{label}</small>{/each}
    {#each Array(count) as _, i}
      {const key = $derived(dayOf(new Date(first.getFullYear(), first.getMonth(), i + 1)))}
      <button type="button" style:grid-column={i ? "auto" : first.getDay() + 1} aria-current={key === currentDay ? "date" : undefined} aria-pressed={selected === key} onclick={() => chosen = key}>{i + 1}{#if events.some(e => e.day === key)}<i></i>{/if}</button>
    {/each}
  </div>
  <div class="events">
    <b>{Number(selected.slice(-2))}일</b>
    {#each events.filter(e => e.day === selected) as e}
      <p><small>{e.startUnix && !e.allDay ? new Date(e.startUnix * 1000).toLocaleTimeString("ko-KR", {hour:"numeric",minute:"2-digit"}) : "종일"}</small>{e.title}</p>
    {:else}<p>일정이 없습니다.</p>{/each}
  </div>
{:else if weather}
  <strong>{weather.place} · {weather.sky} {degree(weather.temperature)}</strong>
  <div class="hours">
    {#each weather.hourly?.length ? weather.hourly : weather.hours.map((v, i): [string, number] => [currentDay + "T" + String(i).padStart(2, "0") + ":00", v]) as [time, temp]}
      <span><small>{time.slice(5,10)}</small>{time.slice(11,13)}시<b>{degree(temp)}</b></span>
    {/each}
  </div>
  {#each weather.forecast ?? [] as d}
    <p><small>{d.day.slice(5)}</small>{d.sky}<b>{degree(d.low)} – {degree(d.high)}</b></p>
  {/each}
  <small>{view?.old ? "마지막으로 받은 예보입니다. · " : ""}Open-Meteo</small>
{/if}
<style>
  strong { font-size: 20px; letter-spacing: -.035em; }
  .month { display: grid; grid-template-columns: repeat(7, 1fr); text-align: center; gap: 2px; }
  button { position: relative; border-radius: 12px; height: 32px; color: inherit; font: inherit; border: none; background: transparent; }
  button:hover, [aria-current] { background: #ffffff24; }
  [aria-pressed=true] { background: white; color: #222; }
  i { position: absolute; left: 50%; bottom: 3px; width: 3px; height: 3px; border-radius: 50%; background: currentColor; }
  .hours, .events { overflow: auto; scrollbar-width: thin; }
  .hours { flex-shrink: 0; display: flex; gap: 15px; padding: 6px 0; }
  span { display: grid; gap: 5px; text-align: center; flex: none; }
  p { display: flex; align-items: center; gap: 12px; font-size: 14px; margin: 0; padding: 5px 0; }
  p b { margin-left: auto; }
  small { opacity: .76; }
</style>
