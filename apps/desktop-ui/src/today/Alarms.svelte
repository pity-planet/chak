<script lang="ts">
  import { alarmSentence } from "./alarms";
  /** Alarms: what rings now, what comes next, the list, and a new one. The same in the card and in the Dock's clock. */
  import { onMount } from "svelte";
  import { call, subscribe, type AlarmItem, type AlarmState } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import Pix from "../look/Pix.svelte";
  import { DAYS, repeats, turn, two, until } from "./alarms";
  import { dayName, live, today } from "./items";

  let { act, card = false, onmove }: { act: (work: () => Promise<string | void>) => Promise<void>; /** Its card already says which comes next. */ card?: boolean; onmove?: (by: number) => void } = $props();
  let alarms = $state<AlarmItem[]>([]);
  let now = $state(Date.now() / 1000);
  let s = $state<(AlarmState & { silent?: boolean }) | null>(null);
  let removed = $state<string | null>(null);
  let making = $state(false);
  const start = new Date();
  let hour = $state(start.getHours()), minute = $state(Math.ceil(start.getMinutes() / 5) * 5 % 60);
  let days = $state<boolean[]>(Array<boolean>(7).fill(false));
  let label = $state("");
  /** Only for one that rings on a certain day. */
  let date = $state("");
  let editing = $state<string | null>(null);
  live("alarm", (l) => (alarms = l.sort((a, b) => a.time.localeCompare(b.time))));
  onMount(() => {
    const load = () => void call("alarm.state", {}).then((v) => (s = v), () => {});
    load();
    const beat = setInterval(() => { if (!document.hidden) now = Date.now() / 1000; }, 15_000);
    const stop = subscribe(({ type, payload }) => { if (type === "control.changed") load(); else if (type === "alarm.changed") { s = payload as AlarmState; now = Date.now() / 1000; } }, load);
    return () => { clearInterval(beat); void stop.then((f) => f()); };
  });
  const body = (a: AlarmItem, change: Partial<AlarmItem> = {}) => { const b = { ...a, ...change }; return { time: b.time, label: b.label, weekdays: $state.snapshot(b.weekdays), on: b.on, ...(b.date && !b.weekdays.includes(true) && !(b.on && b.date < today()) ? { date: b.date } : {}) }; };
  /** When it rings, in a few words. */
  const rings = (a: AlarmItem) => (a.date && !a.weekdays.includes(true) ? dayName(a.date) : repeats(a.weekdays));
  const put = (a: AlarmItem, change: Partial<AlarmItem>) => act(async () => { await call("items.put", { kind: "alarm", id: a.id, body: body(a, change) }); });
  const save = () => act(async () => {
    await call("items.put", { kind: "alarm", id: editing, body: { time: `${two(hour)}:${two(minute)}`, label: label.trim(), weekdays: $state.snapshot(days), on: true, ...(date && !days.includes(true) ? { date } : {}) } });
    making = false; editing = null; label = date = "";
  });
  function edit(a: AlarmItem) { const [h, m] = a.time.split(":").map(Number); hour = h ?? 7; minute = m ?? 0; days = [...a.weekdays]; label = a.label; date = a.date && a.date >= today() ? a.date : ""; editing = a.id; making = true; }
  function begin() { const d = new Date(Date.now() + 5 * 60_000); hour = d.getHours(); minute = Math.floor(d.getMinutes() / 5) * 5; days = Array<boolean>(7).fill(false); label = date = ""; editing = null; making = true; }

  function step(part: "h" | "m", by: number) { if (part === "h") hour = turn(hour, by, 24); else minute = turn(minute, by, 60); onmove?.(by); }
  function key(e: KeyboardEvent, part: "h" | "m") {
    const by = { ArrowUp: 1, ArrowDown: -1, PageUp: part === "h" ? 6 : 10, PageDown: part === "h" ? -6 : -10 }[e.key];
    if (by) step(part, by);
    else if (/^\d$/.test(e.key)) { const n = (part === "h" ? hour : minute) % 10 * 10 + Number(e.key), top = part === "h" ? 24 : 60; const v = n < top ? n : Number(e.key); if (part === "h") hour = v; else minute = v; }
    else if (e.key === "Enter") void save();
    else return;
    e.preventDefault();
  }
  let rolled = 0;
  function wheel(e: WheelEvent, part: "h" | "m") { e.preventDefault(); rolled += e.deltaY; if (Math.abs(rolled) > 14) { step(part, rolled > 0 ? -1 : 1); rolled = 0; } }
  function grab(e: PointerEvent, part: "h" | "m") {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    let from = e.clientY;
    el.focus(); el.setPointerCapture(e.pointerId);
    const move = (p: PointerEvent) => { while (Math.abs(p.clientY - from) >= 9) { const by = p.clientY < from ? 1 : -1; step(part, by); from -= by * 9; } };
    el.addEventListener("pointermove", move);
    const end = () => el.removeEventListener("pointermove", move);
    el.addEventListener("pointerup", end, { once: true }); el.addEventListener("pointercancel", end, { once: true });
  }
