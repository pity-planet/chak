<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { onMount } from "svelte";
  import { cityOf } from "./cities";
  import Places from "./Places.svelte";
  let now = $state(new Date());
  let zones = $state<string[]>(JSON.parse(localStorage.getItem("zones") ?? "[]"));
  onMount(() => { const t = setInterval(() => (now = new Date()), 10_000); return () => clearInterval(t); });
  const keep = (z: string[]) => { zones = z; localStorage.setItem("zones", JSON.stringify(z)); };
</script>

{#each zones as z (z)}<p class="line"><span class="grow">{cityOf(z)}</span><b>{now.toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit", hour12: false, timeZone: z })}</b><button class="x" type="button" aria-label={`${cityOf(z)} 삭제`} onclick={() => keep(zones.filter((x) => x !== z))}><Pix name="close" size={9} /></button></p>{/each}
{#if zones.length < 6}<Places none="도시 추가" label="다른 도시의 시간" onpick={(z) => { if (z) keep([...new Set([...zones, z])]); }} />{/if}

<style> .grow { flex: 1; } b { font-size: 17px; font-weight: 500; font-variant-numeric: tabular-nums; } </style>
