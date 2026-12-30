<script lang="ts" module>
  /** What the scene offers to press, and what it has to say. Whoever draws the scene does what is pressed. */
  export interface Hands {
    /** What is being pressed right now, and what the pointer is on. */
    down: string;
    over: string;
    busy: boolean;
    note: string;
    lists: Playlist[] | null;
  }
</script>

<script lang="ts">
  /** The playing song on black: the light of the app behind fluted glass, a fan of covers over a wheel, or the cover as lit
      squares. The words stand on one pane of frosted glass. */
  import { orderedCovers } from "./covers";
  import type { AmbientState, Playlist } from "../lib/api";
  import { look, PLAIN, SIDES, type Look, type Rgb } from "./cover";
  import { Glass, RIBS } from "./glass";
  import { css, type Name } from "./light";
  import Pix, { type Pic } from "./Pix.svelte";
  import { Pulse, run } from "./pulse";
  import { lit } from "./song";
  import SongClock from "./SongClock.svelte";
  import { ACROSS, wash } from "./wash";
  let { s, covers = [], moving = false, position = null, exact = () => position, aim = null, held = false, still = false, pulse = new Pulse(), hands = null }: { s: AmbientState; covers?: string[]; moving?: boolean; position?: number | null; exact?: () => number | null; aim?: number | null; held?: boolean; still?: boolean; pulse?: Pulse; hands?: Hands | null } = $props();
  const scene = $derived(s.prefs.scene);
  /** On white; the glass has no such side. */
  const black = $derived(s.prefs.ground === "dark" || scene === "glass");
  const pale = $derived(s.prefs.ground === "light" && scene !== "glass");
  const words = $derived(s.prefs.words);
  /** The light of the app is only there where it is dark. */
  const lamped = $derived(!black && !pale && scene !== "color");
  const track = $derived(s.track && s.track.state !== "stopped" && s.track.title ? s.track : null);
  const share = $derived(track?.seconds && position !== null ? Math.min(1, position / track.seconds) : 0);
  let from = $state.raw<Look>(PLAIN);
  $effect(() => { const c = black && scene !== "pixels" ? null : s.cover, side = SIDES[s.prefs.detail] ?? 56; if (!c) { from = PLAIN; return; } void look(c, side).then((l) => { if (s.cover === c && (!black || scene === "pixels")) from = l; }, () => (from = PLAIN)); });
  const SEASONS: Record<string, Name> = { spring: "rose", summer: "teal", autumn: "ember", winter: "sky" };
  const side = $derived(SEASONS[s.tint] ?? null);
  /** The season takes the place of the second colour. */
  const TINTS: Record<string, Rgb> = { spring: [243, 166, 196], summer: [88, 201, 177], autumn: [224, 122, 49], winter: [158, 194, 240] };
  const colours = $derived.by(() => { const t = TINTS[s.tint]; return t ? [from.colours[0] ?? t, t, ...from.colours.slice(2)] : from.colours; });
  const fan = $derived(orderedCovers(s.cover, s.covers ?? covers));
  /** Places beside the cover that no earlier cover fills yet get a card of light. */
  const bare = $derived(black ? [] : fan.length === 1 ? [1, -1] : fan.length === 2 ? [-1] : []);

  // ---- the moving pictures: the light, and the squares
  let root = $state<HTMLElement>(), pane = $state<HTMLElement>(), squares = $state<HTMLCanvasElement>(), wide = $state<HTMLCanvasElement>();
  let glass = $state.raw<Glass | null>(null);
  let size = $state({ w: 0, h: 0 }), box = $state({ w: 0, h: 0 });
  /** The ribs without the place of the pane, which is one smooth piece. */
  let hole = $state("none");
  /** Without WebGL, or once it is gone, a still picture of the page takes its place. */
  function lamp(canvas: HTMLCanvasElement) {
    try { glass = new Glass(canvas); } catch { glass = null; }
    const lost = (e: Event) => { e.preventDefault(); glass = null; };
    const back = () => { try { glass = new Glass(canvas); } catch { glass = null; } };
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", back);
    return () => {
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", back);
      glass?.free();
      glass = null;
    };
  }
  const calm = new Pulse();
  function draw() {
    if (document.hidden) return;
    const frame = s.prefs.sound ? pulse : calm;
    glass?.draw(frame);
    const paint = wide?.getContext("2d", { alpha: false });
    if (paint) wash(paint, colours, frame.phase, frame.level, pale);
    const pen = squares?.getContext("2d");
    if (!pen) return;
    const n = from.side, image = pen.createImageData(n, n);
    if (pen.canvas.width !== n) pen.canvas.width = pen.canvas.height = n;
    lit(from.cells, n, frame.level, frame.phase, image.data);
    pen.putImageData(image, 0, 0);
  }
  $effect(() => {
    const g = glass;
    // What the picture is made of; the squares are drawn along with it.
    void [squares, wide, pale, from, colours, box.w, box.h, s.prefs.framing];
    if (document.hidden) return;
    if (g && size.w && size.h && root) {
      g.hues(from.hue, side);
      const r = root.getBoundingClientRect(), b = pane?.getBoundingClientRect(), round = size.h * 0.032;
      const at = b && b.width ? { x: b.left - r.left, y: b.top - r.top, w: b.width, h: b.height, round } : null;
      g.shape(size.w, size.h, scene === "glass", at);
      const a = `a${round} ${round} 0 0 1`;
      hole = at ? `path(evenodd, "M0 0H${size.w}V${size.h}H0ZM${at.x + round} ${at.y}h${at.w - 2 * round}${a} ${round} ${round}v${at.h - 2 * round}${a} ${-round} ${round}h${2 * round - at.w}${a} ${-round} ${-round}v${2 * round - at.h}${a} ${round} ${-round}Z")` : "none";
    }
    draw();
  });
  /** The covers lie still: then only the figure moves, and it leads. */
  const draws = $derived(!!glass || (!black && scene === "color") || scene === "pixels");
  $effect(() => {
    if (!moving || !s.prefs.sound || !draws) return;
    return run((seconds) => { pulse.step(seconds); draw(); }, pulse.rate);
  });
