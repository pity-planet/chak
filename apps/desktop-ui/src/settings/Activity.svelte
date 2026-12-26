<script lang="ts">
  /** What the app has done, in plain words. */
  import { onMount } from "svelte";
  import { call, type LedgerRow } from "../lib/api";
  import { deed, ending } from "../lib/deeds";
  import State from "../lib/State.svelte";
  import Twice from "../lib/Twice.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  let rows = $state<LedgerRow[]>([]);
  /** Housekeeping, such as looking up a state, stays out of the way until it is asked for. */
  let small = $state(false);
  const listed = $derived(small ? rows : rows.filter((r) => deed(r.command)));
  const SOURCES: Record<string, string> = { "local-ui": "앱", hotkey: "단축키", workflow: "자동 실행", remote: "휴대폰" };
  onMount(() => {
    const load = () => act(async () => { rows = await call("activity.list", { limit: 500 }); });
    void load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  });
</script>

<div class="bar"><div class="seg" role="radiogroup" aria-label="보여 줄 기록"><button type="button" role="radio" aria-checked={!small} onclick={() => (small = false)}>주요 기록</button><button type="button" role="radio" aria-checked={small} onclick={() => (small = true)}>전체</button></div><span class="grow"></span>
  <Twice label="모두 삭제" ask="정말 삭제할까요?" disabled={!rows.length} onclick={() => act(async () => { await call("activity.clear", {}); rows = []; })} /></div>
{#if listed.length}
  <div class="group">
    <table>
      <thead class="spoken"><tr><th>시각</th><th>작업</th><th>실행한 곳</th><th>결과</th></tr></thead>
      <tbody>
        {#each listed as r, i (i)}
          <tr>
            <td>{new Date(r.at).toLocaleString("ko-KR", { month: "numeric", day: "numeric", hour: "numeric", minute: "2-digit" })}</td>
            <td title={`${r.command} · ${r.durationMs}ms`}>{deed(r.command) ?? r.command}</td>
            <td>{SOURCES[r.source] ?? r.source}</td>
            <td><State tone={r.outcome === "ok" ? "good" : "bad"} text={ending(r.outcome)} /></td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{:else}<p class="dim">아직 기록이 없습니다</p>{/if}

<style>
  .bar { display: flex; align-items: center; gap: 16px; margin-bottom: 12px; } .grow { flex: 1; }
  table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; } td { padding: 7px 14px; text-align: left; } tbody tr + tr { border-top: 1px solid var(--line); }
</style>
