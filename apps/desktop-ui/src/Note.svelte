<script lang="ts">
  /** What the app has to say right now, such as an alarm: a drop out of the upper edge of the screen that spreads, and goes
      back once it was answered or its time is over. As `island.rs` on the Mac. It never takes the keyboard. */
  import { onMount } from "svelte";
  import { call, subscribe, type Said } from "./lib/api";
  import Dots from "./look/Dots.svelte";
  import { css, Form, hung, type Spring } from "./look/drop";
  import { DropLight, lit } from "./look/lamp";
  import type { Hue } from "./look/light";
  import { follow } from "./look/paint";
  import Pix, { type Pic } from "./look/Pix.svelte";

  const W = 520, H = 150, MIDDLE = W / 2;
  /** How deep it hangs and half how wide: what comes from the phone comes often, and is small. */
  let DEPTH = 82, WIDE = 196;
  const LIVELY: Spring = [300, 25], CALM: Spring = [210, 28];
  let said = $state<Said | null>(null);
  let stage: HTMLElement, ground: HTMLElement;
  let going = $state(false);
  let form = new Form([MIDDLE - 26, MIDDLE + 26, 0]);
  let light: DropLight | null = null;
  let frame = 0, last = 0, began = 0, beat = 0, touched = false;
  const figures = (text: string) => /^[0-9:.+°–\- ]+$/.test(text);
  const calm = () => document.documentElement.dataset["motion"] === "reduced";
  const seconds = () => performance.now() / 1000;

  function bend(half: number, depth: number, spring: Spring) {
    form.go([MIDDLE - half, MIDDLE + half, depth], calm() ? null : [spring, spring, spring], seconds());
  }
  const shine = (x: number, y: number, rest: number, rx: number, ry: number) => light?.aim({ x, y, rest, rx, ry });
  function draw() {
    const now = seconds(), t = now - began;
    if (said && !going) {
      if (!beat && t > 0.13) { beat = 1; bend(WIDE, DEPTH, [230, 22]); shine(MIDDLE - WIDE * 0.5, DEPTH * 0.72, 0.5, 250, 105); }
      // Something that rings sways with its sound, and the light goes from side to side with it.
      const n = Math.floor(t / 0.95);
      if (said.hold === null && n > beat && !calm()) {
        beat = n;
        const to = n % 2 ? 1 : -1;
        bend(WIDE + 5 * to, DEPTH + 3 * to, [260, 14]);
        shine(MIDDLE + WIDE * 0.62 * to, DEPTH * 0.72, 0.5, 250, 105);
      }
      if (said.hold !== null && t >= said.hold && !touched) answer(null);
    }
    const [from, to, depth] = form.now(now)[0] as [number, number, number];
    stage.style.clipPath = css([hung(from, Math.max(from, to), Math.max(0, depth), 0, W, (along, away) => [along, away])]);
    light?.step(Math.min(0.05, Math.max(0.001, now - last)));
    last = now;
    if (going && t > 0.67) { over(); return; }
    // At rest it only has to know when its time is over.
    if (form.moving(now) || going || !beat || said?.hold === null) frame = requestAnimationFrame(draw);
    else frame = window.setTimeout(draw, 250);
  }
  function stop() { cancelAnimationFrame(frame); clearTimeout(frame); light?.canvas.remove(); light = null; }
  function over() { const turn = said?.turn; stop(); stage.style.clipPath = "inset(50%)"; said = null; if (turn !== undefined) void call("note.tell", { turn, over: true }).catch(() => {}); }
  function leave() {
    if (going || !said) return;
    stop0();
    going = true;
    began = seconds();
    bend(26, 0, CALM);
    shine(MIDDLE, -70, 0, 150, 90);
    draw();
  }
  function stop0() { cancelAnimationFrame(frame); clearTimeout(frame); }
  function answer(button: number | null) {
    if (going || !said) return;
    void call("note.tell", button === null ? { turn: said.turn } : { turn: said.turn, button }).catch(() => {});
    leave();
  }
  function take(next: Said | null) {
    if (!next || next.turn <= (said?.turn ?? -1)) return;
    if (!next.title) { leave(); return; }
    stop();
    said = next;
    [DEPTH, WIDE] = next.small ? [49, 138] : [82, 196];
    going = false;
    touched = false;
    beat = 0;
    began = last = seconds();
    form = new Form([MIDDLE - 26, MIDDLE + 26, 0]);
    if (lit()) { light = new DropLight(W, H, next.hue as Hue, { x: MIDDLE, y: -30, rx: 120, ry: 90, rest: 0 }, ["top"], 0.95); ground.append(light.canvas); }
    // First a drop falls out of the edge, and while it is still falling it spreads.
    if (next.small) bend(42, 32, LIVELY); else bend(58, 46, LIVELY);
    shine(MIDDLE, 40, 0.62, 120, 90);
    draw();
  }
  onMount(() => {
    const paint = follow(["motion", "contrast", "palette"]);
    const ask = () => void call("note.ask", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => { if (type === "note.said") take(payload as Said); }, ask);
    void end.then(ask);
    return () => { paint(); stop(); void end.then((f) => f()); };
  });