</script>

<!-- What was drawn while nobody could see it may not have arrived. -->
<svelte:document onvisibilitychange={() => { if (!document.hidden) draw(); }} />

{#snippet key(id: string, name: Pic, on = false)}
  <span class={["key", id, { on, down: hands?.down === id, over: hands?.over === id }]} data-spot={id}><Pix {name} size={id === "play" ? 17 : 14} /></span>
{/snippet}

<div class={["tune", scene, s.prefs.framing, `words-${words}`, { black, moving, still, pale, plain: lamped && !glass, framed: !black && s.photo && s.prefs.hasPhoto && !still }]} style:--l1={css(from.hue, 0.16)} style:--l2={css(from.hue, 0.3)} style:--l3={css(from.hue, 0.46)} style:--l4={css(from.hue, 0.66)} style:--l5={css(from.hue, 0.93)} style:--ribs={RIBS} bind:this={root} bind:clientWidth={size.w} bind:clientHeight={size.h} aria-hidden="true">
  {#if lamped}<canvas class="lamp" {@attach lamp}></canvas>{/if}
  {#if !black && scene === "color"}<canvas class="lamp wash" width={ACROSS} height={Math.max(1, Math.round((ACROSS * size.h) / Math.max(1, size.w)))} bind:this={wide}></canvas>{/if}
  {#if !black && scene === "glass"}<div class="ribs" style:clip-path={hole}></div>{/if}
  {#if scene === "cards"}
    <div class="disc"></div>
    <div class="wheel"><svg viewBox="0 0 400 400" style:transform={moving ? `rotate(${-share * 120}deg)` : "none"}>{#each { length: 180 } as _, i (i)}<line x1="200" x2="200" y1="3" y2={i % 5 ? 12 : 18} transform={`rotate(${i * 2} 200 200)`} />{/each}</svg><i></i></div>
    <div class={["fan",{resting:!moving}]}>{#each fan as c, i}{const place = $derived(i === 0 ? 0 : i % 2 ? Math.ceil(i / 2) : -i / 2)}<div class="card" style:--n={place} style:z-index={10 - i}>{#if c}{#key c}<img src={c} alt="" />{/key}{/if}</div>{/each}{#each bare as n (n)}<div class="card" style:--n={n} style:z-index={5 - Math.abs(n)}></div>{/each}</div>
  {:else if scene === "pixels"}
    <canvas class={["squares", { tight: from.side > 40 }]} style:--cut={from.side} width={from.side} height={from.side} bind:this={squares}></canvas>
  {/if}
  {#if !black && !pale}<div class="grain"></div>{/if}

  {#if words === "large" && track}
    <div class="names"><b>{track.title}</b><b class="soft">{track.artist}</b>{#if track.album || track.year}<p><b>{track.album}</b>{#if track.year}<b>{track.year}</b>{/if}</p>{/if}</div>
  {/if}
  {#if words !== "none" && (words === "card" || hands)}<div class="pane" data-area bind:this={pane} bind:clientWidth={box.w} bind:clientHeight={box.h}>
    {#if words === "card"}<div class="song">
      {#if scene === "glass" && s.cover}{#key s.cover}<img src={s.cover} alt="" />{/key}{/if}
      <p><b>{track?.title ?? "음악"}</b><small>{track?.artist ?? ""}</small></p>
    </div>{/if}
    {#if words !== "card"}<!-- Only the buttons. -->{:else if scene === "pixels"}<div class="ticks">{#each { length: 41 } as _, i (i)}<i class={{ hot: track && i <= Math.round(share * 40) }}></i>{/each}</div>
    {:else if scene === "glass"}<div class="way"><i style:width={`${share * 100}%`}></i></div>{/if}
    {#if hands}
      <div class={["keys", { busy: hands.busy }]}>
        {#if s.keeps && track}{@render key("star", "star", s.liked === true)}{:else}<span></span>{/if}
        {@render key("back", "back")}{@render key("play", s.track?.state === "playing" ? "pause" : "play")}{@render key("next", "next")}
        {#if s.keeps && track}{@render key("plus", "plus", !!hands.lists)}{:else}<span></span>{/if}
      </div>
      {#if hands.note}<small class="note">{hands.note}</small>{/if}
      {#if hands.lists}<div class="lists" data-area>{#each hands.lists.slice(0, 8) as l (l.id)}<span class={{ down: hands.down === `list:${l.id}`, over: hands.over === `list:${l.id}` }} data-spot={`list:${l.id}`}>{l.name}</span>{:else}<span>플레이리스트가 없습니다</span>{/each}</div>{/if}
    {/if}
  </div>
  {/if}
  {#if track?.seconds && (scene !== "color" || words !== "none")}<div class="total"><SongClock {track} {exact} {pulse} leads={!draws} {moving} {still} today={s.today} {aim} {held} {pale} /></div>{/if}
  {#if !black && s.photo && s.prefs.hasPhoto && !still}<img class="photo" src={s.photo} alt="" />{/if}
</div>

<style>
  .tune { position: relative; width: 100%; height: 100%; overflow: hidden; container-type: size; background: #000; color: #fff; --edge: #ffffff2b; }
  i { display: block; } img { display: block; object-fit: cover; } p { margin: 0; }
  .lamp, .ribs, .grain { position: absolute; inset: 0; width: 100%; height: 100%; }
  /* The still picture for where there is no WebGL. */
  .plain .lamp { visibility: hidden; } .plain { background: radial-gradient(70% 40% at 62% 42%, var(--l4), var(--l3) 30%, var(--l2) 58%, var(--l1) 78%), var(--l1); }
  /* What is sharp about the glass does not move, so it is a layer of its own: one fine line where two ribs meet. */
  .ribs { background: repeating-linear-gradient(90deg, #ffffff17 0 1px, #00000040 1px 2px, transparent 2px calc(100% / var(--ribs))); -webkit-mask-image: linear-gradient(#0000, #000 14% 62%, #0000 96%); mask-image: linear-gradient(#0000, #000 14% 62%, #0000 96%); }
  .plain .ribs { background: repeating-linear-gradient(90deg, #ffffff2e 0, #ffffff08 12%, #00000000 45%, #00000073 calc(100% / var(--ribs))); }
  .grain { background: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/%3E%3CfeColorMatrix values='0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 .5 .5 0 0 -.38'/%3E%3C/filter%3E%3Crect width='160' height='160' filter='url(%23n)'/%3E%3C/svg%3E") 0 0 / 160px; opacity: 0.1; }

  .pane { position: absolute; left: 7cqw; bottom: 12cqh; z-index: 12; box-sizing: border-box; display: grid; gap: 2.2cqh; width: 46cqh; padding: 2.6cqh; border-radius: 3.2cqh; box-shadow: inset 0 0 0 1px var(--edge), inset 0 1px 0 #ffffff3d; }
  .wide .pane { width: 40cqh; } .close .pane { width: 54cqh; } .plain .pane { background: #ffffff1c; }
  /* Over the wheel and the cards the light behind it is not all there is, so it is a little darker by itself. */
  .cards .pane { left: 3cqw; width: 38cqh; background: #0000003d; }
  .song { display: flex; align-items: center; gap: 2.2cqh; min-width: 0; } .song img { flex: none; width: 13cqh; height: 13cqh; border-radius: 1.8cqh; box-shadow: 0 1cqh 3cqh #0006; animation: come 320ms ease-out; } .wide .song img { width: 9cqh; height: 9cqh; } .close .song img { width: 18cqh; height: 18cqh; }
  @keyframes come { from { opacity: 0; transform: scale(0.94); } }
  .song p { min-width: 0; } .song b, .song small { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; } .song b { font-size: 2.9cqh; font-weight: 680; letter-spacing: -0.015em; line-height: 1.2; } .song small { -webkit-line-clamp: 1; line-clamp: 1; margin-top: 0.7cqh; font-size: 2cqh; line-height: 1.3; color: #ffffffd1; } .close .song b { font-size: 3.6cqh; }
  .way { height: 0.5cqh; overflow: hidden; border-radius: 1cqh; background: #ffffff33; } .way i { height: 100%; border-radius: inherit; background: #fff; }
  .ticks { display: flex; justify-content: space-between; align-items: end; } .ticks i { width: 0.24cqh; height: 2.4cqh; background: #ffffff4d; } .ticks .hot { background: #fff; }
  .keys { display: grid; grid-template-columns: repeat(5, 1fr); align-items: center; justify-items: center; } .keys.busy { opacity: 0.55; }
  .key { display: grid; place-items: center; width: 40px; height: 40px; border-radius: 50%; transition: transform 120ms, background-color 120ms; } .key.play { width: 48px; height: 48px; background: #ffffff2e; } .key.on { background: #fff; color: #0a0c11; } .key.over:not(.on) { background: #ffffff33; } .key.down { background: #ffffff66; transform: scale(0.9); } .star:not(.on) { opacity: 0.75; }
  .note { font-size: max(12px, 1.6cqh); text-align: center; }
  .lists { position: absolute; left: 0; right: 0; bottom: calc(100% + 1.4cqh); display: grid; padding: 1cqh; border-radius: 2.6cqh; background: #000000b8; box-shadow: inset 0 0 0 1px var(--edge); } .lists span { overflow: hidden; padding: 1.1cqh 1.4cqh; border-radius: 1.6cqh; font-size: max(13px, 1.8cqh); text-overflow: ellipsis; white-space: nowrap; } .lists .over { background: #ffffff24; } .lists .down { background: #ffffff40; }

  /* The figure of the song stands at the bottom of every scene. */
  .total { position: absolute; right: 7cqw; bottom: 11cqh; z-index: 4; --high: 15cqh; } .cards .total { right: 0; left: 0; bottom: 7cqh; display: grid; justify-items: center; --high: 9.5cqh; } .pixels .total { --high: 11.5cqh; bottom: 10cqh; } .wide .total { --high: 12cqh; } .wide.cards .total { --high: 9.5cqh; } .close.glass .total { --high: 18cqh; }

  .disc, .wheel { position: absolute; left: 50%; top: 69cqh; width: 72cqh; height: 72cqh; margin-left: -36cqh; border-radius: 50%; } .disc { background: linear-gradient(#0009, #000000d9 40%); box-shadow: inset 0 0 0 1px var(--edge), 0 -2cqh 6cqh #0007; }
  .wheel svg { width: 100%; height: 100%; } line { stroke: #fff; stroke-width: 1; opacity: 0.55; } .wheel i { position: absolute; left: 50%; top: 0; width: 0.5cqh; height: 5.4cqh; margin-left: -0.25cqh; border-radius: 1cqh; background: #fff; box-shadow: 0 0 2cqh var(--l5); }
  .fan { position: absolute; left: 50%; top: 13cqh; width: 0; height: 40cqh; } .wide .fan { top: 17cqh; height: 33cqh; } .close .fan { top: 9cqh; height: 46cqh; }
  .resting .card{animation:none!important}
  .tune.black, .black .card { background: #000; }
  .card img { animation: appear 320ms ease-out; }
  @media (prefers-reduced-motion: reduce) { .card img { animation: none; } }
  @keyframes appear { from { opacity: 0; } }
  .card { position: absolute; left: 0; top: 0; height: 100%; aspect-ratio: 0.9; overflow: hidden; border-radius: 3.2cqh; background: radial-gradient(90% 70% at 50% 100%, var(--l5), var(--l4) 28%, var(--l3) 52%, var(--l1) 82%, #000); box-shadow: 0 3cqh 7cqh #000a; transform: translateX(calc(-50% + var(--n) * 88%)) rotate(calc(var(--n) * 13deg)) translateY(calc(max(var(--n), -1 * var(--n)) * 3cqh)); transition: transform 420ms cubic-bezier(0.2, 0.78, 0.2, 1); } .card img { width: 100%; height: 100%; } .card::after { content: ""; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px var(--edge), inset 0 1px 0 #ffffff4d; }

  /* So many points to a side, enlarged; the sharp round squares are the holes of a still mask. A whole number of points
     to each, so that the mask ends where the picture does. */
  .squares { --hole: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20'%3E%3Crect x='1' y='1' width='18' height='18' rx='4.4'/%3E%3C/svg%3E"); position: absolute; right: 7cqw; top: 9cqh; --side: 61cqh; --one: calc(var(--cut) * 1px); width: round(down, var(--side), var(--one)); height: round(down, var(--side), var(--one)); image-rendering: pixelated; -webkit-mask: var(--hole) 0 0 / calc(100% / var(--cut)) calc(100% / var(--cut)); mask: var(--hole) 0 0 / calc(100% / var(--cut)) calc(100% / var(--cut)); }
  .tight { --hole: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20'%3E%3Crect x='.7' y='.7' width='18.6' height='18.600' rx='4'/%3E%3C/svg%3E"); }
  .wide .squares { --side: 52cqh; top: 15cqh; } .close .squares { --side: 70cqh; top: 6cqh; }

  .photo { position: absolute; right: 7cqw; top: 11cqh; z-index: 5; width: 20cqh; height: 20cqh; border-radius: 2.8cqh; box-shadow: 0 2cqh 5cqh #0009; } .cards .photo { right: 3cqw; top: auto; bottom: 12cqh; } .pixels .photo { right: auto; left: 7cqw; }
  /* The song written large in the upper left, and its buttons alone below. */
  .names { position: absolute; left: 7cqw; top: 11cqh; z-index: 11; max-width: 50cqw; text-wrap: balance; word-break: keep-all; overflow-wrap: anywhere; text-shadow: 0 0.4cqh 3cqh #00000059; } .names b { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; font-size: 8.6cqh; font-weight: 780; letter-spacing: -0.035em; line-height: 1.1; } .names .soft { -webkit-line-clamp: 1; line-clamp: 1; opacity: 0.78; }
  .names p { display: grid; gap: 0.5cqh; margin-top: 2.6cqh; } .names p b { -webkit-line-clamp: 1; line-clamp: 1; font-size: 4cqh; font-weight: 720; letter-spacing: -0.02em; line-height: 1.2; } .wide .names b { font-size: 6.6cqh; } .close .names b { font-size: 10.4cqh; } .names p b, .wide .names p b, .close .names p b { font-size: 4cqh; }
  .words-large .pane { width: auto; padding: 1.4cqh 2cqh; border-radius: 5cqh; } .words-large .keys { gap: 6px; }
  /* What it has to say takes the place of the buttons for a moment, so that nothing moves. */
  .words-large .note { position: absolute; inset: 0; display: grid; place-items: center; border-radius: inherit; background: #17191d; } .pale.words-large .note { background: #fff; }
  .pixels .names { max-width: 44cqw; } .pixels.close .names { max-width: 38cqw; } .words-large:not(.cards) .photo { right: auto; left: 7cqw; top: auto; bottom: 27cqh; width: 16cqh; height: 16cqh; }
  /* The fan needs the middle, so here they stand beside the wheel, above their buttons. */
  .cards .names { left: 3cqw; top: auto; bottom: 24cqh; max-width: 22cqw; } .cards .names b { font-size: 4.4cqh; } .cards .names p { margin-top: 1.2cqh; } .cards .names p b { font-size: 2.7cqh; }
  /* On white, as the first scenes were: paper, a white wheel, dark words. */
  .pale { background: #f1f1ef; color: #17191d; --edge: #00000014; } .pale .pane { background: #ffffffd9; box-shadow: 0 2cqh 6cqh #0000001a; } .pale .song small { color: #17191db8; } .pale .song img { box-shadow: 0 1cqh 3cqh #0003; }
  .color:not(.pale) .pane { background: #00000033; }
  .pale .names { text-shadow: none; }
  /* The outer cards hang down behind these words. White, taken away from whatever is there, is its opposite, on both grounds. */
  .cards .names { color: #fff; mix-blend-mode: difference; text-shadow: none; } .cards .names .soft { opacity: 1; }
  .pale .disc { background: #fbfbfa; box-shadow: 0 -1cqh 6cqh #00000012; } .pale line { stroke: #17191d; opacity: 0.4; } .pale .wheel i { background: #e0201b; box-shadow: none; }
  .pale .card { box-shadow: 0 3cqh 7cqh #0000002e; background: radial-gradient(90% 70% at 50% 100%, var(--l5), color-mix(in srgb, var(--l5), #fff 45%) 45%, color-mix(in srgb, var(--l5), #fff 78%)); }
  .pale .ticks i { background: #17191d38; } .pale .ticks .hot { background: #17191d; } .pale .key.play { background: #17191d14; } .pale .key.on { background: #17191d; color: #fff; } .pale .key.over:not(.on) { background: #17191d1a; } .pale .key.down { background: #17191d33; }
  .pale .lists { background: #fffffff2; } .pale .lists .over { background: #17191d14; } .pale .lists .down { background: #17191d2b; } .pale .photo { box-shadow: 0 2cqh 5cqh #0003; }
  @media (prefers-reduced-motion: reduce) { .song img { animation: none; } .card, .key { transition: none; } }
</style>
