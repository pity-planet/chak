<script lang="ts">
  /** The Dock with widgets: live tiles beside the real Dock items, on one shelf of glass. */
  import { onMount, tick as painted } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import { call, subscribe, type AlarmState, type AmbientState, type BarPrefs, type Load, type OverState, type ShelfItem, type TimerView, type TodayState, type WeatherView } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import type { Name } from "./look/light";
  import { clock as hm, nextEvent, run } from "./look/cards";
  import { small } from "./look/dots";
  import Dots from "./look/Dots.svelte";
  import Ground from "./look/Ground.svelte";
  import { flow } from "./look/light.svelte";
  import { liquid } from "./look/liquid";
  import { follow } from "./look/paint";
  import Pix from "./look/Pix.svelte";
  import { Carry } from "./shelf/carry.svelte";
  import { hueOf, leftover } from "./shelf/level";
  import Level from "./shelf/Level.svelte";
  import { keyOf, moved, movedAmong, ordered, reach, remembered, without, type Placed, type Seat } from "./shelf/order";
  import { Player, SOUNDS, type Sound } from "./shelf/sound";
  import { reason } from "./look/song";
  import { until } from "./today/alarms";
  import { dayName, dayOf } from "./today/dates";
  import { known, lists, add, bytes, curve, EMPTY, HEAT, inWindow, LOADED, tidy, type Past, type Tile } from "./shelf/tiles";
  import { today, tomorrow } from "./today/items";

  let p = $state<BarPrefs | null>(null);
  import Pomodoro from "./Pomodoro.svelte";
  let now = $state(new Date());
  let load = $state<Load | null>(null);
  let past = $state<Past>(EMPTY);
  let day = $state<TodayState | null>(null);
  let weather = $state<WeatherView | null>(null);
  let media = $state<AmbientState | null>(null);
  let timer = $state<TimerView | null>(null);
  let heard = 0;
  let ran = $state(0);
  let position = $state(0);
  let told = 0;
  let items = $state<ShelfItem[]>([]);
  let icons = $state<Record<string, string>>({});
  let visible = $state(false);
  let heardVisibility = false;
  function seen(up: boolean) {
    if (visible === up) return;
    visible = up;
    if (up) { refresh(); flow(0, -1); }
  }
  let row = $state<HTMLElement>();
  let count = $state(0);
  let zoom = $state(1);
  let battery = $derived(day?.battery ?? null);
  /** The gauges are white as everything else in the Dock. A colour only says that something needs a look. */
  const CALM = "#ffffffeb", WARN = "#ff6a55";
  /** The battery in fine dots: its shell, one of the four parts in it, and the share below. */
  const at = (all: [number, number][]) => all.map(([x, y]) => `M${x + 0.5} ${y + 0.5}h0`).join("");
  const SHELL = at([...Array.from({ length: 17 }, (_, x) => [[x + 1, 0], [x + 1, 6]] as [number, number][]).flat(), ...[1, 2, 3, 4, 5].flatMap((y): [number, number][] => [[0, y], [18, y]]), [19, 2.5], [19, 3.5]]);
  const CELL = at([0, 1, 2].flatMap((x) => [0, 1, 2].map((y): [number, number] => [x, y])));
  let alarm = $state<AlarmState | null>(null);
  // ---- tiles that unfold. The card stands on the upper edge of the Dock; nothing in the Dock moves or is covered.
  let unfolded = $state<string | null>(null);
  /** The light of the Dock stands under the tile that is unfolded, and goes back to the middle. */
  let spot = $state(0.5);
  $effect(() => { if (!unfolded && !pouring) spot = 0.5; });
  let memo = $state(""), result = $state({ shown: "", line: "" });
  const recall = () => {
    memo = localStorage.getItem("tile.memo.text") ?? "";
    try { const s = JSON.parse(localStorage.getItem("tile.calc") ?? "{}") as { shown?: string; line?: string }; result = { shown: s.shown && s.shown !== "0" ? s.shown : "", line: s.line ?? "" }; } catch { /* Nothing kept. */ }
  };
  function musicCard(e: MouseEvent, lists = false) {
    if (lists) localStorage.setItem("tile.media", "lists");
    else localStorage.removeItem("tile.media");
    void unfold(e, "media");
  }
  async function unfold(e: MouseEvent, tile: string) {
    const button = e.currentTarget as HTMLElement;
    const el = button.closest<HTMLElement>("[data-tile]") ?? button;
    const r = inWindow(el.getBoundingClientRect(), el.offsetWidth, zoom);
    spot = (r.x + r.w / 2) / innerWidth;
    await call("tile.open", { tile, ...r }).then((o) => { if (o.open) unfolded = tile; }, () => {});
  }

  let beside=$state<OverState["items"]>([]);
  const waiting=$derived(beside.filter(item=>!item.shown));
  const has = (t: Tile) => {
    if (!known(t)) return false;
    if(t==="over")return waiting.length>0;
    if (t === "battery") return !!battery;
    if (t === "photo") return !!media?.photo;
    if (t === "media") return !!media && (media.prefs.connected.length > 0 || media.players.some((p) => p.installed));
    if (t === "today") return !!day;
    if (t === "dock") return items.length > 0;
    return true;
  };
  // ---- putting the tiles, and the apps in the tile of the system Dock, into another order by dragging them
  const seats = new Carry(), icon = new Carry();
  /** What stood there when something was lifted. News waits until it is let go. */
  let kept = $state.raw<{ tiles: Seat[]; apps: Placed[] } | null>(null);
  let missed = false;
  /** Only the icons and nothing behind them. On the Mac another window draws that. */
  const plain = $derived(!navigator.userAgent.includes("Mac") && p?.kind === "plain");
  const tiles = $derived(kept?.tiles ?? (!p ? [] : plain ? tidy(["dock"], has) : tidy(p.widgets as Tile[], has)));
  $effect(() => { document.documentElement.toggleAttribute("data-plain", plain); });
  // Another colour is another picture.
  $effect(() => { if (plain && p?.look && p.color) { icons = {}; void loadItems(); } });
  const apps = $derived(kept?.apps ?? ordered(items, p?.order ?? []));
  const lift = () => {
    kept = { tiles, apps };
    quiet(call("shelf.hold", { on: true }), () => {});
    if (unfolded) quiet(call("slide.hide", {}), () => {});
  };
  const end = () => {
    kept = null;
    quiet(call("shelf.hold", { on: false }), () => {});
    if (missed) { missed = false; void loadItems(); }
  };
  async function save(c: { widgets: string[] } | { order: string[] }) {
    if (!p) return;
    p = { ...p, ...c };
    try { p = await call("bar.set", c); } catch { quiet(call("bar.get", {}), (v) => (p = v)); }
  }
  const remove = ({ t, at }: Seat) => { if (p?.widgets[at] === t) void save({ widgets: without(p.widgets, at) }); };
  const hands: Attachment<HTMLElement> = (list) => {
    const down = (e: PointerEvent) => {
      const target = e.target as Element, one = target.closest<HTMLElement>("[data-icon]"), item = target.closest<HTMLElement>("[data-seat]");
      const n = Number(one?.dataset["icon"]), from = Number(item?.dataset["seat"]), seat = tiles[from], entry = apps[n]?.it;
      if (one?.parentElement && entry && keyOf(entry)) {
        const [first, last] = reach(apps, n);
        icon.press(e, { item: one, list: one.parentElement, all: [...one.parentElement.children] as HTMLElement[], from: n, first, last, zoom, flat: true, lift, end,
          drop: (to) => void save({ order: remembered(p?.order ?? [], moved(apps, n, to).flatMap(({ it }) => keyOf(it) ?? [])) }) });
      } else if (item && seat) {
        // The apps go with a right click only: too much would be lost by a slip of the hand.
        seats.press(e, { item, list, all: [...list.children] as HTMLElement[], from, zoom, flat: true, lift, end, ...(seat.t === "dock" ? {} : { lose: () => remove(seat) }),
          drop: (to) => { if (p?.widgets[seat.at] === seat.t) void save({ widgets: movedAmong(p.widgets, tiles.map((s) => s.at), from, to) }); } });
      }
    };
    const menu = (e: MouseEvent) => {
      // An app has a menu of its own, and is told of this press only after the list.
      if ((e.target as Element).closest("[data-icon] button")) return;
      const seat = tiles[Number((e.target as Element).closest<HTMLElement>("[data-seat]")?.dataset["seat"])];
      if (e.defaultPrevented || !seat) return;
      e.preventDefault();
      quiet(call("shelf.menu", {}), (a) => { if (a.remove) remove(seat); });
    };
    const no = (e: Event) => e.preventDefault();
    list.addEventListener("pointerdown", down); list.addEventListener("contextmenu", menu); list.addEventListener("dragstart", no);
    return () => { list.removeEventListener("pointerdown", down); list.removeEventListener("contextmenu", menu); list.removeEventListener("dragstart", no); seats.free(); icon.free(); };
  };
  const wantsLoad = $derived(tiles.some(({ t }) => LOADED.includes(t)));

  const quiet = <T,>(work: Promise<T>, take: (v: T) => void) => void work.then(take, () => {});
  const keep = (v: AmbientState) => { media = v; position = v.track?.position ?? 0; told = performance.now(); };
  const takeTimer = (v: TimerView) => {
    const starts = v.phase === "running" && v.elapsed < 1.5 && (timer?.phase === "idle" || timer?.phase === "complete");
    timer = v; heard = performance.now(); ran = 0;
    if (starts) void pour(hueOf(v));
  };
  /** The light of a timer that begins runs down into its tile, out of the card when that is open. */
  let pouring = $state<Name | null>(null);
  async function pour(hue: Name) {
    const el = row?.querySelector<HTMLElement>('[data-tile="clock"]') ?? row?.querySelector<HTMLElement>('[data-tile="focus"]');
    if (!el || !visible) return;
    const r = inWindow(el.getBoundingClientRect(), el.offsetWidth, zoom), there = (r.x + r.w / 2) / innerWidth;
    [pouring, spot] = [hue, there];
    await painted();
    flow(0, 1);
    setTimeout(() => (pouring = null), 1100);
  }
  async function loadItems() {
    if (!visible) return;
    if (kept) { missed = true; return; }
    try { items = await call("shelf.items", {}); }
    catch {
      if (!visible) return;
      // Without the permission to read the Dock, the apps the user has starred stand here.
      const [ids, apps] = await Promise.all([call("dock.get", {}).catch(() => []), call("apps.list", {}).catch(() => [])]);
      items = ids.flatMap((id) => apps.filter((a) => a.id === id).map((a): ShelfItem => ({ kind: "app", name: a.name, appId: a.id, running: a.running, badge: null })));
      return;
    }
    for (const [at, i] of items.entries()) {
      if (!visible) return;
      if ((i.appId && !plain) || i.kind === "line") continue;
      const png = await call("shelf.icon", { at }).catch(() => null);
      if (png) icons[`${i.kind}-${i.name}`] = `data:image/png;base64,${png}`;
    }
  }
  /** Whether 오늘 is on. While it is off nothing of it is asked for, and its tiles stay away. */
  const mine = async () => (await call("modules.list", {})).some((m) => m.id === "focus" && m.enabled);
  function refresh() {
    if (!visible) return;
    now = new Date();
    quiet(call("tray.count", {}), n => count = n);
    quiet(call("over.list",{}),v=>beside=v.items);
    quiet(call("alarm.state", {}), (v) => (alarm = v));
    quiet(mine(), (on) => {
      if (!on) { day = null; weather = null; return; }
      quiet(call("focus.today", { today: today(), tomorrow: tomorrow() }), (v) => (day = v));
      quiet(call("weather.get", {}), (v) => (weather = v));
    });
    quiet(call("media.status", {}), keep);
    quiet(call("timer.view", {}), takeTimer);
    recall();
    void loadItems();
  }
  const look = () => quiet(call("shelf.load", {}), (l) => { load = l; if (l) past = add(past, l); });

  onMount(() => {
    const off = follow(["motion", "contrast"]);
    const still = navigator.userAgent.includes("Mac") ? null : liquid(() => call("shelf.flow", {}), "shelf.flow");
    const stop = subscribe(({ type, payload }) => {
      if (type === "tray.changed") count = payload as number;
      else if (type === "bar.changed") { p = payload as BarPrefs; }
      else if (type === "shelf.visibility") { heardVisibility = true; seen((payload as { visible: boolean }).visible); }
      else if (type === "slide.visibility") { const v = payload as { visible: boolean; page: string }; if (v.visible && v.page.startsWith("tile-")) unfolded = v.page.slice(5); else if (unfolded) { unfolded = null; recall(); setTimeout(recall, 250); } }
      else if(type==="over.changed")beside=(payload as OverState).items;
      else if (type === "alarm.changed") alarm = payload as AlarmState;
      else if (type === "shelf.items") void loadItems();
      else if (type === "timer.changed") takeTimer(payload as TimerView);
      else if (type === "ambient.changed") keep({ ...(payload as AmbientState), players: media?.players ?? [] });
      else if (type === "items.changed" || type === "modules.changed" || type === "agenda.changed") refresh();
    }, refresh);
    void stop.then(() => quiet(call("bar.get", {}), (v) => (p = v)));
    return () => { off(); still?.(); void stop.then((f) => f()); };
  });
  // Everything that repeats runs only while the shelf is on screen.
  $effect(() => {
    if (!visible) return;
    const second = setInterval(() => {
      const next = new Date();
      if (visible && (dayOf(next) !== dayOf(now) || next.getTimezoneOffset() !== now.getTimezoneOffset())) refresh();
      now = next;
      if (timer?.phase === "running") ran = (performance.now() - heard) / 1000;
      if (media?.track?.state === "playing") position = (media.track.position ?? 0) + (performance.now() - told) / 1000;
    }, 1000);
    const minute = setInterval(refresh, 60_000);
    return () => { clearInterval(second); clearInterval(minute); };
  });
  $effect(() => {
    if (!visible || !wantsLoad) return;
    look();
    const beat = setInterval(look, 2000);
    return () => clearInterval(beat);
  });
  // The panel takes the width of what stands on it, and the page shrinks when that is more than the screen.
  $effect(() => {
    if (!row || !p) return;
    void tiles;
    const fit = () => {
      const el = row?.querySelector<HTMLElement>('[data-tile="files"]');
      const r = el && inWindow(el.getBoundingClientRect(), el.offsetWidth, zoom);
      const w = Math.ceil((row?.scrollWidth ?? 0) + 2);
      quiet(call("shelf.fit", { ...(r ? {target:[r.x,r.y,r.w,r.h]} : {}), width: Math.max(60, w * zoom), height: 66 * zoom }), ({ room, visible }) => {
        // The shelf may have risen before the page began listening.
        if (!heardVisibility) seen(visible);
        const z = Math.min(1, room / w);
        if (Math.abs(z - zoom) > 0.004) zoom = z;
      });
    };
    const o = new ResizeObserver(fit);
    o.observe(row);
    fit();
    return () => o.disconnect();
  });

  const seconds = $derived(!timer || timer.phase === "idle" ? 50 * 60 : timer.remaining === null ? Math.floor(timer.elapsed + ran) : Math.max(0, Math.ceil(timer.remaining - ran)));
  const goes = $derived(timer?.phase === "running");
  /** What is set on the clock, beside the hour: how long the timer still goes, and when the next alarm rings. */
  const isSet = $derived.by(() => {
    const at = alarm?.next ? new Date(alarm.next.at * 1000) : null, day = at ? dayName(dayOf(at)) : "";
    return [
      ...(lit ? [{ pic: timer?.phase === "paused" ? "pause" : "timer", text: run(seconds) } as const] : []),
      ...(at ? [{ pic: "alarm", text: day === "오늘" ? hm(at) : `${day} ${hm(at)}` } as const] : []),
    ];
  });
  /** The same for a screen reader, and what rings right now. */
  const clockNote = $derived(alarm?.ringing ? `알람 ${alarm.ringing.label}` : [leftover(timer, ran), alarm?.next ? `알람 ${until(alarm.next.at, now.getTime() / 1000)}` : ""].filter(Boolean).join(", "));
  const level = $derived({ hue: hueOf(timer), phase: timer?.phase ?? ("idle" as const), live: visible });
  const lit = $derived(timer?.phase === "running" || timer?.phase === "paused");
  const answer = () => { if (alarm?.ringing) quiet(call("alarm.stop",{token:alarm.ringing.token}), v => alarm=v); };
  const toggleTimer = () => alarm?.ringing ? answer() : quiet(goes ? call("timer.pause", {}) : timer?.phase === "paused" ? call("timer.resume", {}) : call("timer.start", { plan: { kind: "countdown", seconds: 50 * 60 } }), takeTimer);
  const next = $derived.by(() => { if (!day) return []; const t = today(); return day.schedule.events.filter((e) => e.day === t && (e.allDay || (e.endUnix ?? e.startUnix ?? 0) * 1000 > now.getTime())).slice(0, 2); });
  const soon = $derived(day ? nextEvent({ now, today: day } as Parameters<typeof nextEvent>[0]) : null);
  const week = $derived(Array.from({ length: 7 }, (_, i) => { const d = new Date(now); d.setDate(d.getDate() + i); return d; }));
  /** What the song tile is doing, or why it could not. */
  let playing = $state(""), trouble = 0;
  async function song(work: () => Promise<AmbientState>, meanwhile = "") {
    if (playing === "앱을 열고 있습니다.") return;
    clearTimeout(trouble);
    playing = meanwhile;
    try { keep(await work()); playing = ""; } catch (e) { playing = reason(e); trouble = window.setTimeout(() => (playing = ""), 6000); }
  }
  const control = (action: "play_pause" | "next" | "previous") => song(() => call("media.control", { action }), action === "play_pause" && media?.track?.state !== "playing" ? "앱을 열고 있습니다." : "");
  const open = (card: string) => { localStorage.setItem("today.open", card); quiet(call("slide.toggle", { page: "today" }), () => {}); };

  const player = new Player();
  let sound = $state<Sound>(((v) => SOUNDS.find(([id]) => id === v)?.[0] ?? "rain")(localStorage.getItem("shelf.sound")));
  let sounding = $state(false);
  const soundName = $derived(SOUNDS.find(([id]) => id === sound) ?? SOUNDS[0]);
  async function toggleSound() { sounding = !sounding; await (sounding ? player.play(sound) : player.stop()); }
  function otherSound() {
    sound = SOUNDS[(SOUNDS.findIndex(([id]) => id === sound) + 1) % SOUNDS.length]?.[0] ?? "rain";
    localStorage.setItem("shelf.sound", sound);
    if (sounding) void player.play(sound);
  }
  const activity = () => void call("apps.launch",{id:"com.apple.ActivityMonitor"}).catch(()=>open("usage"));
  let expanded=$state(false);
  const press = (at: number, what: "open" | "float" | "menu") => { const i = items[at]; if (i) quiet(call("shelf.press", { at, name: i.name, what }), () => {}); };
  const share = $derived(media?.track?.seconds ? Math.min(1, position / media.track.seconds) : 0);
