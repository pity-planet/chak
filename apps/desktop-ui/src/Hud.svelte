<script lang="ts">
  /** The sign for the volume keys and for what is switched elsewhere, on Windows. The measures and springs are those of `hud.rs`
      on the Mac: thin, black and white, because it is seen over everything else and only for a moment. */
  import { onMount } from "svelte";
  import { call, subscribe, type HudSign } from "./lib/api";
  import Dots from "./look/Dots.svelte";
  import { css, Form, hung, type Spring } from "./look/drop";
  import { follow } from "./look/paint";
  import Pix, { type Pic } from "./look/Pix.svelte";

  const WIDE = 72, LONG = 260, MIDDLE = LONG / 2, STAY = 1300, BAR = 122;
  /** Livelier than on the Mac: until a page is drawn here the hand has waited already. */
  const LIVELY: Spring = [1100, 52], CALM: Spring = [210, 28];
  const shape = (half: number, depth: number) => [MIDDLE - half, MIDDLE + half, depth];
  const NONE = shape(16, 0), LEVEL = shape(74, 16), SIGN = shape(36, 48);
  let v = $state.raw<HudSign | null>(null), out = $state(false), moves = $state(false);
  let stage: HTMLElement, form = new Form(NONE), frame = 0, leave = 0, back = 0;
  const seconds = () => performance.now() / 1000;
  const bar = $derived(v?.icon === undefined);
  function draw() {
    const now = seconds(), [from, to, depth] = form.now(now)[0] as [number, number, number];
    const place = (along: number, away: number) => [v?.side === "left" ? away : WIDE - away, along] as const;
    stage.style.clipPath = depth > 0.2 ? css([hung(from, to, depth, 0, LONG, place)]) : "inset(50%)";
    frame = form.moving(now) ? requestAnimationFrame(draw) : 0;
  }
  function bend(to: number[], s: Spring) {
    form.go(to, v?.reduce ? null : [s, s, s], seconds());
    cancelAnimationFrame(frame);
    draw();
  }
  function take(next: HudSign | null) {
    if (!next || next.turn <= (v?.turn ?? -1)) return;
    if (v && v.side !== next.side) form = new Form(NONE);
    const first = !out;
    v = next;
    // The bar is there with its level at once, and only later presses are seen on their way.
    moves = !first;
    out = true;
    const home = next.icon === undefined ? LEVEL : SIGN;
    clearTimeout(leave); clearTimeout(back);
    if (next.end && !first) {
      // The key can do no more: the form gives a little and comes back.
      const up = (next.level ?? 0) > 0.5;
      bend([home[0]! - (up ? 7 : 0), home[1]! + (up ? 0 : 7), home[2]!], [900, 60]);
      back = window.setTimeout(() => bend(home, [300, 18]), 70);
    } else bend(home, LIVELY);
    leave = window.setTimeout(() => { out = false; bend(NONE, CALM); }, STAY);
  }
  onMount(() => {
    const paint = follow(["motion", "contrast"]);
    const ask = () => void call("hud.now", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => { if (type === "hud.show") take(payload as HudSign); }, ask);
    void end.then(ask);
    // Once unseen, right after the start: the first time takes three times as long as the others.
    const warm = window.setTimeout(() => { if (v) return; take({ turn: 0, side: "right", level: 0.5, end: false, reduce: false }); clearTimeout(leave); leave = window.setTimeout(() => { out = false; bend(NONE, CALM); }, 120); }, 60);
    return () => { paint(); cancelAnimationFrame(frame); clearTimeout(warm); clearTimeout(leave); clearTimeout(back); void end.then((f) => f()); };
  });
</script>

<div class={["stage", v?.side]} bind:this={stage}>
  <div class={["what", { out, bar }]}>
    {#if bar}<div class="track"><i class={{ moves }} style:height={`${Math.min(1, Math.max(0, v?.level ?? 0)) * BAR}px`}></i></div>
    {:else}<Pix name={v?.icon as Pic} size={22} />{#if v?.number != null}<Dots text={String(v.number)} size={12} />{/if}{/if}
  </div>
</div>

<style>
  .stage { position: fixed; inset: 0; clip-path: inset(50%); background: #000; color: #fff; }
  .what { position: absolute; top: 0; bottom: 0; display: grid; align-content: center; justify-items: center; gap: 9px; width: 48px; opacity: 0; transition: opacity 100ms linear; }
  .what.bar { width: 16px; } .what.out { opacity: 1; transition: opacity 80ms ease-out 15ms; }
  .left .what { left: 0; } .right .what { right: 0; }
  .track { position: relative; width: 5px; height: 122px; border-radius: 2.5px; background: #ffffff3d; }
  i { position: absolute; left: 0; right: 0; bottom: 0; border-radius: 2.5px; background: #fff; } .moves { transition: height 170ms cubic-bezier(0.2, 0.9, 0.25, 1); }
  :global(:root[data-motion="reduced"]) :is(.what, i) { transition: none; }
</style>
