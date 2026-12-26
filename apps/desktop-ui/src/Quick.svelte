<script module lang="ts">
  import type { Brightness } from "./lib/api";

  export function follow(display: Brightness | null, change: { displayId?: string; level?: number | null }) {
    if (!display || display.displayId !== change.displayId || change.level === undefined) return display;
    return { ...display, level: change.level };
  }
</script>

<script lang="ts">
  /** Corner dial and edge slider: two shapes for the same control. */
  import { onMount } from "svelte";
  import { call, subscribe, type Audio, type DialJob, type Slider } from "./lib/api";
  import { Control } from "./lib/control.svelte";
  import { turn } from "./lib/throttle";
  import { tick } from "./lib/tick";
  import { JOBS, stepped } from "./look/jobs";
  import Ground from "./look/Ground.svelte";
  import type { Name } from "./look/light";
  import { flow, push } from "./look/light.svelte";
  import Pix, { type Pic } from "./look/Pix.svelte";

  let { shape }: { shape: "dial" | "slider" } = $props();
  const control = new Control();
  /** Degrees the wheel turns from nothing to full: part of an arc in the corner, once around when it was pulled out. */
  const SWEEP = 120;
  let free = $state(false);
  let edge = $state<"left" | "right">("right");
  let notch = $state(0.02);
  let reverse = $state(1);
  let look = $state<"light" | "plain">("light");
  /** A palette with one ink on one ground has no light in it. */
  let inked = $state(false);
  /** The bar at the edge is thin, black and white in every look; the light belongs to the dial. */
  const lit = $derived(shape === "dial" && look === "light" && !inked);
  /** What is turned now, and what else the person wants in the dial. */
  let job = $state<DialJob>("volume");
  let holds = $state<DialJob[]>(["volume", "brightness", "timer"]);
  /** Minutes for a timer. That is no value of the system, so it lives here. */
  const timing = $derived(job === "timer");
  /** Turned step by step, without a value in between: songs and desktops. */
  const steps = $derived(job === "tracks" || job === "desktops");
  /** How far those have been turned in all, for the scale, and since the last step. */
  let rolled = $state(0);
  let trouble = $state("");
  let minutes = $state(10);
  const HOUR = 60;
  /** The slider is seen only once it knows its side and what it holds, so that nothing on it jumps. */
  let placed = $state(false);
  function take(s: Slider) {
    if (shape !== "slider") return;
    edge = s.edge;
    job = s.target;
    if (s.target !== "timer" && s.target !== control.target) control.switchTo(s.target);
    placed = true;
  }

  onMount(() => {
    void control.load();
    name();
    const prefs = () => void call("slide.get", {}).then((p) => { edge = p.edge; take(p.slider); notch = p.dialStep; reverse = p.dialReverse ? -1 : 1; look = p.dialLook; if (shape === "dial") { holds = p.dialHolds; if (!holds.includes(job)) begins(); } inked = !["neutral", undefined].includes(document.documentElement.dataset.palette); }, () => (placed = true));
    prefs();
    const stop = subscribe(({ type, payload }) => {
      if (type === "slide.visibility") { const v = payload as { visible: boolean; free: boolean; slider: Slider }; if (v.free !== free) name(); free = v.free; take(v.slider); if (v.visible) { void control.load(); if (shape === "dial") begins(); prefs(); name(); arrive(); } }
      else if (type === "control.changed") {
        const change = payload as { audio?: Audio; displayId?: string; level?: number | null };
        if (change.audio) control.heard(change.audio);
        else control.display = follow(control.display, change);
      }
    }, () => void control.load());
    return () => void stop.then((f) => f());
  });

  const level = $derived(steps ? 0.5 : timing ? minutes / HOUR : control.value);
  const percent = $derived(steps ? null : timing ? minutes : control.value === null ? null : Math.round(control.value * 100));
  const usable = $derived(steps || timing || control.actual !== null);
  /** Every notch is felt under the finger. */
  let notched: number | null = null;
  $effect(() => {
    const v = level; if (v === null || steps) { notched = null; return; }
    const n = Math.round(v / (timing ? 1 / HOUR : notch));
    if (notched !== null && n !== notched) tick(n % 10 === 0);
    notched = n;
  });
  /** The first one is what the dial opens with. */
  function begins() { take2(holds[0] ?? "volume"); }
  function take2(next: DialJob) { job = next; trouble = ""; rolled = 0; if (next === "volume" || next === "brightness") control.switchTo(next); name(); }
  async function go(by: number) {
    tick(true);
    trouble = "";
    try { await (job === "tracks" ? call("media.control", { action: by > 0 ? "next" : "previous" }) : call("desktop.step", { direction: by > 0 ? "next" : "previous" })); }
    catch (e) { trouble = e instanceof Error ? e.message : "실행하지 못했습니다."; }
  }
  /** Turned by so many degrees. */
  function roll(by: number) { const [n, rest] = stepped(rolled, by); rolled = rest; if (n) void go(n); }
  function set(v: number) {
    if (steps) return;
    if (timing) minutes = Math.round(Math.min(1, Math.max(0, v)) * HOUR);
    else control.set(v);
  }
  function step(by: number) {
    if (steps) void go(Math.sign(by));
    else if (timing) minutes = Math.min(HOUR, Math.max(0, minutes + (Math.abs(by) >= 0.1 ? 5 : 1) * Math.sign(by)));
    else if (control.value !== null) control.set(control.value + by);
  }
  const begin = () => void call("timer.start", { plan: { kind: "countdown", seconds: Math.max(1, minutes) * 60 } }).then(close, () => {});
  function onKey(e: KeyboardEvent) {
    if (choosing) {
      const to = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (to) { point((at + to + holds.length) % holds.length); e.preventDefault(); }
      else if (e.key === "Enter" || e.key === " ") { choose(at); e.preventDefault(); }
      return;
    }
    const by = { ArrowUp: notch, ArrowRight: notch, ArrowDown: -notch, ArrowLeft: -notch, PageUp: 0.1, PageDown: -0.1 }[e.key];
    if (by) step(by);
    else if (e.key === "Home") set(0);
    else if (e.key === "End") set(1);
    else if (e.key === "Enter" && timing) begin();
    else if (e.key === " ") ask();
    else if (e.key.toLowerCase() === "s" && control.problem && !timing && !steps) void call("permissions.open", { id: "displays" }).catch(() => {});
    else if (e.key.toLowerCase() === "m" && job === "volume" && control.target === "volume") void control.mute();
    else return;
    e.preventDefault();
  }
  function onWheel(e: WheelEvent) {
    e.preventDefault();
    if (choosing) { spun += e.deltaY; if (Math.abs(spun) >= 40) { point((at + Math.sign(spun) + holds.length) % holds.length); spun = 0; } return; }
    if (steps) { roll((-e.deltaY * reverse) / 4); return; }
    step(-Math.sign(e.deltaY) * reverse * Math.min(notch * 1.5, Math.abs(e.deltaY) / 900));
  }

  function grab(e: PointerEvent) {
    if (e.button !== 0 || !usable || choosing) return;
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    // The dial's centre is the corner of the screen it sits in.
    const mid = free ? [box.left + box.width / 2, box.top + box.height / 2] as const : [edge === "left" ? box.left : box.right, box.top] as const;
    const angle = (p: PointerEvent) => (Math.atan2(p.clientY - mid[1], p.clientX - mid[0]) * 180) / Math.PI;
    const along = (p: PointerEvent) => 1 - (p.clientY - box.top) / box.height;
    let last = angle(e);
    let at = level ?? 0, turned = shape === "slider";
    if (shape === "slider") set(along(e));
    const move = (p: PointerEvent) => {
      if (shape === "slider") return set(along(p));
      const now = angle(p);
      if (steps) { roll(turn(last, now) * (free || edge === "left" ? 1 : -1) * reverse); last = now; return; }
      // The scale follows the finger, so the mark reads higher when it is pushed away.
      at = Math.min(1, Math.max(0, at + (free ? turn(last, now) / 360 : (turn(last, now) / SWEEP) * (edge === "left" ? 1 : -1)) * reverse));
      last = now;
      turned = true;
      set(at);
    };
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    el.addEventListener("pointermove", move);
    // A kitchen timer runs once it was turned and is let go.
    el.addEventListener("pointerup", () => { el.removeEventListener("pointermove", move); if (timing && turned && minutes) begin(); }, { once: true });
    el.addEventListener("pointercancel", () => el.removeEventListener("pointermove", move), { once: true });
  }
  const label = $derived(JOBS[job][0]);
  /** What cannot be turned on this computer is passed over instead of being shown as broken. */
  const can = $derived((shape === "slider" ? (["volume", "brightness", "timer"] as DialJob[]) : holds).filter((id) => (id === "volume" ? control.audio?.level != null : id === "brightness" ? control.display?.level != null : true)));
  const next = $derived(can[(can.indexOf(job) + 1) % can.length] ?? "volume");
  // ---- choosing: what the dial holds stands around it, in the place of the scale
  let choosing = $state(false), at = $state(0), spun = 0;
  function point(i: number) { if (i !== at) tick(); at = i; }
  function choose(i: number) { const to = holds[i]; choosing = false; if (to) take2(to); }
  function ask() {
    if (shape === "slider" || holds.length < 3) { swap(); return; }
    if (choosing) { choose(at); return; }
    at = Math.max(0, holds.indexOf(job)); choosing = true;
  }
  /** Where the sign of one of them stands. */
  const place = (i: number) => (free ? round((i / holds.length) * 360, 70) : spot(12 + (66 * i) / Math.max(1, holds.length - 1), 105));
  const pic = $derived<Pic>(job === "volume" && control.audio?.muted ? "mute" : JOBS[job][1]);
  /** After a change of subject its sign stands where the number is, for a moment. */
  let named = $state(true);
  let naming = 0;
  const name = () => { named = true; clearTimeout(naming); naming = window.setTimeout(() => (named = false), 1100); };
  function swap() {
    // It may belong to the other side of the screen, so the host takes the slider there and then tells.
    if (shape === "slider") { if (next === "volume" || next === "brightness" || next === "timer") void call("quick.switch", { target: next }).catch(() => {}); return; }
    take2(next);
  }
  const R = 132;
  /** Places on arcs around the screen corner; 0 is along the top, 90 is straight down. */
  const spot = (deg: number, r: number) => { const a = (deg * Math.PI) / 180; const x = Math.cos(a) * r; return [edge === "left" ? x : R - x, Math.sin(a) * r] as const; };
  /** Places on the whole dial; 0 is up, clockwise. */
  const C = 94;
  const round = (deg: number, r: number) => { const a = ((deg - 90) * Math.PI) / 180; return [C + Math.cos(a) * r, C + Math.sin(a) * r] as const; };
  /** The hub is the handle: a click changes the subject, a pull takes the dial along. */
  let pulled = false;
  function pull(e: PointerEvent) {
    if (e.button !== 0 || shape !== "dial") return;
    const el = e.currentTarget as HTMLElement, from = [e.clientX, e.clientY] as const;
    const stop = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", stop); };
    const move = (p: PointerEvent) => { if (Math.hypot(p.clientX - from[0], p.clientY - from[1]) > 5) { stop(); pulled = true; void call("quick.tear", {}).catch(() => {}); } };
    pulled = false;
    el.setPointerCapture(e.pointerId);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", stop);
  }
  // ---- the light. It is where the value is, and goes along when the value changes.
  const hue = $derived<Name>(!usable ? "black" : JOBS[job][2]);
  /** Its place as parts of the window. */
  const home = $derived.by((): readonly [number, number] => {
    const v = level ?? 0;
    if (free) { const [x, y] = round(v * 360, 56); return [x / 188, y / 188]; }
    const [x, y] = spot(45, 80 + 12 * v);
    return [edge === "left" ? x / 164 : (x + 32) / 164, y / 164];
  });
  /** How far it reaches in the corner: it grows with the value and is black where the dial meets the frame. */
  const reach = $derived((66 + 26 * (level ?? 0)) / 164);
  const quiet = $derived(job === "volume" && control.audio?.muted);
  const bright = $derived(level === null ? 0.24 : quiet ? 0.5 : 0.5 + 0.2 * level);
  let before: number | null = null;
  $effect(() => {
    const now = level;
    const by = now === null || before === null ? 0 : now - before;
    before = now;
    if (!by || !lit) return;
    if (free) return;
    // In the corner the scale turns past a mark that stays, and it takes the light along until it is let go.
    const k = Math.max(-900, Math.min(900, by * 9000));
    push(null, edge === "left" ? k : -k, -k);
  });
  /** Comes in with the form, from the edge it flows out of. */
  const arrive = () => { if (lit && !free) flow(edge === "left" ? 1 : -1, 1); };
  const close = () => void call("quick.toggle", { page: shape }).catch(() => {});
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); close(); } }} />

