<script lang="ts">
  /** How long the song is, large and in dots. It fills from left to right as the song goes on; under the
      pointer it can be taken hold of and pulled to another place. */
  import { untrack } from "svelte";
  import type { Track } from "../lib/api";
  import { Board, ending, shine, span } from "./board";
  import { ROWS } from "./dots";
  import { QUICK, run, type Pulse } from "./pulse";
  import { length } from "./song";
  let { track, exact, pulse, leads = false, moving = false, still = false, today = null, aim = null, held = false, pale = false }: {
    track: Track; /** Seconds into the song at this very moment. */ exact: () => number | null; pulse: Pulse;
    /** Nothing else draws, so it takes the pulse along itself. */
    leads?: boolean;
    moving?: boolean; still?: boolean; today?: number | null;
    /** The place under the pointer, from 0 to 1, and whether it is being pulled. */
    aim?: number | null; held?: boolean;
    /** On a white ground everything is dark instead. */
    pale?: boolean;
  } = $props();
  /** Room around the figure for dots that grow, in dots. */
  const PAD = 1;
  const board = new Board();
  let canvas = $state<HTMLCanvasElement>(), box = $state({ w: 0, h: 0 });
  let columns = $state(1), second = $state(0);
  const total = $derived(track.seconds ?? 0);
  const text = $derived(length(total));
  let near = 0;
  function draw(seconds: number): boolean {
    const at = exact(), share = total && at !== null ? Math.min(1, Math.max(0, at / total)) : 0;
    const moves = board.step(seconds, share);
    const want = aim === null ? 0 : 1;
    near += (want - near) * (still ? 1 : 1 - Math.exp(-14 * seconds));
    columns = board.columns;
    if (at !== null && Math.floor(at) !== second) second = Math.floor(at);
    const pen = canvas?.getContext("2d");
    if (!canvas || !pen || !box.w) return moves;
    const k = devicePixelRatio || 1, wide = Math.round(box.w * k), high = Math.round(box.h * k);
    if (canvas.width !== wide || canvas.height !== high) [canvas.width, canvas.height] = [wide, high];
    pen.clearRect(0, 0, wide, high);
    const unit = high / (ROWS + 2 * PAD);
    const plays = track.state === "playing";
    const beat = Math.max(plays ? pulse.level[4]! : 0, plays && at !== null ? ending(total - at) : 0);
    // Dots that are as bright as each other are drawn in one go: there are some two hundred.
    const alike = new Map<number, Path2D>();
    for (const d of board.dots) {
      if (d.now <= 0.01) continue;
      const x = board.columns - 0.5 - d.col, part = Math.min(1, Math.max(0, x / board.columns)) * 3, low = Math.min(2, Math.floor(part));
      const loud = plays ? pulse.level[low]! + (pulse.level[low + 1]! - pulse.level[low]!) * (part - low) : 0.1;
      // The edge of the light is a surface and no line.
      const edge = share <= 0 && !moves ? 0 : board.front * board.columns + (board.front > 0 && board.front < 1 ? Math.sin(pulse.phase * 1.5 + d.row * 0.75) * 0.55 : 0);
      const close = aim === null && near < 0.02 ? 0 : near * Math.exp(-((x - (aim ?? spot) * board.columns) ** 2) / 5);
      const s = shine(x, edge, loud, beat, close), size = Math.max(0, d.now);
      const cx = (x + PAD) * unit, cy = (d.row + 0.5 + PAD) * unit;
      const bright = Math.round(Math.min(1, s.a * (plays || s.a < 0.5 ? 1 : 0.86)) * Math.min(1, size) * 32);
      let path = alike.get(bright);
      if (!path) alike.set(bright, (path = new Path2D()));
      const r = s.r * unit * size;
      path.moveTo(cx + r, cy);
      path.arc(cx, cy, r, 0, 7);
    }
    pen.fillStyle = pale ? "#17191d" : "#fff";
    for (const [bright, path] of alike) { pen.globalAlpha = bright / 32; pen.fill(path); }
    pen.globalAlpha = 1;
    return moves || Math.abs(want - near) > 0.01;
  }
  /** Where the pointer was last, for the moment in which the dots close behind it. */
  let spot = 0;
  $effect(() => { if (aim !== null) spot = aim; });
  $effect(() => { board.write(text, still); untrack(() => draw(0)); });
  // It runs with the music, and for a moment whenever something has changed.
  $effect(() => {
    void [text, track.state, track.position, aim, held, pale, box.w, box.h];
    if (still) { board.front = total ? Math.min(1, (untrack(exact) ?? 0) / total) : 0; untrack(() => draw(0)); return; }
    let quiet = 0;
    // While dots move or it is pulled it is drawn quickly, and otherwise along with the light.
    const stop = run((seconds) => { if (leads && moving) pulse.step(seconds); quiet = draw(seconds) ? 0 : quiet + seconds; if (!moving && quiet > 0.4) stop(); }, () => (quiet < 0.3 || held || aim !== null ? QUICK : pulse.rate()));
    return stop;
  });
  const pointed = $derived(aim === null ? null : length(aim * total));
</script>

<div class={["clock", { held, pale }]} data-area data-clock style:--n={columns} style:--pad={PAD} style:--rows={ROWS}>
  <canvas bind:this={canvas} bind:clientWidth={box.w} bind:clientHeight={box.h}></canvas>
  <div class="line">
    <span>{length(second)}</span>
    {#if today !== null && span(today)}<span class="day">오늘 {span(today)}</span>{/if}
    <span>-{length(Math.max(0, Math.floor(total) - second))}</span>
    {#if pointed !== null}<b style:left={`${(aim ?? 0) * 100}%`}>{pointed}</b>{/if}
  </div>
</div>

<style>
  /* The canvas is larger than the figure by the room for that, and hangs out of the box on all sides. */
  .clock { --unit: calc(var(--high, 14cqh) / var(--rows)); position: relative; width: calc(var(--n) * var(--unit)); padding-top: calc(var(--rows) * var(--unit)); }
  canvas { position: absolute; left: calc(var(--pad) * var(--unit) * -1); top: calc(var(--pad) * var(--unit) * -1); width: calc((var(--n) + 2 * var(--pad)) * var(--unit)); height: calc((var(--rows) + 2 * var(--pad)) * var(--unit)); }
  .line { position: relative; display: flex; justify-content: space-between; gap: 2cqh; padding-top: 2.2cqh; font-size: max(12px, 1.9cqh); font-weight: 600; line-height: 1; font-variant-numeric: tabular-nums; white-space: nowrap; color: #ffffffd6; }
  .pale .line { color: #17191dd9; } .pale .day { color: #17191db0; } .pale b { background: #17191d; color: #fff; }
  .day { font-weight: 500; color: #ffffffb3; }
  b { position: absolute; bottom: calc(100% + var(--rows) * var(--unit) - 1cqh); padding: 0.8cqh 1.4cqh; border-radius: 2cqh; background: #fff; color: #0a0c11; font-size: max(13px, 2.1cqh); font-weight: 700; transform: translateX(-50%); transition: scale 120ms; } .held b { scale: 1.14; }
</style>
