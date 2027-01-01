<script lang="ts">
  /**
   * The scene behind the desktop icons. The only pictures in it are the cover the player hands over and the user's own
   * photo. The window gets no mouse: the page says which parts can be touched, and the host tells what the pointer does
   * there.
   */
  import { onMount } from "svelte";
  import { call, hearHand, hearSound, subscribe, type AmbientState, type Hand, type Settings } from "./lib/api";
  import { follow } from "./look/paint";
  import { place } from "./look/place.svelte";
  import { Pulse } from "./look/pulse";
  import { reason } from "./look/song";
  import { tick } from "./lib/tick";
  import Tune, { type Hands } from "./look/Tune.svelte";

  let s = $state.raw<AmbientState | null>(null);
  let shown = $state(false);
  const win=navigator.userAgent.includes("Windows");
  let visible = $state(true);
  let reduced = $state(false);
  const pulse = new Pulse();
  let hands = $state<Hands>({ down: "", over: "", busy: false, note: "", lists: null });

  onMount(() => {
    const load = async () => {
      s = await call("media.status", {}).catch(() => null);
      reduced = (await call("settings.get", {}).catch(() => null))?.motion === "reduced" || matchMedia("(prefers-reduced-motion: reduce)").matches;
    };
    void load();
    const off = follow(["motion"]);
    const stop = subscribe(({ type, payload }) => {
      if (type === "ambient.changed") s = { ...(payload as AmbientState), players: s?.players ?? [] };
      else if (type === "ambient.fade") {requested=(payload as {on:boolean}).on;shown=requested && painted}
      else if (type === "ambient.visible") visible = (payload as { visible: boolean }).visible;
      else if (type === "settings.changed") reduced = (payload as Settings).motion === "reduced" || matchMedia("(prefers-reduced-motion: reduce)").matches;
    }, () => void load());
    const quiet = hearSound((levels) => pulse.hear(levels)), free = hearHand(touch);
    return () => { off(); void stop.then((f) => f()); void quiet.then((f) => f()); void free.then((f) => f()); };
  });

  const playing = $derived(s?.track?.state === "playing");

  let awake = $state(!document.hidden);
  $effect(() => {
    const update = () => { awake = !document.hidden; };
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  });
  const active = $derived(visible && awake && (!win || shown));
  const at = place(() => s?.track, () => active);

  // ---- the figure of the song under the pointer
  /** Where the pointer is on it, from 0 to 1, and where the song is being pulled to, in seconds. */
  let aim = $state<number | null>(null), pulled = $state<number | null>(null), held = $state(false);
  let rolls = 0;
  const seconds = $derived(s?.track?.seconds ?? 0);
  const exact = () => pulled ?? at.exact();
  function pull(to: number) {
    const next = Math.min(Math.max(0, seconds - 1), Math.max(0, to));
    if (pulled !== null && Math.floor(next / 10) !== Math.floor(pulled / 10)) tick();
    pulled = next;
  }
  async function let_go() {
    held = false;
    const to = pulled;
    if (to === null) return;
    try { s = { ...(await call("media.seek", { seconds: to })), players: s?.players ?? [] }; } catch (e) { hands.note = reason(e); rest(4000); }
    if (pulled === to) pulled = null;
  }
  let dragBox: DOMRect | undefined;
  let icons: DOMRect[] = [];
  function touch(h: Hand) {
    if (h.kind === "icons") {
      const k = h.scale;
      icons = h.icons.map(([x,y,right,bottom]) => new DOMRect(x/k,y/k,(right-x)/k,(bottom-y)/k));
      tell();
      return;
    }
    if (win) {
      if (h.kind === "down" && !document.elementsFromPoint(h.x,h.y).some(e => e.closest(".remote"))) return;
      const hit = document.elementsFromPoint(h.x,h.y).map(e => e.closest<HTMLElement>(".remote [data-spot]")).find(Boolean);
      if (h.kind === "over" || h.kind === "out") {
        hands.over = h.kind === "over" ? (hit?.dataset["spot"] ?? "") : "";
      }
      if (hit && h.kind === "down" && hit.ariaDisabled !== "true") void press(hit.dataset["spot"]!);
      if (hit || h.kind === "over" || h.kind === "out") return;
    }
    const el = document.elementsFromPoint(h.x, h.y).map((e) => e.closest<HTMLElement>("[data-spot], [data-clock]")).find(Boolean), figure = document.querySelector("[data-clock]")?.getBoundingClientRect();
    const wheel = el?.closest(".wheel")?.getBoundingClientRect();
    const target = held ? dragBox : wheel ?? el?.closest("[data-clock]")?.getBoundingClientRect() ?? figure;
    const share = target ? Math.min(1, Math.max(0, (h.x - target.x) / target.width)) : 0;
    const on = (held || el?.dataset["clock"] !== undefined) && seconds > 0, spot = el?.dataset["spot"] ?? "";
    if (h.kind === "out") { hands.over = ""; if (!held) aim = null; }
    else if (h.kind === "over") { if (hands.over !== spot) hands.over = spot; aim = on ? share : null; }
    else if (h.kind === "down") {
      if (on) { dragBox = target; held = true; aim = share; tick(true); pull(share * seconds); }
      else if (spot && el?.getAttribute("aria-disabled") !== "true") void press(spot);
    } else if (h.kind === "drag") { if (held) { aim = share; pull(share * seconds); } }
    else if (h.kind === "up") { if (held) void let_go(); }
    else if (h.kind === "roll" && on && !held) {
      // Two fingers move it finely; it goes there once they rest.
      pull((exact() ?? 0) + h.by * 0.12);
      aim = (pulled ?? 0) / seconds;
      clearTimeout(rolls);
      rolls = window.setTimeout(() => void let_go(), 350);
    }
  }

  let later = 0;
  /** Says something for a moment, and puts the list away after a while in which nobody chose. */
  function rest(ms: number) { clearTimeout(later); later = window.setTimeout(() => { hands.note = ""; hands.lists = null; }, ms); }
  async function press(id: string) {
    if (hands.busy || !s) return;
    hands.down = id;
    setTimeout(() => { if (hands.down === id) hands.down = ""; }, 180);
    hands.busy = true;
    hands.note = "";
    try {
      if (id === "play") await call("media.control", { action: "play_pause" });
      else if (id === "next") await call("media.control", { action: "next" });
      else if (id === "back") await call("media.control", { action: "previous" });
      else if (id === "star") await call("media.like", { on: s.liked !== true });
      else if (id === "plus") hands.lists = hands.lists ? null : await call("media.playlists", {});
      else if (id.startsWith("list:")) {
        const { outcome } = await call("media.add", { playlist: id.slice(5) });
        hands.lists = null;
        hands.note = outcome === "new" ? "추가했습니다" : "이미 있는 곡입니다";
      }
    } catch (e) { hands.note = id === "star" || id.startsWith("list:") ? "음악 앱이 받지 않았습니다" : reason(e); }
    hands.busy = false;
    rest(hands.lists ? 15_000 : 4000);
  }

  // Which parts can be touched, told again whenever something of the scene may have moved.
  $effect(()=>{
    if(!all || !win || painted || !s)return;
    const cover=s?.cover;
    let cancelled=false;
    const ready=async()=>{
      await document.fonts.ready;
      if(cancelled)return;
      const imgs=[...document.querySelectorAll<HTMLImageElement>(".all img")];
      if(cover){const img=new Image();img.src=cover;imgs.push(img)}
      await Promise.allSettled(imgs.map(i=>i.decode()));
      if(cancelled)return;
      await new Promise(resolve=>setTimeout(resolve,17));
      if(cancelled)return;
      painted=true;
      shown=requested;
      told="";
      tell();
    };
    const later=setTimeout(()=>void ready(),20);
    return ()=>{cancelled=true;clearTimeout(later);};
  });
  let painted=false;
  let requested=false;
  let told = "";
  function tell() {
    const selector = win ? ".wheel, .clock" : "[data-area]";
    const areas = !visible || (!win && !s?.pressable) ? [] : [...document.querySelectorAll<HTMLElement>(selector)].map(el => {
      const r = el.getBoundingClientRect();
      const pad = el.dataset["clock"] !== undefined ? 0.02 * innerHeight : 0;
      const bottom = el.classList.contains("wheel") ? r.top + r.height * 0.37 : r.bottom;
      return {
        x: Math.round(r.left - pad), y: Math.round(r.top - pad),
        w: Math.round(r.width + 2 * pad), h: Math.round(Math.min(innerHeight, bottom + pad) - r.top + pad),
      };
    }).filter(a => a.w > 0 && a.h > 0);
    const dock = visible ? document.querySelector<HTMLElement>(".remote") : null;
    if (dock) {
      const bars = [...document.querySelectorAll<HTMLElement>(".wheel,.disc,.total,.names,.pane,.photo,.card")];
      const obstacles = bars.map(el => el.getBoundingClientRect()).filter(r => r.width && r.height).concat(icons);
      const w = dock.offsetWidth, h = dock.offsetHeight;
      const x = Math.max(0, Math.min(innerWidth * .03, innerWidth - w));
      const y = Math.max(0, innerHeight - h - innerHeight * .02);
      const slots = [[x, y], [x, innerHeight * .58], [innerWidth-w-x, y], [x, 0], [innerWidth/2-w/2, 0]];
      for (let b = y; b >= 0; b -= h + 8) {
        for (let a = x; a + w <= innerWidth; a += 24) slots.push([a,b]);
      }
      const free = slots.find(([a = 0,b = 0]) => a >= 0 && a + w <= innerWidth && b + h <= innerHeight &&
        obstacles.every(r => a + w <= r.left || a >= r.right || b + h <= r.top || b >= r.bottom));
      dock.style.visibility = free ? "visible" : "hidden";
      dock.style.left = (free?.[0] ?? x) + "px";
      dock.style.top = (free?.[1] ?? y) + "px";
      dock.classList.toggle("above", (free?.[1] ?? y) + h + 24 > innerHeight);
    }
    const box = dock?.style.visibility === "visible" ? dock.getBoundingClientRect() : null;
    const remote = box ? { x:box.x, y:box.y, w:box.width, h:box.height } : undefined;
    if (!win && remote && s?.pressable) areas.push(remote);
    const now = JSON.stringify({areas,remote,painted});
    if (now === told) return;
    told = now;
    void call("ambient.areas", { areas,...(remote ? {remote} : {}),ready:painted }).catch(() => (told = ""));
  }
  let all = $state<HTMLElement>();
  $effect(() => {
    if (!win) return;
    const reflow = () => requestAnimationFrame(tell);
    window.addEventListener("resize", reflow);
    return () => window.removeEventListener("resize", reflow);
  });
  $effect(() => {
    void [s, visible, hands.lists, hands.note];
    const later = requestAnimationFrame(tell);
    // While nothing is drawn there are no frames either.
    if (!visible) tell();
    return () => cancelAnimationFrame(later);
  });
  $effect(() => { if (!all) return; const o = new ResizeObserver(tell); o.observe(all); return () => o.disconnect(); });
</script>

{#if s}<div class={["all",{shown:shown||!win,reduced,win}]} bind:this={all}><Tune {s} desktop {active} {reduced} moving={active && !reduced && playing && s.prefs.sound} position={pulled ?? at.now} {exact} {aim} {held} {pulse} hands={s.pressable ? hands : null} remoteHands={win || s.pressable ? hands : null} /></div>{/if}

<style>
  :global(:root[data-page="ambient"]), :global([data-page="ambient"] body) { background: transparent; }
  .all { position:fixed; inset:0; }
  .win {background:transparent}
  .win :global(:is(.fan,.song img,.names,.song p)) {opacity:0;transition:opacity 200ms ease-in-out,scale 300ms ease-in-out}
  .win :global(:is(.fan,.song img)){scale:.965;transition-delay:65ms}
  .win.shown :global(:is(.fan,.song img,.names,.song p)){opacity:1;scale:1;transition-duration:380ms;transition-delay:115ms}
  .win.shown :global(:is(.names,.song p)){transition-delay:220ms}
  .win.reduced :global(*)  {animation:none!important;transition:none!important;scale:1!important}
</style>