<div class={["quick", shape, edge, { free: free && shape === "dial", lit, waits: shape === "slider" && !placed }]}>
  {#if lit}<Ground {hue} x={home[0]} y={home[1]} rest={bright} full={1} rx={free ? 0.72 : reach} ry={free ? 0.72 : reach} />{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="face" role="slider" tabindex={usable ? 0 : -1} aria-label={timing || steps ? label : `${control.name} ${label}`} aria-orientation={shape === "slider" ? "vertical" : undefined}
    aria-valuemin="0" aria-valuemax={timing ? HOUR : 100} aria-valuenow={percent ?? 0} aria-valuetext={steps ? "돌려서 넘기기" : percent === null ? "조절할 수 없음" : timing ? `${percent}분` : `${percent}%`} aria-disabled={!usable}
    onkeydown={onKey} onwheel={onWheel} onpointerdown={grab}>
    {#if choosing}
      <svg viewBox={free ? "0 0 188 188" : `0 0 ${R} ${R}`} aria-hidden="true"></svg>
    {:else if shape === "dial" && free}
      <svg viewBox="0 0 188 188" aria-hidden="true">
        {#each { length: 36 } as _, i (i)}{const from = $derived(round(i * 10 + (steps ? rolled : 0), 66))}{const to = $derived(round(i * 10 + (steps ? rolled : 0), 79))}<line x1={from[0]} y1={from[1]} x2={to[0]} y2={to[1]} class={{ on: steps ? false : level !== null && i / 36 < level - 1e-6 }} />{/each}
  <path class={["peak", { gone: steps }]} d={`M${round((level ?? 0) * 360, 82).join(" ")}L${round((level ?? 0) * 360 - 3.4, 90).join(" ")}L${round((level ?? 0) * 360 + 3.4, 90).join(" ")}Z`} />
      </svg>
    {:else if shape === "dial"}
      <svg viewBox={`0 0 ${R} ${R}`} aria-hidden="true">
        {#each { length: 26 } as _, i (i)}
          {const deg = $derived(45 + (i / 25 - (level ?? 0)) * SWEEP + (steps ? (rolled / 45) * (SWEEP / 25) * 3 : 0))}
          {#if deg > -3 && deg < 93 && Math.abs(deg - 45) > 2.6}
            {const from = $derived(spot(deg, 104))}
            {const to = $derived(spot(deg, 115))}
            <line x1={from[0]} y1={from[1]} x2={to[0]} y2={to[1]} class={{ lit: !steps && level !== null && i / 25 <= level + 1e-6 }} />
          {/if}
        {/each}
        <path class="now" d={`M${spot(45, 101).join(" ")}L${spot(45, 118).join(" ")}`} /><path class="peak" d={`M${spot(45, 121).join(" ")}L${spot(42.4, 129).join(" ")}L${spot(47.6, 129).join(" ")}Z`} />
      </svg>
    {:else}<i style:height={`${(level ?? 0) * 100}%`}></i>{/if}
  </div>
  {#if choosing}
    <div class="jobs" role="radiogroup" aria-label="다이얼로 조절할 것">{#each holds as id, i (id)}{const p = $derived(place(i))}<button type="button" role="radio" aria-checked={i === at} aria-label={JOBS[id][0]} title={JOBS[id][0]} style:left={`${free ? p[0] : edge === "left" ? p[0] : p[0] + 32}px`} style:top={`${p[1]}px`} onpointerenter={() => point(i)} onclick={() => choose(i)}><Pix name={JOBS[id][1]} size={15} /></button>{/each}</div>
  {/if}
  <button class={["badge", { word: choosing }]} type="button" onpointerdown={pull} aria-label={choosing ? `${JOBS[holds[at] ?? "volume"][0]} 선택` : `${label} ${percent ?? ""}. 누르면 다른 기능을 고릅니다`} title={trouble || control.problem || label} onclick={(e) => { if (pulled && e.detail) return; if (control.problem && job === "brightness") void call("permissions.open", { id: "displays" }).catch(() => {}); ask(); }}>{#if choosing}<span>{JOBS[holds[at] ?? "volume"][0]}</span>{:else if named || steps || shape === "slider"}<Pix name={trouble || (control.problem && !timing && !steps) ? "close" : pic} size={shape === "slider" ? 13 : 16} />{:else}{percent ?? "–"}{/if}</button>
  {#if free && shape === "dial"}<button class="away" type="button" aria-label="다이얼 닫기" onclick={close}><Pix name="close" size={10} /></button>{/if}
  <p class="spoken" role="status">{trouble || (timing || steps ? "" : control.problem)}</p>
</div>

<style>
  .quick { position: relative; height: 100%; } .waits { visibility: hidden; } .face { touch-action: none; }
  .dial { background: var(--wheel); } .dial .face { position: absolute; top: 0; width: 132px; height: 132px; } .left .face { left: 0; } .right .face { right: 0; } .dial.free .face { inset: 0; width: auto; height: auto; }
  .quick.lit { background: none; color: #fff; --text: #fff; --mark: #fff; } .lit line { stroke-width: 2.6; opacity: 0.45; } .lit line.lit, .lit line.on { opacity: 0.95; } .lit .now { stroke-width: 4; } .dial.lit .badge { background: #00000047; } .dial.lit .badge:hover { background: #00000070; }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; }
  line { stroke: var(--text); stroke-width: 4; opacity: 0.16; } line.lit { opacity: 0.34; } .now { stroke: var(--mark); stroke-width: 4.5; } .peak { fill: var(--mark); }
  .badge { position: absolute; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; font-size: 14px; font-weight: 650; font-variant-numeric: tabular-nums; }
  .dial .badge { top: 24px; width: 40px; height: 40px; background: color-mix(in srgb, var(--text), transparent 91%); } .dial.left .badge { left: 24px; } .dial.right .badge { right: 24px; } .dial .badge:hover { background: color-mix(in srgb, var(--text), transparent 84%); }
  line.on { stroke: var(--mark); opacity: 1; } .dial.free .badge { inset: 0; width: 52px; height: 52px; margin: auto; font-size: 17px; cursor: grab; }
  .gone { opacity: 0; } .badge.word { font-size: 10.5px; line-height: 1.1; word-break: keep-all; }
  .jobs { position: absolute; inset: 0; animation: out 180ms cubic-bezier(0.2, 0.78, 0.2, 1); } @keyframes out { from { opacity: 0; scale: 0.86; } } .jobs button { position: absolute; display: grid; place-items: center; width: 30px; height: 30px; margin: -15px 0 0 -15px; padding: 0; border: 0; border-radius: 50%; background: color-mix(in srgb, var(--text), transparent 88%); color: inherit; transition: background-color 90ms, transform 90ms; } .jobs button[aria-checked="true"] { background: #fff; color: #0a0c11; transform: scale(1.12); } .jobs :global(svg) { position: static; width: 15px; height: 15px; }
  .away { position: absolute; left: 50%; bottom: 40px; width: 22px; height: 22px; margin-left: -11px; padding: 0; border: 0; border-radius: 50%; background: none; opacity: 0; } .away { display: grid; place-items: center; } .away :global(svg) { position: static; width: 10px; height: 10px; } .free:hover .away, .away:focus-visible { opacity: 0.7; }
  .slider { background: #000; color: #fff; } /* Thin to look at, easy to hit: the whole width takes the pointer. */
  .slider .face { position: absolute; inset: calc(50% - 70px) 0 auto; height: 116px; } .slider .face::before { content: ""; position: absolute; inset: 0 8px; border-radius: 3px; background: #ffffff5c; }
  /* The form is 22 points deep; the rest of the window is room for its swing. */
  .slider :is(.face, .badge) { width: 22px; } .slider.left :is(.face, .badge) { left: 0; right: auto; } .slider.right :is(.face, .badge) { right: 0; left: auto; }
  .slider i { position: absolute; inset: auto 8px 0; border-radius: 3px; background: #fff; transition: height 60ms linear; }
  .slider .badge { top: calc(50% + 52px); bottom: auto; height: 22px; background: none; color: #fff; }
</style>
