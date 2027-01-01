<script lang="ts">
  /** The bulge under the pointer at an edge of the screen on Windows: it grows with the push, and goes back when that ends. */
  import { onMount } from "svelte";
  import { call, subscribe, type NubState } from "./lib/api";
  import { css, Form, limb, type Spring } from "./look/drop";
  import { EdgeLight } from "./look/lamp";
  import { follow } from "./look/paint";

  const LONG = 180, DEEP = 44, MIDDLE = LONG / 2, LIVELY: Spring = [300, 25], CALM: Spring = [210, 28];
  let v: NubState | null = null, stage: HTMLElement, form = new Form([20, 0]), frame = 0;
  let side = $state<NubState["side"]>("right"), light: EdgeLight | null = null;
  const seconds = () => performance.now() / 1000;
  function draw() {
    const now = seconds(), [half, depth] = form.now(now)[0] as [number, number];
    const place = (along: number, away: number) => (side === "top" ? [along, away] : [side === "left" ? away : DEEP - away, along]) as readonly [number, number];
    stage.style.clipPath = depth > 0.2 ? css([limb({ from: MIDDLE - half, to: MIDDLE + half, depth, at: MIDDLE, thick: 10, reach: 0 }, place)]) : "inset(50%)";
    const lights = light?.step() ?? false;
    frame = form.moving(now) || lights ? requestAnimationFrame(draw) : 0;
  }
  function take(next: NubState | null) {
    if (!next || next.turn <= (v?.turn ?? -1)) return;
    if (next.side !== side && next.share !== null) { form = new Form([20, 0]); light?.off(); light = null; }
    v = next;
    if (next.share !== null) side = next.side;
    const to = next.share === null ? [20, 0] : [26 + 16 * next.share, 7 + 15 * next.share], s = next.share === null ? CALM : LIVELY;
    form.go(to, next.reduce ? null : [s, s], seconds());
    const top = side === "top", w = top ? LONG : DEEP, h = top ? DEEP : LONG, far = next.share === null ? -10 : to[1]! * 0.3, deep = next.share === null ? 40 : 54, wide = next.share === null ? 40 : 30;
    light ??= new EdgeLight(stage, w, h, side);
    light.aim({ x: top ? MIDDLE : side === "left" ? far : DEEP - far, y: top ? far : MIDDLE, rx: top ? wide : deep, ry: top ? deep : wide, rest: next.share === null ? 0 : 0.34 + 0.5 * next.share });
    cancelAnimationFrame(frame);
    draw();
  }
  onMount(() => {
    const paint = follow(["motion", "contrast"]);
    const ask = () => void call("edge.nub", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => { if (type === "edge.nub") take(payload as NubState); }, ask);
    // The first touch may have come before the page was there.
    void end.then(ask);
    return () => { paint(); cancelAnimationFrame(frame); void end.then((f) => f()); };
  });
</script>

<div class={["stage", side]} bind:this={stage}></div>

<style>
  .stage { position: fixed; inset: 0; clip-path: inset(50%); background: #000; } .stage :global(.glow) { display: block; width: 100%; height: 100%; }
</style>
