<script lang="ts">
  /** The page 오늘, in the panel and as the first page of the settings window: the day in cards. Each opens to fill the page. */
  import { onMount, tick as drawn } from "svelte";
  import { call, subscribe, type AlarmItem, type AlarmState, type CheckItem, type DayItem, type HabitItem, type NoteItem, type PagerPage, type Reminder, type TimerView, type TodayState, type WeatherView } from "./lib/api";
  import Arc from "./look/Arc.svelte";
  import Bar from "./look/Bar.svelte";
  import Blank from "./look/Blank.svelte";
  import Card from "./look/Card.svelte";
  import { glance, NAMES, ROW, row, say, type CardId, type Facts, type Glance } from "./look/cards";
  import { seat } from "./look/hues";
  import { back } from "./look/alive";
  import { entry, flow, light, place } from "./look/light.svelte";
  import Pill from "./look/Pill.svelte";
  import Pix from "./look/Pix.svelte";
  import Alarms from "./today/Alarms.svelte";
  import Battery from "./today/Battery.svelte";
  import Calc from "./today/Calc.svelte";
  import Cards from "./today/Cards.svelte";
  import Checks from "./today/Checks.svelte";
  import Days from "./today/Days.svelte";
  import Habits from "./today/Habits.svelte";
  import { dayAfter, live, onDay, today, tomorrow } from "./today/items";
  import Notes from "./today/Notes.svelte";
  import Pager from "./today/Pager.svelte";
  import Schedule from "./today/Schedule.svelte";
  import Pomodoro from "./Pomodoro.svelte";
  import Timer from "./today/Timer.svelte";
  import Usage from "./today/Usage.svelte";
  import Weather from "./today/Weather.svelte";
  import Zones from "./today/Zones.svelte";

  let { act, menu = false, onmenu = () => {}, onset, wide = false }: { act: (work: () => Promise<string | void>) => Promise<void>; menu?: boolean; onmenu?: () => void; /** In the settings window. */ wide?: boolean; /** Opens the settings of this page. */ onset: () => void } = $props();

  let s = $state<TodayState | null>(null);
  /** Why there is nothing to show. */
  let trouble = $state("");
  let cards = $state<CardId[]>([...ROW]);
  let selected = $state<CardId | null>(null);
  let now = $state(new Date());
  let visible = $state(true);

  let weather = $state<WeatherView | null>(null);
  let checks = $state<CheckItem[]>([]);
  let reminders = $state<Reminder[]>([]);
  let sum = $state(localStorage.getItem("calc.last") ?? "");
  let habits = $state<HabitItem[]>([]);
  let days = $state<DayItem[]>([]);
  let notes = $state<NoteItem[]>([]);
  let pages = $state<PagerPage[]>([]);
  let timer = $state<TimerView | null>(null);
  let alarms = $state<AlarmItem[]>([]);
  let alarm = $state<AlarmState | null>(null);
  /** The card that stands on the screen by itself. */
  let out = $state<string | null>(null);
  let heard = 0;
  let ran = $state(0);
  live("check", (l) => (checks = l));
  live("habit", (l) => (habits = l));
  live("day", (l) => (days = l));
  live("note", (l) => (notes = l));
  const open = $derived(alarm?.ringing ? "alarm" : selected);
  /** The keyboard goes along: into the card that opens, and back to the one it came from. From card to card the dial keeps it. */
  function select(card: CardId | null) {
    if (alarm?.ringing) return;
    const from = selected;
    selected = card;
    if (!from === !card) return;
    void drawn().then(() => (card ? document.querySelector<HTMLElement>(".open") : (document.getElementById(`w-${from}`) ?? document.querySelector<HTMLElement>(".head")))?.focus({ preventScroll: !!card }))
      // What is there to be written in can be written in at once.
      .then(() => { if (card) document.querySelector<HTMLElement>(".open [data-first]")?.focus({ preventScroll: true }); });
    if (from === "calc") sum = localStorage.getItem("calc.last") ?? "";
  }
  live("alarm", (l) => (alarms = l));

  const take = (v: TimerView) => { timer = v; heard = performance.now(); ran = 0; };
  /** The widget Dock leaves word which card it wants to see. */
  const wished = () => { const c = localStorage.getItem("today.open"); if (c && c in NAMES) select(c as CardId); localStorage.removeItem("today.open"); memo(); };
  /** A corner of the trackpad asks for a new note. Windows has none, and says so. */
  let fresh = $state(false);
  const memo = () => void call("today.wish", {}).then((w) => { if (w.memo) { select("notes"); fresh = true; } }, () => {});
  let loaded = 0;
  const load = async () => {
    loaded = Date.now();
    try {
      s = await call("focus.today", { today: today(), tomorrow: tomorrow(), until: dayAfter(7) });
      trouble = "";
      cards = row(s.layout);
    } catch (e) {
      if (!s) trouble = e instanceof Error ? e.message : "읽지 못했습니다.";
      throw e;
    }
    const quiet = <T,>(p: Promise<T>, set: (v: T) => void) => void p.then(set, () => {});
    if (s.agenda.reminders === "on") quiet(call("reminders.list", {}), (v) => (reminders = v)); else reminders = [];
    quiet(call("weather.get", {}), (v) => (weather = v));
    quiet(call("pager.list", {}), (v) => (pages = v));
    quiet(call("timer.view", {}), take);
    const previous = alarm;
    quiet(call("alarm.state", {}), (v) => { if (alarm === previous) alarm = v; });
    quiet(call("pip.get", {}), (v) => (out = v.card));
  };
  /** Looks again without a word: what was just said about something else stays. */
  const again = () => void load().catch(() => {});
  /** The panel opens ready to be written in. */
  const toLine = () => void drawn().then(() => { if (!open && !wide) document.getElementById("say")?.focus({ preventScroll: true }); });
  onDay(() => { now = new Date(); again(); });
  let disconnected=$state(false);
  let refused = $state(false);
  let pairing = $state(false);
  onMount(()=>{
    if(!navigator.userAgent.includes("Windows"))return;
    let request=0;
    const read=()=>{const turn=++request;void call("iphone.get",{}).then(p=>{
      if(turn!==request)return;
      refused=p.on && p.status==="refused";
      disconnected=p.on && (!!p.missingPair || p.status==="missing");
      if(!disconnected)pairing=false;
    },()=>{});};
    read();
    const off=subscribe(({type})=>{if(type==="iphone.changed")read()},read);
    return ()=>void off.then(f=>f());
  });
  onMount(() => {
    void act(load).then(toLine);
    wished();
    let beat = 0;
    const tick = (on: boolean) => { clearInterval(beat); if (on) beat = window.setInterval(() => { now = new Date(); if (timer?.phase === "running") ran = (performance.now() - heard) / 1000; if (now.getTime() - loaded > 60_000) again(); }, 1000); };
    tick(true);
    /** The tests open a card by its name, and go back with anything else. */
    const asked = (e: Event) => { const v = (e as CustomEvent<string>).detail; select(v in NAMES ? (v as CardId) : null); };
    window.addEventListener("ol:view", asked);
    const stop = subscribe(({ type, payload }) => {
      if (type === (wide ? "surface.visibility" : "slide.visibility")) { visible = (payload as { visible: boolean }).visible; tick(visible); if (visible) { now = new Date(); again(); wished(); toLine(); } else { select(null); } }
      else if (type === "items.changed" || type === "agenda.changed" || type === "focus.changed" || (type === "modules.changed" && (payload as { enabled: boolean }).enabled)) again();
      else if (type === "timer.changed") take(payload as TimerView);
      else if (type === "today.wish") memo();
      else if (type === "alarm.changed") alarm = payload as AlarmState;
      else if (type === "pager.changed") pages = payload as PagerPage[];
      else if (type === "pip.changed") out = (payload as { card: string | null }).card;
    }, again);
    return () => { clearInterval(beat); window.removeEventListener("ol:view", asked); void stop.then((f) => f()); };
  });

  const seconds = $derived.by(() => {
    if (!timer || timer.phase === "idle") return 0;
    return timer.remaining === null ? Math.floor(timer.elapsed + ran) : Math.max(0, Math.ceil(timer.remaining - ran));
  });
  const facts = $derived<Facts | null>(s ? { now, today: s, weather, checks, reminders, habits, days, notes, pages, timer, timerSeconds: seconds, alarms, alarm, sum } : null);
  /** The opened one belongs to the row even when its sign is hidden. */
  const around = $derived(open && !cards.includes(open) ? [open, ...cards] : cards);
  const at = $derived(Math.max(0, around.findIndex((c) => c === open)));
  /** Cards that can stand on the screen alone. */
  const FLOATS: readonly CardId[] = ["clock", "alarm", "weather", "schedule", "timer", "checks", "habits", "days", "battery", "usage"];
  /** Those with something to choose on the page of the settings. */
  const SET: readonly CardId[] = ["weather", "schedule", "checks", "usage"];
  /** Escape goes back one step before it closes the panel. */
  function key(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.isComposing || alarm?.ringing || !open) return;
    e.preventDefault(); e.stopImmediatePropagation();
    if (!back()) select(null);
  }
  /** Every change has a direction, and the light goes along: up into an opened card, sideways to the next, back down. */
  let was: { open: CardId | null; ready: boolean } | null = null;
  $effect(() => {
    const to = { open, ready: facts !== null }, from = was;
    was = to;
    if (!from || !to.ready) return;
    if (!from.ready) requestAnimationFrame(() => flow(entry(), 0));
    else if (to.open !== from.open) requestAnimationFrame(() => flow(from.open && to.open ? -1 : 0, from.open && to.open ? 0 : to.open ? -1 : 1));
  });
  /** On the first screen it stands above the hour of the day: at the left in the morning, at the right at night. */
  const hour = $derived(Math.round((now.getHours() + now.getMinutes() / 60) * 2) / 48);
  /** Behind an opened card the panel has a little of the card's own light, so that it does not fall to black. */
  const behind = $derived(open && facts ? seat(glance(open, facts)).hue : null);
  $effect(() => { place(behind ? { hue: behind, x: 0.5, y: 0.02, rest: 0.2 } : { x: 0.1 + 0.8 * hour, y: 0.06, rest: 0.3 }); });
  $effect(() => () => place(null));
  /** The head of an opened card. It says nothing that is said again right below it; without a figure its sign stands there. */
  const large = (g: Glance): Glance => {
    if (open === "timer" && timer && timer.phase !== "idle") return { ...g, shape: { kind: "ring", at: share } };
    if (g.words !== undefined) return { ...g, words: "", foot: "", right: "" };
    const { shape: _, ...rest } = g;
    return open === "usage" ? rest : g;
  };
  /** Its light lies behind the head, where the value is. */
  const heart = (g: Glance) => { const at = seat(g); return { ...at, y: at.y === undefined ? 0.2 : 0.05 + at.y * 0.46, ry: 0.62, rest: 0.46 }; };
  const share = $derived.by(() => {
    const p = timer?.plan, all = p?.kind === "countdown" || p?.kind === "break" ? p.seconds : 0;
    return all ? seconds / all : (seconds % 60) / 60;
  });
