<script lang="ts">
  /** Page of the side panel: the timer, what coding agents are doing, and how much of their plans is used. */
  import { onMount } from "svelte";
  import { call, subscribe, type AgentSession, type AgentState, type TimerView, type AlarmState } from "./lib/api";
  import Dots from "./look/Dots.svelte";
  import { light, place } from "./look/light.svelte";
  import Viz from "./look/Viz.svelte";
  import Blank from "./look/Blank.svelte";
  import Spend from "./Spend.svelte";
  import Timer from "./today/Timer.svelte";

  let { act, onset }: { act: (work: () => Promise<string | void>) => Promise<void>; /** Opens the settings of this page. */ onset: () => void } = $props();
  let ringing = $state<AlarmState["ringing"]>(null);
  let timer = $state<TimerView | null>(null);
  let agents = $state<AgentState | null>(null);
  let elapsed = $state(0);
  /** When the last view arrived, so the display counts by itself between events. */
  let heard = 0;
  let clock = 0;

  function take(v: TimerView) {
    timer = v;
    heard = performance.now();
    run();
  }
  function run() {
    clearTimeout(clock);
    if (!timer) return;
    const since = timer.phase === "running" ? (performance.now() - heard) / 1000 : 0;
    elapsed = timer.elapsed + since;
    if (timer.phase === "running" && !document.hidden && visible) clock = window.setTimeout(run, 250);
  }
  let visible = true;

  const load = async () => {
    ringing = (await call("alarm.state", {})).ringing;
    take(await call("timer.view", {}));
    agents = await call("agent.status", {}).catch(() => null);
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "alarm.changed") ringing = (payload as AlarmState).ringing;
      else if (type === "timer.changed") take(payload as TimerView);
      else if (type === "agent.changed" && agents) agents.sessions = payload as AgentSession[];
      else if (type === "modules.changed") void load();
      else if (type === "slide.visibility") {
        visible = (payload as { visible: boolean }).visible;
        if (visible) void load();
        else clearTimeout(clock);
      }
    }, () => void load());
    return () => { clearTimeout(clock); void stop.then((f) => f()); };
  });

  let dial = $state<HTMLElement>();
  $effect(() => {
    const a = 2 * Math.PI * (total && left !== null ? left / total : 0), rest = timer?.resting;
    const b = dial?.getBoundingClientRect();
    if (b?.width) place({ hue: rest ? "lime" : "ember", x: 0.5 + 0.2 * Math.sin(a), y: (b.top + b.height * 0.44) / innerHeight - 0.09 * Math.cos(a), rx: 1.05, ry: 0.46, rest: 0.46 });
  });
  $effect(() => () => place(null));
  const total = $derived.by(() => {
    const p = timer?.plan;
    if (!p) return 0;
    if (p.kind === "countdown" || p.kind === "break") return p.seconds;
    return 0;
  });
  const left = $derived(timer?.remaining == null ? null : Math.max(0, timer.remaining - (elapsed - timer.elapsed)));
  const text = $derived.by(() => {
    const s = left === null ? Math.floor(elapsed) : Math.ceil(left);
    const pad = (n: number) => String(n).padStart(2, "0");
    return s >= 3600 ? `${Math.floor(s / 3600)}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}` : `${Math.floor(s / 60)}:${pad(s % 60)}`;
  });
  const caption = $derived.by(() => {
    if (!timer || timer.phase === "idle") return "";
    if (timer.phase === "complete") return "완료";
    const paused = timer.phase === "paused" ? " · 일시 정지" : "";
    if (timer.plan?.kind === "break") return `쉬는 시간${paused}`;
    return (timer.plan?.kind === "stopwatch" ? "스톱워치" : "진행 중") + paused;
  });

  const words: Record<AgentSession["status"], [string, "good" | "wait" | "bad" | "off"]> = {
    started: ["시작됨", "off"], working: ["작업 중", "good"], waiting_for_approval: ["승인 대기", "wait"],
    waiting_for_input: ["답변 대기", "wait"], completed: ["완료", "good"], failed: ["실패", "bad"], ended: ["종료됨", "off"], unknown: ["알 수 없음", "off"],
  };
  const ago = (s: number) => (s < 60 ? "방금" : s < 3600 ? `${Math.floor(s / 60)}분 전` : `${Math.floor(s / 3600)}시간 전`);
</script>

