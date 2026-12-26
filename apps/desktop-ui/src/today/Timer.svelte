<script lang="ts">
  import { call, type TimerPlan, type TimerView } from "../lib/api";
  let { act, timer, take }: { act: (work: () => Promise<string | void>) => Promise<void>; timer: TimerView | null; take: (v: TimerView) => void } = $props();
  let minutes = $state(10);
  const start = (plan: TimerPlan) => act(async () => { take(await call("timer.start", { plan })); });
  /** Five minutes more on top of what is left. */
  const more = $derived(timer?.plan?.kind === "countdown" || timer?.plan?.kind === "break" ? timer.plan.kind : null);
  const longer = (kind: "countdown" | "break") => act(async () => { const { remaining } = await call("timer.view", {}); take(await call("timer.start", { plan: { kind, seconds: Math.min(86_400, Math.ceil(remaining ?? 0) + 300) } })); });
  const step = (name: "timer.pause" | "timer.resume" | "timer.reset") => act(async () => { take(await call(name, {})); });
</script>

{#if timer && timer.phase !== "idle"}
  <div class="line middle">
    {#if timer.phase === "running"}<button class="btn" type="button" onclick={() => step("timer.pause")}>일시 정지</button>
    {:else if timer.phase === "paused"}<button class="btn" type="button" onclick={() => step("timer.resume")}>계속</button>{/if}
    {#if more}<button class="btn" type="button" onclick={() => longer(more)}>5분 더</button>{/if}
    <button class="btn" type="button" onclick={() => step("timer.reset")}>{timer.phase === "complete" ? "닫기" : "종료"}</button>
  </div>
{:else}
  <div class="line wrap middle">
    {#each [5, 10, 25, 45] as m (m)}<button class="btn" type="button" onclick={() => start({ kind: "countdown", seconds: m * 60 })}>{m}분</button>{/each}
    <button class="btn" type="button" onclick={() => start({ kind: "break", seconds: 600 })}>10분 휴식</button>
    <button class="btn" type="button" onclick={() => start({ kind: "stopwatch" })}>스톱워치</button>
    <button class="btn" type="button" onclick={() => start({ kind: "pomodoro", workSeconds: 1500, restSeconds: 300, rounds: 4 })}>25분 집중, 5분 휴식</button>
  </div>
  <form class="line middle" onsubmit={(e) => { e.preventDefault(); void start({ kind: "countdown", seconds: minutes * 60 }); }}>
    <input type="number" min="1" max="1440" step="1" bind:value={minutes} aria-label="분" /><span>분</span><button class="btn" type="submit" disabled={!(minutes >= 1 && minutes <= 1440)}>시작</button>
  </form>
{/if}

<style> .middle { justify-content: center; } input { width: 58px; text-align: center; } </style>