</script>

<svelte:window onkeydowncapture={key} />

{#if !s && trouble}
  <div class="scroll"><Blank pic="today" name="오늘" hue="ink" note={trouble} label="다시 시도" onclick={() => act(load)} /></div>
  {#if !wide}<Bar left={{ pic: "search", label: "검색", act: () => void call("palette.toggle", {}) }}><Pill label="메뉴" open={menu} onclick={onmenu} /></Bar>{/if}
{:else if s && facts}
  {#if open}
    {const g = $derived(glance(open, facts))}
    {#key open}
      <section class="open" tabindex="-1" aria-label={say(g)} {@attach light(() => heart(large(g)))}><div class="scroll inner">
        <div class="tools">{#if SET.includes(open)}<button class="tool" type="button" title="설정" aria-label={`${g.name} 설정`} onclick={onset}><Pix name="settings" size={14} /></button>{/if}
        {#if FLOATS.includes(open)}<button class="tool" type="button" title={out === open ? "화면에서 닫기" : "화면에 띄우기"} aria-label={`${g.name} 카드, 화면에 띄우기`} aria-pressed={out === open} onclick={() => act(async () => { await call("pip.set", { card: out === open ? "" : (open ?? "") }); })}><Pix name="out" size={14} /></button>{/if}</div>
        {#if open !== "pomodoro"}<Card g={large(g)} size={large(g).shape?.kind === "ring" ? 52 : 74} lead />{/if}
        {#if (open !== "battery" || s.battery) && (open !== "pager" || pages.length)}<div class="pane">
          {#if open === "clock"}<Zones />
          {:else if open === "alarm"}<Alarms {act} card />
          {:else if open === "weather"}<Weather view={weather} {onset} />
          {:else if open === "schedule"}<Schedule {act} {s} reload={load} />
          {:else if open === "battery" && s.battery}<Battery {act} battery={s.battery} />
          {:else if open === "checks"}<Checks {act} agenda={s.agenda} {reminders} />
          {:else if open === "habits"}<Habits {act} />
          {:else if open === "days"}<Days {act} />
          {:else if open === "pomodoro"}<Pomodoro {act} />
          {:else if open === "timer"}<Timer {act} {timer} {take} />
          {:else if open === "usage"}<Usage {act} {s} {onset} />
          {:else if open === "notes"}<Notes {act} bind:fresh />
          {:else if open === "pager"}<Pager {act} />
          {:else if open === "calc"}<Calc />{/if}
        </div>{/if}
      </div></section>
    {/key}
    <Bar left={{ pic: "close", label: "닫기", act: () => (alarm?.ringing ? void (wide ? call("surface.hide", {}) : call("slide.hide", {})) : select(null)) }}>
      {#if alarm?.ringing}<span></span>{:else}<Arc count={around.length} {at} label="카드 선택" name={(i) => NAMES[around[i] ?? "clock"]} onstep={(i) => (select(around[i] ?? open))} />{/if}
    </Bar>
  {:else}
    <div class="scroll">
      {#if refused}
        <div class="reconnect">아이폰의 Bluetooth 설정에서 이 PC 옆의 ⓘ를 누르고 ‘시스템 알림 공유’를 켜세요.</div>
      {:else if disconnected}
        <div class="reconnect">
          <span>{pairing?"아이폰에서 설정을 열고 Bluetooth를 선택하세요.":"아이폰 알림이 연결되어 있지 않습니다."}</span>
          <button onclick={()=>act(async()=>{await call("permissions.open",{id:"bluetooth"});pairing=true})}>{pairing?"Bluetooth 열기":"다시 연결"}</button>
        </div>
      {/if}
      <Cards {act} f={facts} {take} {cards} {wide} live={visible} onopen={(c) => select(c)} /></div>
    {#if !wide}<Bar left={{ pic: "search", label: "검색", act: () => void call("palette.toggle", {}) }} right={{ pic: "settings", label: "설정", act: onset }}><Pill label="메뉴" open={menu} onclick={onmenu} /></Bar>{/if}
  {/if}
{/if}

<style>
  .reconnect{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:14px;border-radius:16px;background:var(--hover);font-size:13px}.reconnect button{white-space:nowrap;color:var(--accent)}
  .scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 12px 14px; }
  .tools { position: absolute; top: 16px; right: 16px; z-index: 1; display: flex; gap: 6px; } .tool { width: 34px; height: 34px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; background: var(--surface); } .tool[aria-pressed="true"] { background: var(--selected); color: var(--on-selected); }
  /* What is scrolled lies inside, so that the light stays where it is. */
  .open:focus-visible { outline: none; } .open { display: flex; flex: 1; min-height: 0; margin: 4px 12px 0; animation: unfold 240ms cubic-bezier(0.2, 0.78, 0.2, 1); } .inner { position: relative; padding: 0; }
  @keyframes unfold { from { transform: scale(0.94); opacity: 0; } }
  /* Its words stand under those of the head, and its corners follow those of the card. */
  .pane { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; margin: 0 8px 8px; padding: 14px; border-radius: 12px; background: var(--surface); }
  .pane :global(.line) { display: flex; align-items: center; gap: 8px; } .pane :global(.wrap) { flex-wrap: wrap; }
  .pane :global(small) { color: var(--dim); font-size: 12px; } .pane :global(h3) { margin: 4px 0 0; font-size: 14px; }
  .pane :global(input[type="text"]) { flex: 1; width: 100%; }
</style>
