<script lang="ts">
  /** The bulge under the pointer at an edge of the screen on Windows: it grows with the push, and goes back when that ends. */
  import { onMount } from "svelte";
  import { call, subscribe, type NubState } from "./lib/api";
  import { css, Form, hung, type Spring } from "./look/drop";
  import { follow } from "./look/paint";

  const LONG = 180, DEEP = 44, MIDDLE = LONG / 2, LIVELY: Spring = [300, 25], CALM: Spring = [210, 28];
  let v: NubState | null = null, stage: HTMLElement, form = new Form([20, 0]), frame = 0;
  let side = $state<NubState["side"]>("right"), share = $state(0);
  const seconds = () => performance.now() / 1000;
  function draw() {
    const now = seconds(), [half, depth] = form.now(now)[0] as [number, number];
    const place = (along: number, away: number) => (side === "top" ? [along, away] : [side === "left" ? away : DEEP - away, along]) as readonly [number, number];
    stage.style.clipPath = depth > 0.2 ? css([hung(MIDDLE - half, MIDDLE + half, depth, 0, LONG, place)]) : "inset(50%)";
    frame = form.moving(now) ? requestAnimationFrame(draw) : 0;
  }
  function take(next: NubState | null) {
    if (!next || next.turn <= (v?.turn ?? -1)) return;
    if (next.side !== side && next.share !== null) form = new Form([20, 0]);
    v = next;
    if (next.share !== null) { side = next.side; share = next.share; }
    const to = next.share === null ? [20, 0] : [26 + 16 * next.share, 7 + 15 * next.share], s = next.share === null ? CALM : LIVELY;
    form.go(to, next.reduce ? null : [s, s], seconds());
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

<div class={["stage", side]} bind:this={stage} style:--share={share}></div>

<style>
  .stage { position: fixed; inset: 0; clip-path: inset(50%); background-color: #000; --glow: rgb(47 123 255 / calc(0.34 + 0.5 * var(--share))); }
  .left { background-image: radial-gradient(60px 54px at 0 50%, var(--glow), transparent); } .right { background-image: radial-gradient(60px 54px at 100% 50%, var(--glow), transparent); } .top { background-image: radial-gradient(54px 60px at 50% 0, var(--glow), transparent); }
</style>