</script>

<div class="stage" role="alertdialog" tabindex="-1" aria-label={said ? `${said.title}. ${said.text}` : ""} bind:this={stage} onpointerenter={() => (touched = true)} onpointerleave={() => (touched = false)}>
  <div class="under" bind:this={ground}></div>
  {#if said}
    {#key said.turn}
      <div class={["said", { going, small: said.small }]}>
        {#snippet what()}
          <span class="sign"><Pix name={said!.icon as Pic} size={said!.small ? 17 : 26} /></span>
          <span class="words">
            {#if figures(said!.title)}<Dots text={said!.title} size={said!.small ? 15 : 25} />{:else}<b>{said!.title}</b>{/if}
            <span>{said!.text}</span>
          </span>
        {/snippet}
        {#if said.opens}<button class="what" type="button" style:--n="0" onclick={() => answer(99)}>{@render what()}</button>{:else}<div class="what" style:--n="0">{@render what()}</div>{/if}
        {#each [...said.buttons.slice(0, 2)].reverse() as name, i (name)}
          {const at = $derived(said.buttons.slice(0, 2).length - 1 - i)}
          <button class={{ first: at === 0 }} style:--n={2 + i} type="button" onclick={() => answer(at)}>{name}</button>
        {/each}
      </div>
    {/key}
  {/if}
</div>

<style>
  .stage { position: fixed; inset: 0; clip-path: inset(50%); color: #fff; outline: 0; }
  .under { position: absolute; inset: 0; isolation: isolate; background: #000; }
  .said { position: absolute; left: 64px; width: 392px; height: 86px; display: flex; align-items: center; gap: 8px; padding: 2px 14px 0 24px; transition: opacity 100ms; }
  .small { left: 122px; width: 276px; height: 51px; gap: 5px; padding: 0 9px 2px 17px; }
  .small button.what { height: 41px; margin-left: -9px; padding-left: 9px; border-radius: 21px; }
  .small .words { gap: 0; padding-left: 7px; } .small b { font-size: 12.5px; line-height: 16px; } .small .words span { font-size: 11px; line-height: 15px; }
  .small > button:not(.what) { width: 46px; height: 26px; border-radius: 13px; font-size: 11.5px; }
  .going { opacity: 0; }
  .what { flex: 1; min-width: 0; display: flex; align-items: center; text-align: left; } button.what { width: auto; height: 62px; margin-left: -12px; padding: 0 0 0 12px; border-radius: 31px; background: none; font-weight: inherit; } button.what:hover { background: #ffffff1f; }
  .sign { flex: none; } .words { flex: 1; min-width: 0; display: grid; gap: 4px; padding-left: 8px; }
  b, .words span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  b { font-size: 16px; font-weight: 700; line-height: 21px; }
  .words span { font-size: 12.5px; font-weight: 500; opacity: 0.84; }
  button { flex: none; width: 74px; height: 38px; padding: 0; border: 0; border-radius: 19px; background: #ffffff33; color: #fff; font-weight: 700; }
  button.first { background: #fff; color: #000; }
  .said > * { animation: arrive 300ms cubic-bezier(0.2, 1.3, 0.4, 1) calc(200ms + 40ms * var(--n)) both; }
  @keyframes arrive { from { opacity: 0; transform: scale(0.7); } }
  :global(:root[data-motion="reduced"]) .said > * { animation: none; }
</style>
