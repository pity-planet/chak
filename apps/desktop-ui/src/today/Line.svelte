<script lang="ts">
  /** One line to write anything in. It says what it will become while it is written, Enter does it, and it can be taken back. */
  import { onDestroy } from "svelte";
  import { call, CommandError, type TimerView, type TodayState } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import { understand, type Meant } from "./understand";
  import { words, type Words } from "./words";

  let { act, agenda, timer, take }: {
    act: (work: () => Promise<string | void>) => Promise<void>; agenda: TodayState["agenda"];
    timer: TimerView | null; take: (v: TimerView) => void;
  } = $props();
  let text = $state("");
  let result = $state<{ of: string; shown: string } | null>(null);
  let done = $state<{ words: Words; back: () => Promise<unknown> } | null>(null);
  let busy = false, forget = 0;
  const goes = $derived({ calendar: agenda.calendar === "on", reminders: agenda.reminders === "on" });
  const meant = $derived(understand(text, new Date()));
  const shown = $derived(meant && words(meant, goes));
  const runs = $derived(!!timer && (timer.phase === "running" || timer.phase === "paused"));
  onDestroy(() => clearTimeout(forget));

  $effect(() => {
    if (meant?.kind !== "sum") { result = null; return; }
    const of = meant.text;
    void call("calc.run", { text: of }).then((r) => { if (meant.kind === "sum" && meant.text === of) result = { of, shown: `${r.value}${r.unit ? ` ${r.unit}` : ""}` }; }, () => { if (meant.kind === "sum" && meant.text === of) result = null; });
  });

  /** Puts it where it belongs and tells how to take it back. */
  async function make(m: Exclude<Meant, { kind: "sum" | "unfinished" }>): Promise<() => Promise<unknown>> {
    const item = async (kind: "alarm" | "check" | "habit" | "day" | "note", body: Record<string, unknown>) => { const id = await call("items.put", { kind, id: null, body }); return () => call("items.delete", { id }); };
    switch (m.kind) {
      case "pomodoro": {
        const before = await call("pomodoro.control", {action:"view"});
        await call("pomodoro.control", {action:"start"});
        return () => before.until ? Promise.resolve() : call("pomodoro.control", {action:before.paused ? "toggle" : "reset"});
      }
      case "timer": {
        const was = timer;
        take(await call("timer.start", { plan: m.plan }));
        return async () => {
          // One that was running goes on with what it had left.
          const left = was?.remaining, kind = was?.plan?.kind;
          take(runsOn(was) && left && kind === "countdown" ? await call("timer.start", { plan: { kind, seconds: Math.max(1, left) } }) : await call("timer.reset", {}));
        };
      }
      case "event": { const { id } = await call("agenda.add", { title: m.title, day: m.day, start: m.start, end: m.end }); return () => call("agenda.remove", { id }); }
      case "check": {
        if (!goes.reminders) return item("check", { title: m.title, done: false, ...(m.due ? { due: m.due } : {}) });
        const id = await call("reminders.add", { title: m.title, day: m.due, time: null });
        return () => call("reminders.remove", { id });
      }
      case "alarm": return item("alarm", { time: m.time, label: m.label, weekdays: m.weekdays, on: true, ...(m.date ? { date: m.date } : {}) });
      case "habit": return item("habit", { title: m.title, weekdays: m.weekdays, done: [] });
      case "day": return item("day", { title: m.title, date: m.date, repeat: m.repeat });
      case "note": return item("note", { text: m.text });
    }
  }
  const runsOn = (v: TimerView | null) => v?.phase === "running" || v?.phase === "paused";
  function enter() {
    // Read anew: the minute may have changed since the last key.
    const m = understand(text, new Date());
    if (!m || busy || m.kind === "unfinished") return;
    if (m.kind === "sum") { if (result) { text = result.shown.replaceAll(",", ""); result = null; } return; }
    busy = true;
    void act(async () => {
      const w = words(m, goes), back = await make(m);
      text = ""; done = { words: w, back };
      clearTimeout(forget); forget = window.setTimeout(() => (done = null), 12_000);
    }).finally(() => (busy = false));
  }
  const undo = () => { const d = done; done = null; if (d) void act(async () => { try { await d.back(); } catch (e) { if (!(e instanceof CommandError && e.code === "NotFound")) throw e; } }); };
</script>

<form class="say" onsubmit={(e) => { e.preventDefault(); enter(); }}>
  <input id="say" type="text" bind:value={text} maxlength="300" placeholder="내일 3시 회의, 우유 사기, 10분" aria-label="빠른 추가" aria-describedby="meant" spellcheck="false" autocomplete="off"
    oninput={() => (done = null)} onkeydown={(e) => { if (e.key === "Escape" && text && !e.isComposing) { e.preventDefault(); e.stopPropagation(); text = ""; } }} />
  <button class="go" type="submit" aria-label="추가" title="추가" disabled={!meant || meant.kind === "unfinished" || (meant.kind === "sum" && !result)}><Pix name="up" size={12} /></button>
</form>
<div class={["meant", { on: !!shown || !!done }]} id="meant" role="status">
  {#if shown}
    <Pix name={shown.pic} size={13} />{#if meant?.kind === "sum"}<b>{result ? `= ${result.shown}` : "계산"}</b>{:else}<b>{shown.what}</b><span class="when">{shown.when}</span><span class="title">{meant?.kind === "timer" && runs ? "현재 타이머를 대신합니다" : shown.title}</span>{/if}
  {:else if done}
    <Pix name="ok" size={13} /><b>{done.words.what}</b><span class="when">{done.words.when}</span><span class="title">{done.words.title}</span><button class="btn" type="button" onclick={undo}>실행 취소</button>
  {/if}
</div>

<style>
  .say { position: relative; } .say input { width: 100%; min-height: 42px; padding: 0 48px 0 18px; border-radius: 21px; font-size: 14.5px; }
  .go { position: absolute; top: 5px; right: 5px; display: grid; place-items: center; width: 32px; height: 32px; padding: 0; border: 0; border-radius: 50%; background: var(--selected); color: var(--on-selected); transition: transform var(--press), opacity 120ms; } .go:disabled { opacity: 0; } .go:active { transform: scale(0.92); }
  .meant { display: none; align-items: center; gap: 7px; min-height: 34px; padding: 2px 4px 0 18px; font-size: 13px; } .meant.on { display: flex; } .meant b { flex: none; font-weight: 650; } .when { flex: none; }
  .title { flex: 1; min-width: 0; overflow: hidden; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; } .meant :global(svg) { flex: none; }
</style>
