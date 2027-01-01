<script lang="ts">
  /** The sign for what is switched elsewhere, on Windows. The measures and springs are those of `hud.rs` on the Mac: thin,
      black and white, because it is seen over everything else and only for a moment. The bar for the sound and the light
      is drawn by the app itself, in `level.rs`: a page would sleep between two presses. */
  import { onMount } from "svelte";
  import { call, subscribe, type HudSign } from "./lib/api";
  import Dots from "./look/Dots.svelte";
  import { css, Form, hung, type Spring } from "./look/drop";
  import { follow } from "./look/paint";
  import Pix, { type Pic } from "./look/Pix.svelte";

  const WIDE = 72, LONG = 260, MIDDLE = LONG / 2, STAY = 1300;
  /** Livelier than on the Mac: until a page is drawn here the hand has waited already. */
  const LIVELY: Spring = [2600, 92], CALM: Spring = [210, 28];
  const shape = (half: number, depth: number) => [MIDDLE - half, MIDDLE + half, depth];
  const NONE = shape(16, 0), SIGN = shape(36, 48);
  let v = $state.raw<HudSign | null>(null), out = $state(false);
  let stage: HTMLElement, form = new Form(NONE), frame = 0, leave = 0;
  const seconds = () => performance.now() / 1000;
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
    v = next;
    out = true;
    clearTimeout(leave);
    bend(SIGN, LIVELY);
    leave = window.setTimeout(() => { out = false; bend(NONE, CALM); }, STAY);
  }
  onMount(() => {
    const paint = follow(["motion", "contrast"]);
    const ask = () => void call("hud.now", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => { if (type === "hud.show") take(payload as HudSign); }, ask);
    void end.then(ask);
    return () => { paint(); cancelAnimationFrame(frame); clearTimeout(leave); void end.then((f) => f()); };
  });
</script>

<div class={["stage", v?.side]} bind:this={stage}>
  <div class={["what", { out }]}><Pix name={v?.icon as Pic} size={22} />{#if v?.number != null}<Dots text={String(v.number)} size={12} />{/if}</div>
</div>

<style>
  .stage { position: fixed; inset: 0; clip-path: inset(50%); background: #000; color: #fff; }
  .what { position: absolute; top: 0; bottom: 0; display: grid; align-content: center; justify-items: center; gap: 9px; width: 48px; opacity: 0; transition: opacity 100ms linear; }
  .what.out { opacity: 1; transition: opacity 50ms ease-out; }
  .left .what { left: 0; } .right .what { right: 0; }
  :global(:root[data-motion="reduced"]) .what { transition: none; }
</style>
