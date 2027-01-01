<script lang="ts">
  /** The day in cards that are used where they stand: a timer starts with one press, a task is ticked off, music plays. A
      press on the head of a card opens it whole. */
  import { onMount } from "svelte";
  import Pomodoro from "../Pomodoro.svelte";
  import { call, subscribe, type Iphone, type NearState, type AmbientState, type HabitItem, type TimerPlan, type TimerView } from "../lib/api";
  import { clock, glance, NAMES, nextEvent, run, say, type CardId, type Facts } from "../look/cards";
  import Dots from "../look/Dots.svelte";
  import type { Name } from "../look/light";
  import { flow, light, push } from "../look/light.svelte";
  import Pix from "../look/Pix.svelte";
  import Level from "../shelf/Level.svelte";
  import { reason } from "../look/song";
  import { until } from "./alarms";
  import { coming, dayList, type Entry } from "./day";
  import { dayName, dayOf } from "./dates";
  import Line from "./Line.svelte";

  let { act, f, take, cards, wide = false, live, onopen }: {
    act: (work: () => Promise<string | void>) => Promise<void>; f: Facts; take: (v: TimerView) => void;
    /** Those the person wants, in their order. */ cards: readonly CardId[];
    /** In the settings window there is room for three side by side. */ wide?: boolean;
    live: boolean; onopen: (card: CardId) => void;
  } = $props();
  const list = $derived(dayList(f));
  const next = $derived(coming(list, f.now.getTime() / 1000));
  const w = $derived(f.weather?.weather ?? null);
  const secs = $derived(f.now.getTime() / 1000);
  /** What has nothing to show is a small sign and no empty card. */
  const FULL: Partial<Record<CardId, () => boolean>> = {
    pomodoro: () => true, timer: () => true, schedule: () => true, checks: () => true, notes: () => true, iphone: () => true,
    habits: () => due.length > 0, days: () => days.length > 0, alarm: () => !!f.alarm?.next,
  };
  const due = $derived(f.habits.filter((h) => h.week[(f.now.getDay() + 6) % 7] !== null));
  const days = $derived([...f.days].filter((d) => (d.left ?? -1) >= 0).sort((a, b) => (a.left ?? 0) - (b.left ?? 0)));
  const shown = $derived(cards.filter((id) => FULL[id]?.()));
  const signs = $derived(cards.filter((id) => !shown.includes(id)));

  // ---- the timer
  const goes = $derived(!!f.timer && f.timer.phase !== "idle");
  const rests = $derived(f.timer?.resting || f.timer?.plan?.kind === "break");
  const start = (plan: TimerPlan) => { flow(0, -1); void act(async () => { take(await call("timer.start", { plan })); }); };
  const step = (name: "timer.pause" | "timer.resume" | "timer.reset") => act(async () => { take(await call(name, {})); });

  // ---- tasks and habits
  const tasks = $derived(list.filter((e) => e.kind === "task"));
  const MOST = 4;
  let ticked = $state<Entry | null>(null);
  let forget = 0;
  const set = async (t: Entry, done: boolean) => {
    if (t.reminder) await call("reminders.tick", { id: t.reminder.id, done });
    else if (t.check) await call("items.put", { kind: "check", id: t.check.id, body: { title: t.check.title, done, ...(t.check.project ? { project: t.check.project } : {}), ...(t.check.due ? { due: t.check.due } : {}) } });
  };
  const tick = (t: Entry) => act(async () => { await set(t, true); ticked = t; clearTimeout(forget); forget = window.setTimeout(() => (ticked = null), 8000); });
  const habit = (h: HabitItem) => act(async () => { const t = dayOf(f.now); await call("items.put", { kind: "habit", id: h.id, body: { title: h.title, weekdays: h.weekdays, done: h.done.includes(t) ? h.done.filter((d) => d !== t) : [...h.done, t] } }); });
  const plans = $derived(list.filter((e) => e.kind === "event").slice(0, 4));

  // ---- iPhone
  let phone = $state.raw<Iphone | null>(null);
  let near = $state.raw<NearState | null>(null);
  $effect(() => {
    if (!live || !cards.includes("iphone")) return;
    const read = () => {
      void call("iphone.get", {}).then(v => phone = v, () => {});
      void call("near.get", {}).then(v => near = v, () => {});
    };
    read();
    const stop = subscribe(({ type, payload }) => {
      if (type === "iphone.changed") phone = payload as Iphone;
      if (type === "near.changed") near = payload as NearState;
    }, read);
    return () => void stop.then(off => off());
  });
  const connect = () => act(async () => {
    if (phone?.seen) await call("iphone.disconnect", {});
    else if (near?.paired) await call("iphone.open", {});
    else await call("surface.show", { page: "iphone" });
  });

  // ---- music
  let m = $state.raw<AmbientState | null>(null);
  let busy = $state(false), said = $state("");
  const song = $derived(m?.track?.title ? m.track : null);
  const plays = $derived(m?.track?.state === "playing");
  onMount(() => {
    const load = async () => {
      // Not asked for where the function is off: that would be a refused command in the log each time.
      try { m = (await call("modules.list", {})).some((x) => x.id === "media" && x.enabled) ? await call("media.status", {}) : null; } catch { m = null; }
    };
    void load();
    const stop = subscribe(({ type, payload }) => { if (type === "ambient.changed") m = { ...(payload as AmbientState), players: m?.players ?? [] }; else if (type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((off) => off());
  });
  async function music(e: MouseEvent, action: "previous" | "play_pause" | "next") {
    if (busy) return;
    push(e.currentTarget as HTMLElement, action === "previous" ? -700 : action === "next" ? 700 : 0, action === "play_pause" ? -500 : 0);
    [busy, said] = [true, ""];
    try { m = { ...(await call("media.control", { action })), players: m?.players ?? [] }; } catch (x) { said = reason(x); }
    busy = false;
  }
  const HUES: Partial<Record<CardId, Name>> = { timer: "ember", schedule: "rose", checks: "teal", notes: "sun", iphone: "sky", habits: "dusk", days: "lilac", alarm: "coral" };
  const hue = (id: CardId): Name => (id === "timer" && goes && rests ? "lime" : (HUES[id] ?? "ink"));
  /** Where the light of each stands: where there is something to see or to press. */
  const seat = (id: CardId) => () => ({ hue: hue(id), x: id === "days" ? 0.7 : 0.78, y: id === "timer" ? 0.9 : id === "notes" ? 0.9 : 0.16, rx: 1.15, ry: 1.1, rest: 0.44 });
  const hour = $derived((f.now.getHours() + f.now.getMinutes() / 60) / 24);
  function walk(e: KeyboardEvent) {
    const all = [...document.querySelectorAll<HTMLElement>(".signs button")], here = all.indexOf(e.currentTarget as HTMLElement);
    const to = all[here + ({ ArrowLeft: -1, ArrowRight: 1 }[e.key] ?? all.length)];
    if (!to) return;
    e.preventDefault(); e.stopPropagation(); to.focus();
  }
</script>

{#snippet head(id: CardId, right = "")}
  <button id={`w-${id}`} class="head" type="button" aria-label={say(glance(id, f))} onclick={() => id === "timer" && f.alarm?.ringing ? void call("alarm.stop", {token:f.alarm.ringing.token}) : onopen(id)}><b>{NAMES[id]}</b><span>{right}</span><Pix name="right" size={10} /></button>
{/snippet}

<div class={["day", { wide }]}>
  <section class="hero" aria-label="지금" {@attach light(() => ({ hue: "ink", x: 0.08 + 0.84 * hour, y: 0.2, rx: 0.95, ry: 1.3, rest: 0.46 }))}>
    <button class="hour" type="button" aria-label={`${clock(f.now)}, 시계 열기`} onclick={() => onopen("clock")}><Dots text={clock(f.now)} size={wide ? 64 : 48} /></button>
    <button class="sky" type="button" onclick={() => onopen("weather")}>{#if w}<b>{Math.round(w.temperature)}°</b><small>{w.rain !== null && w.rain >= 30 ? `비 ${Math.round(w.rain)}%` : w.sky}</small>{:else}<Pix name="weather" size={20} /><small>날씨 켜기</small>{/if}</button>
    <p><span>{f.now.toLocaleDateString("ko-KR", { month: "long", day: "numeric", weekday: "long" })}</span>{#if next}<button type="button" onclick={() => onopen(next.kind === "alarm" ? "alarm" : next.kind === "task" ? "checks" : "schedule")}><b>{next.title}</b> {next.note}</button>{/if}</p>
  </section>
  <div class="say"><Line {act} agenda={f.today.agenda} timer={f.timer} {take} /></div>

  {#each shown as id (id)}
    <section class={["card", id]} aria-label={NAMES[id]} {@attach light(seat(id))}>
      {#if id === "pomodoro"}
        {@render head(id)}
        <Pomodoro {act} compact />
      {:else if id === "timer"}
        <Level hue={hue(id)} phase={f.timer?.phase ?? "idle"} {live} />
        {@render head(id, goes ? (f.timer?.phase === "paused" ? "일시 정지" : f.timer?.phase === "complete" ? "끝났습니다" : rests ? "쉬는 시간" : "") : "")}
        {#if f.alarm?.ringing}
          <button class="btn strong" onclick={() => void call("alarm.stop",{token:f.alarm!.ringing!.token})}>확인</button>
          <button class="btn" onclick={() => void call("alarm.snooze",{token:f.alarm!.ringing!.token})}>5분 더</button>
        {:else if goes}
          <p class="figure" role="timer"><Dots text={f.timer?.phase === "complete" ? "00:00" : run(f.timerSeconds)} size={wide ? 44 : 38} /></p>
          <div class="keys">
            {#if f.timer?.phase === "running"}<button type="button" aria-label="일시 정지" onclick={() => step("timer.pause")}><Pix name="pause" size={13} /></button>{:else if f.timer?.phase === "paused"}<button type="button" aria-label="계속" onclick={() => step("timer.resume")}><Pix name="play" size={13} /></button>{/if}
            <button type="button" aria-label={f.timer?.phase === "complete" ? "닫기" : "종료"} onclick={() => step("timer.reset")}><Pix name="close" size={12} /></button>
          </div>
        {:else}
          <div class="minutes">{#each [5, 10, 25, 50] as n (n)}<button type="button" aria-label={`${n}분 타이머 시작`} onclick={() => start({ kind: "countdown", seconds: n * 60 })}>{n}분</button>{/each}</div>
        {/if}
      {:else if id === "schedule"}
        {@render head(id)}
        <ul>{#each plans as e (e.key)}<li><b class="time">{e.time}</b><span>{e.title}</span></li>{:else}<li class="none">남은 일정이 없습니다</li>{/each}</ul>
        {#if plans.length && nextEvent(f)}<small class="foot">{plans[0]?.note}</small>{/if}
      {:else if id === "checks"}
        {@render head(id, tasks.length ? String(tasks.length) : "")}
        <ul>{#each tasks.slice(0, ticked ? MOST - 1 : MOST) as e (e.key)}<li><label><input type="checkbox" checked={false} onchange={() => tick(e)} /><span>{e.title}</span></label></li>{:else}{#if !ticked}<li class="none">할 일이 없습니다</li>{/if}{/each}
          {#if ticked}<li class="done"><span>{ticked.title}</span><button type="button" onclick={() => { const t = ticked; ticked = null; if (t) void act(() => set(t, false)); }}>취소</button></li>{/if}</ul>
      {:else if id === "iphone"}
        <button class="handset" id="w-iphone" type="button" disabled={!near || !phone} onclick={connect}>
          <span class="head"><b>아이폰</b><span>{near?.paired && (!near.phones?.length || near.phones.length === 1 || near.phones[0]?.[1] === phone?.name) && phone?.battery != null ? phone.battery + "%" : ""}</span><Pix name="phone" size={14} /></span>
          <span class="note">{phone?.seen ? "연결 끊기" : near?.paired ? near.phones?.[0]?.[1] || phone?.name || "아이폰 열기" : "연결"}</span>
        </button>
      {:else if id === "notes"}
        {@render head(id)}
        <button class="note" type="button" tabindex="-1" aria-hidden="true" onclick={() => onopen("notes")}><span>{f.notes[0]?.text.trim() || "여기를 눌러 적으세요"}</span></button>
      {:else if id === "habits"}
        {@render head(id, `${due.filter((h) => h.doneToday).length}/${due.length}`)}
        <ul>{#each due.slice(0, 4) as h (h.id)}<li><label><input type="checkbox" checked={h.doneToday} onchange={() => habit(h)} /><span>{h.title}</span></label></li>{/each}</ul>
      {:else if id === "days"}
        {@render head(id)}
        <p class="figure"><Dots text={days[0]?.left ? `D-${days[0].left}` : "D-0"} size={wide ? 40 : 34} /></p>
        <small class="foot">{days[0]?.title}</small>
      {:else if id === "alarm" && f.alarm?.next}
        {@render head(id)}
        <p class="figure"><Dots text={clock(new Date(f.alarm.next.at * 1000))} size={wide ? 40 : 34} /></p>
        <small class="foot">{f.alarm.next.label || dayName(dayOf(new Date(f.alarm.next.at * 1000)))} · {until(f.alarm.next.at, secs)}</small>
      {/if}
    </section>
    {#if m && id === shown[0]}
      <section class={["card", "music", { plays }]} aria-label="음악" {@attach light(() => ({ hue: "rose", x: 0.2, y: 0.2, rx: 1.15, ry: 1.1, rest: plays ? 0.52 : 0.4 }))}>
        <div class="song">{#if m.cover}<img src={m.cover} alt="" />{:else}<span class="no" aria-hidden="true"><Pix name="music" size={20} /></span>{/if}<p><b>{song?.title ?? "음악"}</b><small>{said || (busy && !plays ? "음악 앱을 여는 중" : (song?.artist ?? ""))}</small></p></div>
        <div class="keys"><button type="button" aria-label="이전 곡" disabled={!song} onclick={(e) => music(e, "previous")}><Pix name="back" size={13} /></button><button class="main" type="button" aria-label={plays ? "일시 정지" : "재생"} onclick={(e) => music(e, "play_pause")}><Pix name={plays ? "pause" : "play"} size={15} /></button><button type="button" aria-label="다음 곡" disabled={!song} onclick={(e) => music(e, "next")}><Pix name="next" size={13} /></button></div>
      </section>
    {/if}
  {/each}
</div>
{#if signs.length}
  <div class="signs" role="group" aria-label="도구">
    {#each signs as id (id)}{const g = $derived(glance(id, f))}<button id={`w-${id}`} type="button" aria-label={say(g)} onclick={() => onopen(id)} onkeydown={walk}><Pix name={g.pic} size={17} /><span>{NAMES[id]}</span></button>{/each}
  </div>
{/if}

<style>
  .day {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(180px, 100%), 1fr));
    gap: 9px;
  }
  .wide { gap: 11px; }
  .day > * { min-width: 0; }
  .head b { flex: none; white-space: nowrap; }
  .head span { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .figure :global(svg), .hour :global(svg) { max-width: 100%; height: auto; }
  .hero, .say { grid-column: 1 / -1; } button { color: inherit; border: 0; background: none; }
  .hero { display: grid; grid-template-columns: 1fr auto; align-items: end; gap: 10px 12px; padding: 18px 18px 14px; } .wide .hero { padding: 22px 24px 18px; }
  .hour { justify-self: start; padding: 0; } .sky { display: grid; justify-items: end; gap: 2px; padding: 0; line-height: 1.15; } .sky b { font-size: 27px; font-weight: 450; font-variant-numeric: tabular-nums; } .wide .sky b { font-size: 34px; } .sky small { font-size: 12px; }
  .hero p { grid-column: 1 / -1; display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 2px 14px; margin: 0; font-size: 13.5px; } .hero p button { min-width: 0; padding: 2px 0; font-size: 13.5px; } .hero p b { font-weight: 650; }
  .card { display: flex; flex-direction: column; min-height: 156px; padding: 4px 14px 12px; } .wide .card { min-height: 172px; }
  .card > * { position: relative; }
  .handset { display: flex; flex-direction: column; flex: 1; text-align: left; padding: 0; }
  .handset .head { align-self: stretch; margin: 0; padding: 0; }
  .handset .note { overflow-wrap: anywhere; }
  .head { display: flex; align-items: center; gap: 7px; min-height: 38px; margin: 0 -14px; padding: 0 14px; text-align: left; } .head b { font-size: 14px; font-weight: 700; } .head span { flex: 1; font-size: 12.5px; font-weight: 600; text-align: right; font-variant-numeric: tabular-nums; } .head :global(svg) { flex: none; opacity: 0.55; transition: translate 140ms, opacity 140ms; } .head:hover :global(svg) { translate: 2px 0; opacity: 1; }
  .figure { display: grid; flex: 1; place-items: center; margin: 0; } .foot { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .minutes { display: grid; flex: 1; grid-template-columns: 1fr 1fr; gap: 7px; padding: 2px 0 9px; } .minutes button { min-height: 34px; border-radius: 17px; background: #ffffff26; font-size: 16px; font-weight: 700; font-variant-numeric: tabular-nums; transition: background-color var(--press), transform var(--press); } .minutes button:hover { background: #fff; color: #0a0c11; } .minutes button:active { transform: scale(0.95); }
  .keys { display: flex; justify-content: center; gap: 10px; } .keys button { display: grid; place-items: center; width: 34px; height: 34px; padding: 0; border-radius: 50%; background: #ffffff26; transition: background-color var(--press), transform var(--press); } .keys button:hover:not(:disabled) { background: #ffffff45; } .keys button:active { transform: scale(0.92); } .keys button:disabled { opacity: 0.4; } .keys .main { width: 42px; height: 42px; margin: -4px 0; background: #fff; color: #0a0c11; }
  ul { display: grid; flex: 1; align-content: start; gap: 1px; margin: 0; padding: 0; list-style: none; font-size: 13.5px; } li { display: flex; align-items: center; gap: 8px; min-height: 27px; min-width: 0; } li span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } li label { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 0; min-height: 27px; } .time { flex: none; font-variant-numeric: tabular-nums; font-weight: 650; } .none { color: var(--dim); } .done { color: var(--dim); } .done span { text-decoration: line-through; } .done button { padding: 4px 9px; border-radius: 12px; background: #ffffff26; font-size: 12px; }
  .note { display: flex; flex: 1; align-items: flex-start; padding: 0; font: inherit; font-size: 13.5px; line-height: 1.45; text-align: left; } .note span { display: -webkit-box; overflow: hidden; white-space: pre-line; -webkit-box-orient: vertical; -webkit-line-clamp: 5; line-clamp: 5; }
  .music { justify-content: space-between; padding-top: 14px; } .song { display: flex; align-items: center; gap: 11px; min-width: 0; } .song img, .no { flex: none; width: 56px; height: 56px; border-radius: 12px; object-fit: cover; box-shadow: 0 6px 18px #0006; } .no { display: grid; place-items: center; background: #ffffff1f; box-shadow: none; } .song p { min-width: 0; margin: 0; } .song :is(b, small) { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; } .song b { font-size: 14px; font-weight: 700; line-height: 1.25; } .song small { margin-top: 3px; font-size: 12px; }
  .signs { display: flex; flex-wrap: wrap; justify-content: center; gap: 4px; margin-top: 10px; } .signs button { display: grid; gap: 6px; justify-items: center; min-width: 62px; padding: 9px 6px 7px; border-radius: 15px; font-size: 11.5px; } .signs button:hover { background: var(--hover); } .signs button:active { transform: scale(0.95); }
</style>
