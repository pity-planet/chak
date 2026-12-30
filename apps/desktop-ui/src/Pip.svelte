<script lang="ts">
  /** One card on its own, on top of everything. Moves by its face; the buttons show when the pointer is on it. */
  import { onMount } from "svelte";
  import { call, subscribe, type AgentSession, type AlarmItem, type AlarmState, type CheckItem, type DayItem, type HabitItem, type Reminder, type TimerView, type TodayState, type WeatherView } from "./lib/api";
  import Card from "./look/Card.svelte";
  import { liquid } from "./look/liquid";
  import { follow } from "./look/paint";
  import Pix from "./look/Pix.svelte";
  import { glance, NAMES, type CardId, type Facts, type Glance } from "./look/cards";
  import { today, tomorrow } from "./today/items";

  let p = $state<{ card: string | null; size: number; side?: "left" | "right" | null }>({ card: null, size: 1 });
  let now = $state(new Date());
  let day = $state<TodayState | null>(null);
  let weather = $state<WeatherView | null>(null);
  let checks = $state<CheckItem[]>([]);
  let reminders = $state<Reminder[]>([]);
  let habits = $state<HabitItem[]>([]);
  let days = $state<DayItem[]>([]);
  let timer = $state<TimerView | null>(null);
  let alarms = $state<AlarmItem[]>([]);
  let alarm = $state<AlarmState | null>(null);
  let agents = $state<AgentSession[]>([]);
  let heard = 0, leaving = 0;
  let ran = $state(0);
  const quiet = <T,>(work: Promise<T>, take: (v: T) => void) => void work.then(take, () => {});
  const takeTimer = (v: TimerView) => { timer = v; heard = performance.now(); ran = 0; };
  function load() {
    // Put away, or 오늘 is off: nobody asks.
    if (!p.card) return;
    now = new Date();
    const list = <K extends "check" | "habit" | "day" | "alarm">(kind: K) => call("items.list", { kind, today: today(), query: null });
    quiet(call("focus.today", { today: today(), tomorrow: tomorrow() }), (v) => { day = v; if (v.agenda.reminders === "on") quiet(call("reminders.list", {}), (r) => (reminders = r)); else reminders = []; });
    quiet(call("weather.get", {}), (v) => (weather = v));
    quiet(list("check"), (v) => (checks = v as CheckItem[]));
    quiet(list("habit"), (v) => (habits = v as HabitItem[]));
    quiet(list("day"), (v) => (days = v as DayItem[]));
    quiet(call("timer.view", {}), takeTimer);
    quiet(list("alarm"), (v) => (alarms = v as AlarmItem[]));
    quiet(call("alarm.state", {}), (v) => (alarm = v));
    quiet(call("agent.status", {}), (v) => (agents = v.sessions));
  }
  onMount(() => {
    quiet(call("pip.get", {}), (v) => { p = v; load(); });
    const off = follow(["palette", "contrast", "motion"]);
    const still = navigator.userAgent.includes("Mac") ? null : liquid(() => call("pip.flow", {}), "pip.flow");
    const stop = subscribe(({ type, payload }) => {
      // A card that is put away keeps its face until it is back in the edge.
      if (type === "pip.changed") { const next = payload as typeof p; clearTimeout(leaving); if (next.card) { p = next; load(); } else leaving = window.setTimeout(() => (p = next), 900); }
      else if (type === "timer.changed") takeTimer(payload as TimerView);
      else if (type === "alarm.changed") alarm = payload as AlarmState;
      else if (type === "agent.changed") agents = payload as AgentSession[];
      else if (type === "items.changed" || type === "modules.changed" || type === "agenda.changed") load();
    }, load);
    return () => { off(); still?.(); void stop.then((f) => f()); };
  });
  // Nothing ticks while no card is out.
  $effect(() => {
    if (!p.card) return;
    const second = setInterval(() => { now = new Date(); if (timer?.phase === "running") ran = (performance.now() - heard) / 1000; }, 1000);
    const minute = setInterval(load, 60_000);
    return () => { clearInterval(second); clearInterval(minute); };
  });
  const seconds = $derived(!timer || timer.phase === "idle" ? 0 : timer.remaining === null ? Math.floor(timer.elapsed + ran) : Math.max(0, Math.ceil(timer.remaining - ran)));
  const WORDS: Record<AgentSession["status"], string> = { started: "시작됨", working: "작업 중", waiting_for_approval: "승인 대기", waiting_for_input: "답변 대기", completed: "완료", failed: "실패", ended: "종료됨", unknown: "알 수 없음" };
  const g = $derived.by((): Glance | null => {
    if (p.card === "agent") { const a = agents[0]; return { name: "AI 작업", sub: a?.folder ?? "Claude Code", field: a?.status.startsWith("waiting") ? "ember" : "black", pic: "agent", words: a ? WORDS[a.status] : "작업 없음", foot: a?.tool ?? "" }; }
    if (!day || !p.card || !(p.card in NAMES)) return null;
    const facts: Facts = { now, today: day, weather, checks, reminders, habits, days, notes: [], pages: [], timer, timerSeconds: seconds, alarms, alarm };
    return glance(p.card as CardId, facts);
  });
  const FIGURE = [23, 38, 62];