<section class="timer" aria-label="타이머" bind:this={dial}>
  <header><b>타이머</b><span role="status">{caption || "시작 전"}</span></header>
  <div class="face"><Viz shape={{ kind: "ring", at: total && left !== null ? left / total : timer && timer.phase !== "idle" ? (elapsed % 60) / 60 : 0 }} /><strong role="timer"><Dots text={text.padStart(5, "0")} size={48} label={text} /></strong></div>
  <div class="ways">
    {#if ringing}
      <button class="btn strong" onclick={()=>act(async()=>{await call("alarm.stop",{token:ringing!.token});})}>확인</button>
      <button class="btn" onclick={()=>act(async()=>{await call("alarm.snooze",{token:ringing!.token});})}>5분 더</button>
    {:else}
      <Timer {act} {timer} {take} />
    {/if}
  </div>
</section>

{#if agents}
  <section class="agents" aria-label="AI 작업" {@attach light("violet")}>
    {#each agents.sessions.slice(0, 3) as s (s.id)}
      <div class="agent"><span class={["six", { busy: s.status === "working" && !s.stale }]} aria-hidden="true">{#each { length: 6 } as _, i (i)}<i style:--i={i}></i>{/each}</span>
        <small>Claude Code</small><b>{s.stale ? `${words[s.status][0]} (오래된 정보)` : words[s.status][0]}</b><small>{[s.folder, s.tool, ago(s.secondsSinceNews)].filter(Boolean).join(" · ")}</small>
        {#if s.appId}<button class="btn" type="button" onclick={() => act(async () => { await call("agent.open", { id: s.id }); })}>열기</button>{/if}</div>
    {:else}<div class="agent"><span class="six" aria-hidden="true">{#each { length: 6 } as _, i (i)}<i></i>{/each}</span><small>AI 작업</small><b>{agents.connected ? "작업 없음" : "연결 안 됨"}</b></div>{/each}
  </section>
{/if}

{#if !agents}
  <Blank pic="usage" name="AI 사용량" hue="violet" note="Claude와 Codex를 얼마나 썼는지, 작업이 끝났는지 보여 줍니다" label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "agent", enabled: true }); await load(); })} />
{:else}
  <Spend {act} />
  <div class="end"><button class="btn" type="button" aria-label="AI 사용량 설정" onclick={onset}>설정</button></div>
{/if}

<style>
  .timer { display: grid; gap: 14px; padding: 6px 8px 14px; }
  .timer header { display: grid; } .timer header :is(b, span) { font-size: 19px; line-height: 1.2; } .timer header b { font-weight: 700; } .timer header span { color: var(--dim); font-weight: 550; }
  .face { position: relative; width: 218px; margin: 0 auto; } strong { position: absolute; inset: 0; display: grid; place-content: center; }
  .ways { display: grid; gap: 10px; } .ways :global(.line) { display: flex; align-items: center; gap: 8px; } .ways :global(.wrap) { flex-wrap: wrap; }
  .agents { display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 8px; margin: 8px 0; padding: 22px 14px; }
  .agent { display: grid; justify-items: center; gap: 3px; text-align: center; } .agent b { font-size: 19px; font-weight: 650; }
  .six { position: relative; width: 44px; height: 44px; margin-bottom: 8px; } .six i { position: absolute; left: 50%; top: 50%; width: 9px; height: 9px; margin: -4.5px; border-radius: 50%; background: currentColor; }
  .six i:nth-child(1) { transform: rotate(0deg) translateY(-16px); } .six i:nth-child(2) { transform: rotate(60deg) translateY(-16px); } .six i:nth-child(3) { transform: rotate(120deg) translateY(-16px); } .six i:nth-child(4) { transform: rotate(180deg) translateY(-16px); } .six i:nth-child(5) { transform: rotate(240deg) translateY(-16px); } .six i:nth-child(6) { transform: rotate(300deg) translateY(-16px); }
  .busy { animation: turn 2.4s steps(6) infinite; } .busy i { opacity: calc(0.2 + var(--i) * 0.16); } @keyframes turn { to { transform: rotate(360deg); } } @media (prefers-reduced-motion: reduce) { .busy { animation: none; } }
  :global(:root[data-motion="reduced"]) .busy { animation: none; }
  .end { display: flex; justify-content: center; padding: 4px; } small { display: block; color: var(--dim); font-size: 12px; }
</style>