</script>

<p class="next" id="awake" role="status">{#if s?.silent}소리가 꺼져 있습니다.{:else}컴퓨터가 잠자기 상태가 아닐 때만 울립니다.{/if}</p>
{#if s?.ringing}
  <div class="ringing" role="alert"><p><b>{s.ringing.time}</b><span>{alarmSentence(s.ringing)}</span></p>
    <button class="btn" type="button" onclick={() => act(async () => { await call("alarm.snooze", { token: s!.ringing!.token }); })}>5분 더</button><button class="btn strong" type="button" onclick={() => act(async () => { await call("alarm.stop", { token: s!.ringing!.token }); })}>확인</button></div>
{/if}
{#if making}
  <div class="new">
    <div class="time">{#each [["h", hour, 23, "시"], ["m", minute, 59, "분"]] as const as [part, value, max, name], i (part)}{#if i}<i aria-hidden="true">:</i>{/if}<span role="spinbutton" tabindex="0" aria-label={name} aria-valuemin="0" aria-valuemax={max} aria-valuenow={value} aria-valuetext={`${value}${name}`} onkeydown={(e) => key(e, part)} onwheel={(e) => wheel(e, part)} onpointerdown={(e) => grab(e, part)}>{two(value)}</span>{/each}</div>
    <div class="weekdays" role="group" aria-label="반복할 요일">{#each DAYS as d, i (d)}<button type="button" aria-pressed={days[i]} onclick={() => (days[i] = !days[i])}>{d}</button>{/each}</div>
    {#if date && !days.includes(true)}<div class="line"><input type="date" bind:value={date} min={today()} aria-label="울릴 날짜" /><button class="btn when" type="button" onclick={() => (date = "")}>날짜 제거</button></div>{/if}
    <input type="text" bind:value={label} maxlength="60" placeholder="이름" aria-label="알람 이름" onkeydown={(e) => { if (e.key === "Enter" && !e.isComposing) void save(); }} />
    <div class="line"><button class="btn" type="button" data-esc onclick={() => { making = false; editing = null; }}>취소</button><button class="btn strong" type="button" onclick={save}>저장</button></div>
  </div>
{:else}
  {#if !card && s?.next}<p class="next"><span class="spoken">다음 알람 </span>{until(s.next.at, now)}</p>{/if}
  {#if alarms.length}<div class="list">{#each alarms as a (a.id)}
    <div class={["alarm", { off: !a.on }]}><button class="what" type="button" aria-label={`${a.time} 알람 편집`} onclick={() => edit(a)}><b>{a.time}</b><small>{[rings(a), a.label].filter(Boolean).join(" · ")}</small></button>
      <Switch checked={a.on} label={`${a.time} 알람`} onchange={(on) => put(a, { on })} />
      <button class="x" type="button" aria-label={`${a.time} 알람 삭제`} title="삭제" onclick={() => act(async () => { await call("items.delete", { id: a.id }); removed = a.id; })}><Pix name="close" size={10} /></button></div>
  {/each}</div>{/if}
  <div class="line"><button class="btn strong" type="button" aria-describedby="awake" onclick={begin}>알람 추가</button>{#if removed}<button class="btn" type="button" onclick={() => act(async () => { if (removed) await call("items.restore", { id: removed }); removed = null; })}>삭제 취소</button>{/if}</div>
{/if}

<style>
  .next { font-size: 13px; color: var(--dim); } p { margin: 0; }
  .list { display: grid; gap: 6px; } .alarm { display: flex; align-items: center; gap: 8px; min-height: 52px; padding: 4px 8px 4px 14px; border-radius: 17px; background: var(--entry); }
  .what { flex: 1; min-width: 0; display: grid; padding: 0; border: 0; background: none; text-align: left; line-height: 1.15; } .what b { font-size: 23px; font-weight: 500; font-variant-numeric: tabular-nums; } .what small { overflow: hidden; font-size: 11.5px; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; } .off .what b { color: var(--dim); }
  .new { display: grid; gap: 12px; } .time { display: flex; justify-content: center; align-items: center; gap: 4px; } .time i { font-size: 44px; font-style: normal; opacity: 0.5; } .time span { min-width: 92px; padding: 2px 6px; border-radius: 18px; background: var(--entry); font-size: 58px; font-weight: 300; line-height: 1.12; text-align: center; font-variant-numeric: tabular-nums; cursor: ns-resize; touch-action: none; }
  input { width: 100%; }
  .line { position: relative; display: flex; gap: 8px; } .line .btn { flex: 1; min-height: 34px; } .line .when { flex: none; }
  .ringing { display: flex; align-items: center; gap: 6px; padding: 8px 8px 8px 16px; border-radius: 20px; background: var(--selected); color: var(--on-selected); } .ringing p { flex: 1; display: grid; line-height: 1.15; } .ringing b { font-size: 22px; } .ringing .btn { background: #8883; } .ringing .strong { background: var(--on-selected); color: var(--selected); }
</style>