</script>

{#snippet power()}
  {#if battery}{const low = $derived(battery.percent <= 20 && !battery.plugged)}<button type="button" class={["tile", "cells", "led", { low, white: p?.clock !== "led" }]} onclick={() => open("battery")} aria-label={`배터리 ${battery.percent}%${battery.charging ? ", 충전 중" : ""}`} title={battery.charging ? "충전 중" : "배터리"}>
    {const share = $derived(small(String(battery.percent)))}<svg viewBox="0 0 20 16.5" aria-hidden="true"><path d={SHELL} opacity="0.55" />{#each [0, 1, 2, 3] as n (n)}<path d={CELL} transform={`translate(${2 + n * 4} 2)`} opacity={battery.percent > n * 25 ? 1 : 0.16} />{/each}<path d={share.path} transform={`translate(${(19 - share.columns * 1.4) / 2} 9.3) scale(1.4)`} /></svg></button>{/if}
{/snippet}
{#snippet graph(kind: string, name: string, value: string, lines: [number[], string, number][], label: string)}
  <button type="button" class={["tile", "graph", kind]} onclick={activity} aria-label={kind === "net" ? label : `${label}, ${value}`} title={label}><p><b style:color={lines[1] && lines[0]?.[1]}>{name}</b><span style:color={lines[1]?.[1]}>{value}</span></p><svg viewBox="0 0 84 20" preserveAspectRatio="none" aria-hidden="true">{#each lines as [values, tone, top], i (i)}<path d={curve(values, 84, 18, top)} stroke={tone} transform="translate(0 1)" />{/each}</svg></button>
{/snippet}

<!-- The light goes up into the card with it; the Dock is black meanwhile. -->
{#if !plain}<Ground hue={pouring ?? "ink"} x={spot} y={1} rx={pouring ? 0.16 : 0.42} ry={1.5} rest={unfolded || pouring ? 0 : 0.34} full={pouring ? 0.9 : unfolded ? 0 : 0.8} />{/if}
<div class="shelf" style:zoom={zoom} style:--z={zoom} style:--in={`${20 / zoom - 8}px`}>
  <div class={["row", { moving: seats.now }]} bind:this={row} {@attach hands}>
    {#each tiles as { t, at }, i (t === "line" ? `line-${at}` : t)}
      {const up = $derived(seats.now?.from === i ? seats.now : null)}
      <div class={["seat", { up, home: up?.home, out: up?.out }]} data-seat={i} style:transform={seats.at(i)}>
      {#if t === "line"}<i class="line" aria-hidden="true"></i>
      {:else if t==="over"}
        {#each waiting as item (item.slot)}
          <button type="button" class="tile card" aria-label={item.appName+" 열기"} onclick={()=>quiet(call("over.show",{slot:item.slot}),v=>beside=v.items)}>{item.appName}</button>
        {/each}
      {:else if t === "battery"}{@render power()}
      {:else if t === "files" || t === "shots" || t === "projects" || t === "runs"}
        <button class="tile card" data-tile={t} type="button" aria-expanded={unfolded === t} onclick={(e) => unfold(e,t)}>
          <Pix name={lists[t][1]} size={17}/><span><b>{lists[t][0]}</b>{#if t === "files"}<small aria-live="polite">{count}개</small>{/if}</span>
        </button>
      {:else if t === "memo" || t === "calc"}
        {const said = $derived(t === "memo" ? memo : result.shown)}
        <button class={["tile", "card"]} data-tile={t} type="button" aria-expanded={unfolded === t} aria-label={`${t === "memo" ? "메모" : "계산기"}${said ? ` ${said}` : ""}, 펼치기`} onclick={(e) => unfold(e, t)}><Pix name={t === "memo" ? "notes" : "calc"} size={17} /><span><b>{said || (t === "memo" ? "메모" : "계산기")}</b><small>{said ? (t === "memo" ? "메모" : result.line || "계산기") : ""}</small></span></button>
      {:else if t === "clock"}
        <button class={["tile", "clock", p?.clock, { lit, rings: alarm?.ringing }]} data-tile={t} type="button" title={clockNote || undefined} aria-expanded={unfolded === t} aria-label={`시계 ${hm(now)}${clockNote ? `, ${clockNote}` : ""}, 타이머와 알람 펼치기`} onclick={(e) => alarm?.ringing ? answer() : unfold(e, t)}><Level {...level} /><span class="face">{#if p?.clock === "led"}<Dots text={hm(now)} size={27} />{:else}<b>{hm(now)}</b>{/if}</span>{#if isSet.length && !alarm?.ringing}<span class={["set", { two: isSet.length > 1 }]}>{#each isSet as x (x.pic)}<span><Pix name={x.pic} size={isSet.length > 1 ? 11 : 14} /><em>{x.text}</em></span>{/each}</span>{/if}{#if alarm?.ringing}<strong>{alarm.ringing.label || "알람"}</strong>{/if}</button>
      {:else if t === "calendar"}
        <button class="tile date" type="button" data-tile={t} aria-expanded={unfolded === t} aria-label={now.toLocaleDateString("ko-KR", { dateStyle: "full" })} onclick={(e) => unfold(e, t)}>
          <span>{now.toLocaleDateString("ko-KR", { weekday: "short" })}</span><b>{now.getDate()}</b>
        </button>
      {:else if t === "week"}
        <button class="tile week" type="button" aria-label={`${now.toLocaleDateString("ko-KR", { month: "long", day: "numeric", weekday: "long" })}, 일정 열기`} onclick={() => open("schedule")}><p><b>{now.toLocaleDateString("ko-KR", { month: "long" })}</b>{#if weather}<span>{weather.weather.sky} {Math.round(weather.weather.temperature)}°</span>{/if}</p><span class="days">{#each week as d, n (d.getDate())}<span class={{ today: n === 0 }}><small>{d.toLocaleDateString("ko-KR", { weekday: "narrow" })}</small><b>{d.getDate()}</b></span>{/each}</span></button>
      {:else if t === "weather"}
        <button class="tile sky" type="button" aria-label={weather ? `날씨 ${weather.weather.sky} ${Math.round(weather.weather.temperature)}도` : "날씨 펼치기"} data-tile={t} aria-expanded={unfolded === t} onclick={(e) => unfold(e, t)}><Pix name={weather?.weather.sky === "맑음" ? "brightness" : "weather"} size={18} /><b>{weather ? Math.round(weather.weather.temperature) + "°" : "날씨"}</b></button>
      {:else if t === "photo" && media?.photo}<button class="frame" type="button" aria-label="사진 크게 보기" aria-expanded={expanded} onclick={()=>expanded=!expanded}><img class="photo" style:width={expanded?"140px":"50px"} src={media.photo} alt="선택한 사진" /></button>
      {:else if t === "today"}
        <button class="tile agenda" type="button" aria-label={`오늘 일정, ${next.map((e) => `${e.title} ${e.allDay || e.startUnix === null ? "종일" : hm(new Date(e.startUnix * 1000))}`).join(", ") || "남은 일정이 없습니다"}`} onclick={() => open("schedule")}><span class="page" aria-hidden="true"><i></i><b>{now.getDate()}</b></span><span class="list"><small>오늘</small>{#each next as e, n (n)}<span class={{ soon: e === soon }}><em>{e.title}</em><b>{e.allDay || e.startUnix === null ? "종일" : hm(new Date(e.startUnix * 1000))}</b></span>{:else}<span><em>남은 일정이 없습니다</em></span>{/each}</span></button>
      {:else if t === "pomodoro"}
        <div class="tile play" data-tile={t}><Pomodoro dock act={async work => {await work();}} /></div>
      {:else if t === "focus"}
        <div class="tile play" data-tile={t}><Level {...level} /><button class="text" type="button" aria-label={`타이머 ${run(seconds)}, 열기`} onclick={() => alarm?.ringing ? answer() : open("timer")}><small>{goes ? "진행 중" : timer?.phase === "paused" ? "일시 정지" : "집중"}</small><b>{run(seconds)}</b></button><button class="go" type="button" aria-label={goes ? "타이머 일시 정지" : "타이머 시작"} onclick={toggleTimer}><Pix name={goes ? "pause" : "play"} size={12} /></button>{#if goes || timer?.phase==="paused"}<button type="button" class="go" aria-label="타이머 종료" onclick={()=>alarm?.ringing ? answer() : quiet(call("timer.reset",{}),takeTimer)}>■</button>{/if}</div>
      {:else if t === "sound"}
        <div class="tile play"><button class="text" type="button" aria-label={`배경 소리 ${soundName[1]}. 누르면 다른 소리로 바뀝니다`} title="다른 소리로 변경" onclick={otherSound}><small>{soundName[2]}</small><b class="name">{soundName[1]}</b></button><button class="go" type="button" aria-label={sounding ? "배경 소리 끄기" : "배경 소리 켜기"} onclick={toggleSound}><Pix name={sounding ? "pause" : "play"} size={12} /></button></div>
      {:else if t === "media" && media}
        {const joined = $derived(media.prefs.connected.length > 0)}
        <div class="tile media" data-tile={t}><button type="button" class="cover" aria-label="음악 펼치기" aria-expanded={unfolded === t} onclick={musicCard}>{#if media.cover}<img src={media.cover} alt="" />{:else}<Pix name="music" size={22} />{/if}</button>
          <button type="button" class={["song", { working: playing === "앱을 열고 있습니다." }]} aria-expanded={unfolded === t} onclick={musicCard}><b>{media.track?.title || "음악"}</b><small aria-live="polite">{playing || media.track?.artist || "음악 펼치기"}</small><i style:--v={`${share * 100}%`}></i></button>
          <span class="keys">{#if joined}<button type="button" aria-label="이전 곡" onclick={() => control("previous")}><Pix name="back" size={12} /></button>{/if}<button class="round" type="button" aria-label="재생/일시정지" onclick={() => control("play_pause")}><Pix name={media.track?.state === "playing" ? "pause" : "play"} size={12} /></button>{#if joined}<button type="button" aria-label="다음 곡" onclick={() => control("next")}><Pix name="next" size={12} /></button>{#if (media.keeps || media.spotify) && media.track?.title}<button class="star" disabled={media.spotify && media.liked == null} type="button" aria-label="즐겨찾기" title={media.spotify && media.liked == null ? "Spotify에서 좋아요를 확인할 수 없습니다" : "즐겨찾기"} aria-pressed={media.liked === true} onclick={() => song(() => call("media.like", { on: media?.liked !== true }))}><Pix name={media.spotify ? (media.liked ? "loved" : "heart") : "star"} size={12} /></button>{#if media.keeps}<button type="button" aria-label="플레이리스트에 추가" title="플레이리스트에 추가" onclick={(e) => musicCard(e, true)}><Pix name="plus" size={12} /></button>{/if}{/if}{/if}</span></div>
      {:else if t === "cpu"}{@render graph("cpu", "CPU", load ? `${Math.round(load.cpu * 100)}%` : "–", [[past.cpu, CALM, 0.5]], "CPU 사용률")}
      {:else if t === "memory"}{@render graph("mem", "메모리", load ? `${Math.round((load.memoryUsed / load.memoryTotal) * 100)}%` : "–", [[past.memory, CALM, 1]], load ? `메모리 ${bytes(load.memoryUsed)} 사용` : "메모리")}
      {:else if t === "network"}{@render graph("net", `↓ ${load ? bytes(load.down) : "–"}`, `${load ? bytes(load.up) : "–"} ↑`, [[past.down, CALM, 20000], [past.up, "#ffffff80", 20000]], load ? `다운로드 ${bytes(load.down)}, 업로드 ${bytes(load.up)}` : "네트워크")}
      {:else if t === "heat"}{@render graph("heat", "발열", load ? (HEAT[load.heat] ?? "") : "–", [[past.heat.map((h) => h + 0.4), (load?.heat ?? 0) >= 2 ? WARN : CALM, 3.4]], "컴퓨터 발열 상태")}
      {:else if t === "busy"}
        <button type="button" class="tile busy" onclick={activity} aria-label={`CPU를 많이 쓰는 앱: ${(load?.apps ?? []).map((a) => `${a.name} ${Math.round(a.cpu * 100)}%`).join(", ")}`}>{#each load?.apps ?? [] as a (a.id)}<span><AppIcon id={a.id} name={a.name} size={13} /><em>{a.name}</em><b>{Math.round(a.cpu * 100)}%</b><b>{bytes(a.memory)}</b></span>{/each}</button>
      {:else if t === "dock"}
        <span class={["dock", { moving: icon.now }]}>{#each apps as { it, at }, n (at)}{const on = $derived(icon.now?.from === n ? icon.now : null)}<span class={["icon", { up: on, home: on?.home }]} data-icon={n} style:transform={icon.at(n)}>{#if it.kind === "line"}<i class="line" aria-hidden="true"></i>{:else}<button type="button" title={it.name} aria-label={`${it.name}${it.running ? ", 실행 중" : ""}${it.badge ? `, 알림 ${it.badge}` : ""}`} onclick={(e) => press(at, e.altKey ? "float" : "open")} oncontextmenu={(e) => { e.preventDefault(); press(at, "menu"); }}>{#if it.appId && !plain}<AppIcon id={it.appId} name={it.name} size={46} />{:else if icons[`${it.kind}-${it.name}`]}<img src={icons[`${it.kind}-${it.name}`]} alt="" />{:else}<Pix name={it.kind === "trash" ? "drop" : "layouts"} size={26} />{/if}{#if it.running}<i class="dot" aria-hidden="true"></i>{/if}{#if it.badge}<b class="badge">{it.badge}</b>{/if}</button>{/if}</span>{/each}</span>
      {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  button.star:disabled { opacity: .36 }
  button.star[aria-pressed="true"] { color: #ff832b }
  button.star:active { scale: 1.22 }
  button.star[aria-pressed="true"]:enabled { animation:confirm-like .22s ease-out }
  @keyframes confirm-like { 50% { scale:1.2 } }
  @media (prefers-reduced-motion:reduce) { button.star[aria-pressed="true"]:enabled { animation:none } }
  button.star { transition:scale 140ms ease-out }
  :global(:root[data-page="shelf"]), :global([data-page="shelf"] :is(body, #app)) { background: transparent; } :global([data-page="shelf"] .ground[data-light]) { border-radius: var(--corner) var(--corner) 0 0; }
  /* On Windows the hollows at both ends are part of the page. */
  :global([data-liquid][data-page="shelf"]) .shelf { padding: 0 calc(31px / var(--z)); }
  :global([data-plain] .under) { background: none; }
  .shelf { height: 66px; color: #fff; font-size: 12px; --text: #fff; --line: #ffffff33; --hover: #ffffff1f; --focus: #fff; }
  .row { display: flex; align-items: center; gap: 6px; width: max-content; height: 66px; padding: 0 8px; }
  /* What lies in the Dock follows the corner of the Dock from inside: its radius less the margin. */
  .tile { display: flex; align-items: center; flex: none; height: 50px; padding: 0 11px; border: 0; border-radius: var(--in); background: #ffffff1f; color: inherit; text-align: left; } button.tile { transition: background-color 90ms; } button.tile:hover { background: #ffffff33; }
  .seat { position: relative; display: flex; flex: none; align-items: center; gap: 6px; transition: opacity 120ms; }
  /* While one is carried the others make room; it follows the pointer itself, and glides only at the end. */
  .moving > * { transition: transform 170ms var(--go), opacity 120ms; } .moving > .up { z-index: 3; transition: opacity 120ms; } .moving > .up.home { transition: transform 160ms var(--go); } .seat.out { opacity: 0.4; }
  .seat.up .tile { box-shadow: 0 0 0 1px #ffffff40; background-color: #3a3c42; }
  .line { width: 11px; height: 36px; flex: none; padding: 0 5px; background: #ffffff33 content-box; }
  p { display: flex; justify-content: space-between; gap: 10px; margin: 0; } b { font-weight: 650; } small { font-size: 10.5px; color: #ffffffb8; } em { overflow: hidden; font-style: normal; text-overflow: ellipsis; white-space: nowrap; }
  .cells { justify-content: center; padding: 0 9px; } .cells.led { background-image: none; } .cells.white { color: #fff; } .cells.low { color: #ff6a55; }
  .cells > svg { flex: none; width: 40px; height: 33px; overflow: visible; } .cells > svg path { fill: none; stroke: currentColor; stroke-width: 0.82; stroke-linecap: round; }
  .clock { justify-content: center; min-width: 104px; font-variant-numeric: tabular-nums; } .clock .face { z-index: 1; display: grid; } .clock .face :global(svg) { max-width: none; } .clock, .play { position: relative; overflow: hidden; } .play > button { z-index: 1; }
  .set { z-index: 1; display: grid; gap: 4px; margin-left: 13px; padding-left: 12px; border-left: 1px solid #ffffff3d; color: #fff; } .set > span { display: flex; align-items: center; gap: 6px; } .set em { font-size: 19px; font-weight: 650; line-height: 1; } .two em { font-size: 14.5px; }
  /* On the light the figures are white in every look, so that they stay easy to read. */
  .clock:is(.lit, :has(:global(.done))), .clock:is(.lit, :has(:global(.done))) b { color: #fff; }
  /* A ringing alarm stands in the place of the hour, which keeps its room. */
  .clock.rings .face { visibility: hidden; } .clock strong { position: absolute; inset: 0 9px; z-index: 1; overflow: hidden; font-size: 15px; font-weight: 650; line-height: 50px; text-align: center; text-overflow: ellipsis; white-space: nowrap; color: #fff; }
  .led { color: #8fd4ff; background-image: radial-gradient(circle, #ffffff1f 0.9px, transparent 1.2px); background-size: 2.7px 2.7px; background-position: center; } .plain b { font-size: 24px; font-weight: 500; } .round b { color: #ff7462; font: 800 31px/1 var(--ui-font); letter-spacing: -0.09em; text-shadow: 1.5px 0 0 #8d2c20, -0.5px 0 0 #8d2c20; }
  .tile.date { display: grid; place-content: center; justify-items: center; gap: 1px; min-width: 48px; border-radius: 13px; background: #fff; color: #17171a; line-height: 1; }
  .date span { color: #d43037; font-weight: 750; font-size: 12px; }
  .date b { font-size: 27px; font-weight: 570; letter-spacing: -0.045em; }
  .week { flex-direction: column; align-items: stretch; justify-content: center; gap: 3px; padding: 0 7px; } .week p { padding: 0 3px; font-size: 10px; line-height: 1; } .week p span { color: #ffffffb8; } .days { display: flex; gap: 2px; } .days > span { display: grid; justify-items: center; width: 22px; padding: 2px 0 3px; border-radius: 6px; line-height: 1.1; } .days small { font-size: 10px; } .days b { font-size: 12px; } .days .today { background: #1666e0; } .days .today small { color: #fff; }
  /* The tile whose card is out stays lit under it. */
  button.tile[aria-expanded="true"] { background: #ffffff47; }
  .card { gap: 10px; min-width: 122px; max-width: 176px; } .card span { display: grid; min-width: 0; line-height: 1.25; } .card :is(b, small) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .card b { font-size: 13px; }
  .sky { gap: 7px; } .sky b { font-size: 19px; font-weight: 500; }
  .frame { display: block; flex: none; padding: 0; border: 0; background: none; } .photo { display: block; width: 50px; height: 50px; flex: none; border-radius: var(--in); object-fit: cover; }
  .agenda { gap: 9px; padding: 0 12px 0 7px; } .page { display: grid; width: 36px; height: 36px; overflow: hidden; border-radius: 8px; background: #fff; color: #17181b; } .page i { height: 9px; background: #ff3f34; } .page b { font-size: 17px; line-height: 25px; text-align: center; } .list { display: grid; gap: 1px; width: 152px; line-height: 1.25; } .list > span { display: flex; justify-content: space-between; gap: 8px; font-size: 11.5px; } .list em::before { content: ""; display: inline-block; width: 5px; height: 5px; margin-right: 6px; border-radius: 50%; background: #ffffff80; vertical-align: 1.5px; } .soon em::before { background: #4fd1ff; } .list b { font-variant-numeric: tabular-nums; }
  .play { gap: 14px; padding: 0 9px 0 0; } .text { display: grid; min-width: 78px; height: 50px; align-content: center; padding: 0 0 0 13px; border: 0; background: none; color: inherit; text-align: left; line-height: 1.15; } .text b { font-size: 19px; font-variant-numeric: tabular-nums; } .text .name { font-size: 15px; } .go { width: 32px; height: 32px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; background: #fff; color: #0a0c11; transition: transform 90ms; } .go:active { transform: scale(0.92); } svg path { fill: currentColor; }
  .media { gap: 9px; padding: 0 10px 0 5px; } .cover { width: 40px; height: 40px; display: grid; place-items: center; overflow: hidden; padding: 0; border: 0; border-radius: 9px; background: #ffffff1f; color: inherit; } .cover img { width: 100%; height: 100%; object-fit: cover; } .cover:hover { filter: brightness(1.2); } .song { min-width: 0; border:0;background:none;color:inherit;padding:0;text-align:left;display: grid; width: 116px; line-height: 1.25; } .song b, .song small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .song i { height: 3px; margin-top: 4px; border-radius: 2px; background: linear-gradient(90deg, #fff var(--v), #ffffff3d var(--v)); } .keys { display: flex; align-items: center; gap: 3px; } .keys button { width: 26px; height: 26px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; background: none; color: #fff; } .keys button:hover { background: #ffffff26; } .keys .round { width: 30px; height: 30px; background: #ffffff33; } .keys .star:not([aria-pressed="true"]) { opacity: 0.6; } .keys .star[aria-pressed="true"] { background: #fff; color: #0a0c11; } .working i { animation: working 1.1s ease-in-out infinite alternate; } @keyframes working { from { opacity: 0.35; } } .keys svg { width: 12px; }
  .graph { flex-direction: column; align-items: stretch; justify-content: center; gap: 4px; width: 108px; padding: 0 9px; } .graph.net { width: 132px; } .graph p { font-size: 10.5px; white-space: nowrap; } .graph span { font-variant-numeric: tabular-nums; } .graph svg { width: 100%; height: 21px; overflow: visible; } .graph path { fill: none; stroke-width: 1.8; vector-effect: non-scaling-stroke; stroke-linejoin: round; stroke-linecap: round; }
  .busy { flex-direction: column; justify-content: center; gap: 1px; padding: 0 10px; } .busy > span { display: grid; grid-template-columns: 13px 76px 30px 48px; align-items: center; gap: 5px; font-size: 10px; line-height: 14px; } .busy b { font-weight: 500; text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .dock, .icon { position: relative; display: flex; align-items: center; } .dock { gap: 4px; } .dock button { position: relative; width: 50px; height: 58px; display: grid; place-items: center; padding: 0 0 4px; border: 0; border-radius: var(--in); background: none; transition: transform 120ms cubic-bezier(0.2, 0.78, 0.2, 1); } .dock button:hover { transform: translateY(-3px); } .dock button:active { filter: brightness(0.7); } .dock img { width: 46px; height: 46px; } .dot { position: absolute; bottom: 1px; left: 50%; width: 4px; height: 4px; margin-left: -2px; border-radius: 50%; background: #fff; } .badge { position: absolute; top: 0; right: 0; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 9px; background: #d92d20; font-size: 11px; line-height: 18px; text-align: center; }
</style>