</script>

<!-- The card is moved by dragging it; everything it can do has a button of its own. -->
<div class={["pip", `s${p.size}`, p.side]} role="group" aria-label={g?.name ?? "카드"} onpointerdown={(e) => { if (e.button === 0 && !(e.target as Element).closest("button")) quiet(call("pip.drag", {}), () => {}); }}>
  {#if g}<Card {g} size={FIGURE[p.size] ?? 38} />{/if}
  <div class="keys"><button type="button" aria-label="크기 바꾸기" title="크기" onclick={() => quiet(call("pip.set", { size: (p.size + 1) % 3 }), (v) => (p = v))}><Pix name="size" size={11} /></button><button type="button" aria-label="닫기" title="닫기" onclick={() => quiet(call("pip.set", { card: "" }), () => {})}><Pix name="close" size={11} /></button></div>
</div>

<style>
  :global(:root[data-page="pip"]), :global([data-page="pip"] :is(body, #app)) { background: transparent; }
  .pip { position: relative; height: 100vh; }
  /* On Windows the window has room above and below for the hollows. */
  :global(:root[data-liquid]) .pip:is(.left, .right) { height: calc(100vh - 2 * var(--end)); top: var(--end); } .pip :global(.card) { border-radius: var(--corner); }
  /* On the side of the screen it is one with the frame: no corner there, and as black as the frame. */
  .pip.left :global(.card) { border-radius: 0 var(--corner) var(--corner) 0; } .pip.right :global(.card) { border-radius: var(--corner) 0 0 var(--corner); } .pip:is(.left, .right)::before { content: ""; position: absolute; inset: calc(-1 * var(--end)) auto; left: 0; width: var(--end); pointer-events: none; background: radial-gradient(circle var(--end) at 100% 0, transparent calc(100% - 1px), #000 100%) top / 100% var(--end) no-repeat, radial-gradient(circle var(--end) at 100% 100%, transparent calc(100% - 1px), #000 100%) bottom / 100% var(--end) no-repeat; } .pip.right::before { left: auto; right: 0; transform: scaleX(-1); }
 .pip:is(.left, .right)::after { content: ""; position: absolute; inset: 0 auto 0 0; width: 26px; background: linear-gradient(to right, #000, #0000); pointer-events: none; } .pip.right::after { inset: 0 0 0 auto; transform: scaleX(-1); } .s0 :global(.card) { padding: 11px 12px 9px; } .s0 :global(header b) { font-size: 13px; } .s0 :global(header span), .s0 :global(footer) { font-size: 11px; }
  .keys { position: absolute; top: 8px; right: 8px; display: flex; gap: 4px; opacity: 0; transition: opacity 120ms; } .pip:hover .keys, .keys:focus-within { opacity: 1; }
  button { width: 24px; height: 24px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; background: #00000066; color: #fff; }
</style>
