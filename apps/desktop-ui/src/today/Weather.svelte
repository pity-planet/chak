<script lang="ts">
  import type { WeatherView } from "../lib/api";
  import { compass } from "../look/cards";
  import Viz from "../look/Viz.svelte";
  let { view: v, onset }: { view: WeatherView | null; onset: () => void } = $props();
  const deg = (n: number | null) => (n === null ? "–" : `${Math.round(n)}°`);
  const low = $derived(Math.min(...(v?.weather.hours ?? [0])));
</script>

{#if v}
  {const w = $derived(v.weather)}
  <div class="ends"><span>{w.sunrise ?? "–"}<small>일출</small></span><span class="end">{w.sunset ?? "–"}<small>일몰</small></span></div>
  <div class="two">
    <div><small>체감 온도</small><b>{deg(w.feelsLike)}</b><small>{w.humidity === null ? "" : `습도 ${Math.round(w.humidity)}%`}{w.rain === null ? "" : ` · 강수 확률 ${Math.round(w.rain)}%`}</small></div>
    <div><small>바람</small><b>{w.wind === null ? "–" : Math.round(w.wind)}<small> km/h</small></b><small>{w.windFrom === null ? "" : `${compass(w.windFrom)}풍`}</small></div>
  </div>
  {#if w.hours.length > 1}<div role="img" aria-label={`오늘 기온 ${deg(w.low)}에서 ${deg(w.high)}`}><Viz shape={{ kind: "bars", values: w.hours.map((h) => h - low + 1), now: new Date().getHours() }} /><p class="line"><small class="grow">0시</small><small>24시</small></p></div>{/if}
  <small>{new Date(w.atUnix * 1000).toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" })} 기준{v.old ? ", 업데이트하지 못했습니다" : ""} · Open-Meteo</small>
{:else}
  <div class="line"><span class="grow">도시를 고르면 날씨가 나타납니다</span><button class="btn strong" type="button" data-first onclick={onset}>고르기</button></div>
{/if}

<style>
  .ends { display: flex; justify-content: space-between; font-size: 17px; font-variant-numeric: tabular-nums; } .ends small, .two small { display: block; } .end { text-align: right; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; } .two > div { padding: 10px 12px; border-radius: 12px; background: var(--entry); } .two b { font-size: 28px; font-weight: 350; } .two b small { display: inline; }
  .grow { flex: 1; }
</style>
