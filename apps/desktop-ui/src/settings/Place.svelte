<script lang="ts">
  /** The city the weather is asked for. Nothing is asked before one is chosen. */
  import { onMount } from "svelte";
  import { call } from "../lib/api";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  const NEAR = ["서울", "인천", "대전", "대구", "광주", "부산", "제주"];
  /** Null while it is off. */
  let place = $state<string | null>(null);
  let name = $state("");
  let busy = $state(false);
  onMount(() => void call("weather.get", {}).then((v) => (place = v?.weather.place ?? null), () => {}));
  const set = (n: string) => act(async () => { busy = true; try { place = (await call("weather.place", { name: n }))?.weather.place ?? null; name = ""; } finally { busy = false; } });
</script>

<h2>날씨</h2>
<div class="group">
  <div class="row"><span class="grow">{place ?? "꺼짐"}<span class="note">날씨를 받으려고 도시 위치를 Open-Meteo로 보냅니다</span></span>{#if place}<button class="btn" type="button" aria-label="날씨 끄기" disabled={busy} onclick={() => set("")}>끄기</button>{/if}</div>
  <div class="row near" role="group" aria-label="도시 선택">{#each NEAR as n (n)}<button class="btn" type="button" aria-pressed={place === n} disabled={busy} onclick={() => set(n)}>{n}</button>{/each}
    <form onsubmit={(e) => { e.preventDefault(); void set(name); }}><input type="text" bind:value={name} maxlength="60" placeholder="다른 도시" aria-label="도시" /><button class="btn" type="submit" disabled={busy || !name.trim()}>{busy ? "찾는 중" : "선택"}</button></form></div>
</div>

<style> .near { flex-wrap: wrap; gap: 6px; } .near [aria-pressed="true"] { background: var(--selected); color: var(--on-selected); font-weight: 650; } form { display: flex; flex: 1; gap: 6px; min-width: 190px; } input { flex: 1; } </style>
