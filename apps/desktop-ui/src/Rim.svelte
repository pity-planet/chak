<script lang="ts">
  /**
   * The form a Slide Over card hangs in on Windows. It comes out of the side of the screen as a drop, opens in the middle
   * for the window of the app that lies behind it, and has a handle at its free side for whoever has only a mouse.
   */
  import { onMount } from "svelte";
  import { call, subscribe, type OverState, type RimFlow } from "./lib/api";
  import { css, Form, hung, limb, type Spring } from "./look/drop";
  import { EdgeLight } from "./look/lamp";
  import { follow } from "./look/paint";
  import Pix, { type Pic } from "./look/Pix.svelte";

  const END = 31, RIM = 6, ROW = 34, WIDE = 118, STAGE = [150, 430] as const;
  const LIVELY: Spring = [300, 25], CALM: Spring = [210, 28];
  let v = $state<RimFlow | null>(null);
  /** What else hangs here. The newest five have room. */
  let stack = $state.raw<OverState>({ items: [] });
  /** Whether this one stays when something else is chosen. */
  const kept = $derived(stack.items.some((i) => i.shown && i.kept));
  const others = $derived(stack.items.length > 1 ? stack.items.slice(-5) : []);
  let open = $state(false), lid = $state(true), settled = $state(false), over = $state(-1);
  let form: HTMLElement, ring: HTMLElement, tab: HTMLElement, glow = $state<HTMLElement>(), light: EdgeLight | null = null;
  let body = new Form([0, 0, 0, 1]), bulge = new Form([26, 0]);
  let frame = 0;
  /** Only a form that is larger than the way through it can have one: while the drop grows there is none. */
  let ringed = false;
  /** Where the drop grows to, until it is there: only then is the window of the app put behind it. */
  let goal: number[] | null = null;
  const seconds = () => performance.now() / 1000;
  const right = $derived(v?.edge !== "left");
  /** Along the side and away from the screen's edge, as points of the page. */
  const place = (along: number, far: number) => [right ? v!.w - far : far, along] as const;
  const rows = $derived<[string, Pic, string][]>(!v ? [] : [
    ["in", right ? "right" : "left", "넣기"],
    ...(v.phone ? [["disconnect", "close", "연결 끊기"] as [string, Pic, string]] : []), ["keep", "pin", kept ? "고정 풀기" : "고정"],
    ...others.map((i) => [`slot ${i.slot}`, i.shown ? "ok" : "stack", i.appName] as [string, Pic, string]),
    ...(stack.phone && !v.phone ? [["phone", "phone", "아이폰"] as [string, Pic, string]] : []), ["add", "plus", "앱 추가"],
    ...(v.phone ? [["home", "phone", "홈 화면"], ["apps", "windows", "앱 전환"], ["fetch", "copy", "복사 가져오기"], ["choose", "down", "파일 받기"], ["size", "phone", "크기"]] as [string, Pic, string][] : [["width", v.wide ? "minus" : "plus", v.wide ? "좁게" : "넓게"] as [string, Pic, string]]), ["out", "out", "창으로 꺼내기"],
  ]);
  /** The way through to the window, a hair smaller than that, so that nothing shines through between the two. */
  function hole(): string {
    const [x, y, w, h] = v!.card, a = x + 0.5, b = y + 0.5, c = x + w - 0.5, d = y + h - 0.5, r = v!.radius;
    const turn = (x: number, y: number) => `A${r} ${r} 0 0 1 ${x} ${y}`;
    return `M${a + r} ${b}H${c - r}${turn(c, b + r)}V${d - r}${turn(c - r, d)}H${a + r}${turn(a, d - r)}V${b + r}${turn(a + r, b)}Z`;
  }
  function draw() {
    if (!v) return;
    const now = seconds(), [from, to, far, drop] = body.now(now)[0] as [number, number, number, number], [half, reach] = bulge.now(now)[0] as [number, number];
    if (goal && from < goal[0]! + 4 && to > goal[1]! - 4 && far > goal[2]! - 4) { goal = null; void call("rim.covers", { turn: v.turn }).catch(() => {}); }
    // As round as what lies in it: two lines that run beside each other.
    const outline = css([hung(from, to, far, drop, v.h, place, v.phone ? v.radius + RIM : undefined)]);
    form.style.clipPath = outline;
    ring.style.clipPath = !ringed ? "inset(50%)" : outline.replace('path("', 'path(evenodd,"').replace(/"\)$/, `${hole()}")`);
    const m = v.h / 2, foot = v.card[2] + RIM - 0.5;
    tab.style.clipPath = reach > 0.3 ? css([limb({ from: m - half, to: m + half, depth: reach, at: m, thick: 10, reach: 0 }, (along, far) => place(along, foot + far))]) : "inset(50%)";
    const lights = light?.step() ?? false;
    frame = body.moving(now) || bulge.moving(now) || lights ? requestAnimationFrame(draw) : 0;
  }
  function go() { cancelAnimationFrame(frame); draw(); }
  const bend = (half: number, reach: number, s: Spring) => { bulge.go([half, reach], v?.reduce ? null : [s, s], seconds()); go(); };
  /** The light goes to the button under the pointer, and into the rim when there is none. */
  function shine(i: number) {
    if (!glow || !v) return;
    light ??= new EdgeLight(glow, STAGE[0], STAGE[1], right ? "right" : "left");
    const far = i < 0 ? -20 : WIDE / 2, y = STAGE[1] / 2 + (i < 0 ? 0 : (i + 0.5 - rows.length / 2) * ROW);
    light.aim(i < 0 ? { x: right ? STAGE[0] - far : far, y, rx: 60, ry: 40, rest: 0 } : { x: right ? STAGE[0] - far : far, y, rx: 96, ry: 60, rest: 0.55 });
    go();
  }
  function point(i: number) { if (i === over) return; over = i; if (i >= 0) shine(i); }
  function play(next: RimFlow | null) {
    if (!next || next.turn <= (v?.turn ?? -1)) return;
    const whole = [END, next.h - END, next.card[2] + RIM, 0];
    if (next.edge !== v?.edge) { light?.off(); light = null; }
    v = next;
    if (next.way !== "open") goal = null;
    if (next.way === "open") { lid = false; settled = ringed = true; bend(26, 16, LIVELY); return; }
    if (next.way === "none") { form.style.clipPath = ring.style.clipPath = tab.style.clipPath = "inset(50%)"; lid = true; settled = open = ringed = false; cancelAnimationFrame(frame); return; }
    if (next.way === "come" || next.way === "stay") {
      const m = next.h / 2, still = next.reduce || next.way === "stay";
      if (!still) body = new Form([m - 34, m + 34, 0, 1]);
      body.go(whole, still ? null : [[290, 33], [290, 33], [360, 36], [150, 23.5]], seconds());
      const clear = () => { lid = false; settled = ringed = true; bend(26, 16, LIVELY); };
      if (still) clear(); else { lid = true; settled = ringed = false; bulge = new Form([26, 0]); goal = whole; }
      go();
    } else if (next.way === "shut") { open = false; lid = true; settled = false; bend(26, 0, CALM); }
    else if (next.way === "go") { ringed = false; const m = next.h / 2; body.go([m - 34, m + 34, 0, 1], [[520, 45], [520, 45], [520, 45], [520, 45]], seconds()); go(); }
  }
  let leaving = 0;
  function unfold() {
    clearTimeout(leaving);
    if (open || !settled) return;
    open = true;
    void call("rim.open", { on: true, half: (rows.length * ROW) / 2 });
    bend((rows.length * ROW) / 2 + 6, WIDE, LIVELY);
  }
  function fold() {
    clearTimeout(leaving);
    leaving = window.setTimeout(() => { if (!open) return; open = false; over = -1; shine(-1); void call("rim.open", { on: false }); if (settled) bend(26, 16, CALM); }, 300);
  }
  /** Several steps may follow each other, so the handle stays open. */
  const size = (what: string) => void call("over.tool", { what }).catch(() => {});
  function pick(what: string) { open = false; over = -1; shine(-1); void call("rim.open", { on: false }); if (settled) bend(26, 16, CALM); const slot = /^slot (\d+)$/.exec(what); void (slot ? call("over.show", { slot: Number(slot[1]) }) : call("over.tool", { what })).catch(() => {}); }
  onMount(() => {
    const paint = follow(["motion", "contrast"]);
    const list = () => void call("over.list", {}).then((s) => (stack = s), () => {});
    const ask = () => { void call("rim.flow", {}).then(play, () => {}); list(); };
    const end = subscribe(({ type, payload }) => { if (type === "rim.flow") play(payload as RimFlow); else if (type === "over.changed") stack = payload as OverState; }, ask);
    void end.then(ask);
    return () => { paint(); cancelAnimationFrame(frame); void end.then((f) => f()); };
  });
</script>

<div class={["form", { lid }]} bind:this={form}></div>
<div class="ring" bind:this={ring}></div>
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="tab" bind:this={tab} onpointerenter={unfold} onpointerleave={fold}>
  {#if v}
    <div class="light" bind:this={glow} style:left={`${right ? v.card[0] - RIM - STAGE[0] : v.card[0] + v.card[2] + RIM}px`}></div>
    <div class={["stage", { right }]} style:left={`${right ? v.card[0] - RIM - WIDE : v.card[0] + v.card[2] + RIM}px`} style:width={`${WIDE}px`}>
      <span class={["sign", { gone: open }]}><Pix name={kept ? "pin" : right ? "right" : "left"} size={11} /></span>
      <div class={["rows", { open }]} style:height={`${rows.length * ROW}px`}>
        {#each rows as [id, pic, name], i (id)}
          {#if id === "size"}
            <div class="two" role="group" aria-label={name} onpointerenter={() => point(i)}>{#each [["smaller", "minus", "작게"], ["larger", "plus", "크게"]] as const as [to, sign, say] (to)}<button type="button" tabindex={open ? 0 : -1} aria-label={say} title={say} onclick={() => (open ? size(to) : unfold())}><Pix name={sign} size={11} /></button>{/each}</div>
          {:else}
            <button type="button" title={name} aria-current={pic === "ok" || undefined} tabindex={open ? 0 : -1} onpointerenter={() => point(i)} aria-pressed={id === "keep" ? kept : undefined} onclick={() => (!open ? unfold() : id === "keep" ? size(id) : pick(id))}><Pix name={pic} size={11} /><span class="name">{name}</span></button>
          {/if}
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .form, .ring { position: fixed; inset: 0; background: #000; clip-path: inset(50%); pointer-events: none; }
  .form { opacity: 0; transition: opacity 170ms; } .form.lid { opacity: 1; transition: opacity 70ms; }
  .tab { position: fixed; inset: 0; background: #000; clip-path: inset(50%); color: #fff; }
  .stage { position: absolute; top: 0; bottom: 0; }
  .sign { position: absolute; top: 50%; left: 8px; translate: -50% -50%; transition: opacity 200ms 120ms; } .right .sign { left: auto; right: 8px; translate: 50% -50%; } .gone { opacity: 0; transition: opacity 80ms; }
  .rows { position: absolute; top: 50%; left: 8px; right: 8px; translate: 0 -50%; opacity: 0; pointer-events: none; transition: opacity 80ms; } .rows.open { opacity: 1; pointer-events: auto; transition: opacity 200ms 80ms; }
  .light { position: absolute; top: calc(50% - 215px); width: 150px; height: 430px; pointer-events: none; } .light :global(.glow) { display: block; width: 100%; height: 100%; }
  .name { overflow: hidden; text-overflow: ellipsis; }
  .two { display: flex; gap: 4px; } .two button { justify-content: center; padding: 0; background: #ffffff1f; }
  button { position: relative; display: flex; align-items: center; gap: 7.5px; width: 100%; height: 30px; margin: 2px 0; padding: 0 0 0 10.5px; border: 0; border-radius: 15px; background: none; color: #fff; font-size: 12px; font-weight: 500; text-align: left; white-space: nowrap; } button:hover { background: #ffffff33; }
</style>
