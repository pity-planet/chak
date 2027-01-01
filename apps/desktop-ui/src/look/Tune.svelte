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
  import { orderedCovers, cardSlots } from "./covers";
  import type { AmbientState, Playlist } from "../lib/api";
  import { look, PLAIN, SIDES, type Look } from "./cover";
  import { NEEDLE } from "./hues";
  import { background, darkInk } from "./ground";
  import { Glass, RIBS } from "./glass";
  import { css, type Name } from "./light";
  import Pix, { type Pic } from "./Pix.svelte";
  import { Pulse, run } from "./pulse";
  import { lit } from "./song";
  import SongClock from "./SongClock.svelte";
  let { s, desktop = false, active = false, reduced = false, covers = [], moving = false, position = null, exact = () => position, aim = null, held = false, still = false, pulse = new Pulse(), remoteHands = null, hands = null }: { s: AmbientState; desktop?: boolean; active?: boolean; reduced?: boolean; covers?: string[]; moving?: boolean; position?: number | null; exact?: () => number | null; aim?: number | null; held?: boolean; still?: boolean; pulse?: Pulse; remoteHands?: Hands | null; hands?: Hands | null } = $props();
  const scene = $derived(s.prefs.scene);
  let from = $state.raw<Look>(PLAIN);
  const black = $derived(s.prefs.ground === "dark");
  const base = $derived(background(s.prefs, from.colours[0] ?? [0, 0, 0]));
  const pale = $derived(darkInk(base));
  const mac = navigator.userAgent.includes("Mac");
  const words = $derived(s.prefs.words);
  const track = $derived(s.track && s.track.state !== "stopped" && s.track.title ? s.track : null);
  const share = $derived(track?.seconds && position !== null ? Math.min(1, position / track.seconds) : 0);
  $effect(() => {
    const c = s.cover, side = SIDES[s.prefs.detail] ?? 56;
    if (!c) { from = PLAIN; return; }
    let cancelled = false;
    void look(c, side).then(l => { if (!cancelled) from = l; }, () => { if (!cancelled) from = PLAIN; });
    return () => { cancelled = true; };
  });
  const fan = $derived(cardSlots(s.slots?.length ? s.slots :
    orderedCovers(s.cover, s.covers ?? covers).map((cover, i) => ({ id: -i, place: -i, cover })), s.covers ?? covers));
  let squares = $state<HTMLCanvasElement>();
  const SEASONS: Record<string, Name> = { spring: "rose", summer: "teal", autumn: "ember", winter: "sky" };
  const side = $derived(SEASONS[s.tint] ?? null);
  let glass = $state.raw<Glass | null>(null);
  let hole = $state("none");
  let root = $state<HTMLElement>(), pane = $state<HTMLElement>();
  let size = $state({ w: 0, h: 0 }), box = $state({ w: 0, h: 0 });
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
    const frame = s.prefs.sound ? pulse : calm;
    if (scene === "glass") {
      glass?.draw(frame);
      return;
    }
    const pen = squares?.getContext("2d");
    if (!pen) return;
    const n = from.side, image = pen.createImageData(n, n);
    if (pen.canvas.width !== n) pen.canvas.width = pen.canvas.height = n;
    lit(from.cells, n, frame.level, frame.phase, image.data);
    pen.putImageData(image, 0, 0);
  }
  $effect(() => {
    if (scene === "glass") {
      const g = glass;
      if (!g || !root || !size.w || !size.h) return;
      void [box.w, box.h, s.prefs.framing];
      g.hues(from.hue, side);
      const r = root.getBoundingClientRect(), b = pane?.getBoundingClientRect(), round = size.h * 0.032;
      const at = b && b.width ? { x: b.left - r.left, y: b.top - r.top, w: b.width, h: b.height, round } : null;
      const a = `a${round} ${round} 0 0 1`;
      hole = at ? `path(evenodd, "M0 0H${size.w}V${size.h}H0ZM${at.x + round} ${at.y}h${at.w - 2 * round}${a} ${round} ${round}v${at.h - 2 * round}${a} ${-round} ${round}h${2 * round - at.w}${a} ${-round} ${-round}v${2 * round - at.h}${a} ${round} ${-round}Z")` : "none";
      g.shape(size.w, size.h, true, at);
    } else if (scene !== "pixels") return;
    draw();
    if (!moving || !s.prefs.sound) return;
    return run((seconds) => { pulse.step(seconds); draw(); }, pulse.rate);
  });

  // A single composited turn per track. A seek changes the target of the same transition.
  const angle = $derived.by(() => {
    const time = Math.max(0, position ?? 0);
    if (reduced) return -2 * Math.floor(time);
    const lead = active && !reduced && track?.state === "playing" && !held && position !== null ? 1 : 0;
    return -360 * Math.min(1, (time + lead) / (track?.seconds || 180));
  });
</script>


{#snippet key(id: string, name: Pic, on = false)}
  <span class={["key", id, { on, down: hands?.down === id, over: hands?.over === id }]} data-spot={id} aria-disabled={id === "star" && s.liked == null}><Pix {name} size={id === "play" ? 17 : 14} /></span>
{/snippet}

<div class={["tune", scene, s.prefs.framing, `words-${words}`, { mac, plain: scene === "glass" && !glass, black, moving, still, pale, reduced, active, playing: track?.state === "playing" }]}
  style:--ink={pale ? "#000" : "#fff"} style:background-color={base} style:--base={base} style:--l1={css(from.hue, 0.16)} style:--l2={css(from.hue, 0.3)} style:--l3={css(from.hue, 0.46)} style:--l4={css(from.hue, 0.66)} style:--l5={css(from.hue, 0.93)}  style:--lamp-opacity={black ? 1 : .72} style:--ribs={RIBS} bind:this={root} bind:clientWidth={size.w} bind:clientHeight={size.h} aria-hidden="true">
  {#if scene === "glass"}<canvas class="lamp" {@attach lamp}></canvas><div class="ribs" style:clip-path={hole}></div>{/if}
  {#if scene === "cards"}
    <div class="disc"></div>
    <div class={["wheel",{stepped:reduced || !active || still || held}]} data-area data-clock style:--needle={NEEDLE}><svg viewBox="0 0 400 400" style:transform={"rotate(" + angle + "deg)"}>{#each { length: 180 } as _, i (i)}<line x1="200" x2="200" y1="3" y2={i % 5 ? 12 : 18} transform={`rotate(${i * 2} 200 200)`} />{/each}</svg><i></i></div>
    <div class="fan">
      {#each fan as slot (slot.id)}
        <div class="card" data-place={slot.place} style:--n={slot.place} style:--depth={Math.abs(slot.place)} data-fill={slot.fill || undefined} style:z-index={slot.layer}>
          {#if slot.cover}<img src={slot.cover} alt="" />{/if}
        </div>
      {/each}
    </div>
  {:else if scene === "pixels"}
    <canvas class={["squares", { tight: from.side > 40 }]} style:--cut={from.side} width={from.side} height={from.side} bind:this={squares}></canvas>
  {/if}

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
        {#if s.keeps && track}{@render key("star", s.pressable ? (s.liked ? "loved" : "heart") : "star", s.liked === true)}{:else}<span></span>{/if}
        {@render key("back", "back")}{@render key("play", s.track?.state === "playing" ? "pause" : "play")}{@render key("next", "next")}
        {#if s.keeps && track}{@render key("plus", "plus", !!hands.lists)}{:else}<span></span>{/if}
      </div>
      {#if hands.note}<small class="note">{hands.note}</small>{/if}
      {#if hands.lists}<div class="lists" data-area>{#each hands.lists.slice(0, 8) as l (l.id)}<span class={{ down: hands.down === `list:${l.id}`, over: hands.over === `list:${l.id}` }} data-spot={`list:${l.id}`}>{l.name}</span>{:else}<span>플레이리스트가 없습니다</span>{/each}</div>{/if}
    {/if}
  </div>
  {/if}
  <!-- The Mac has keys beside the name already: a second set only where there is no name. -->
  {#if desktop && remoteHands && s.prefs.remote !== false && (!mac || words === "none")}
    <div class={["remote",{near:!!remoteHands.over}]} style:color={pale ? "#121212" : "#fff"}>
      {#each ["back","play","next","star"] as id (id)}
        <span data-spot={id} aria-label={id==="star" ? "좋아요" : id==="back" ? "이전 곡" : id==="next" ? "다음 곡" : "재생 또는 일시 정지"} title={id==="star" && s.liked == null ? (s.pressable ? "음악 앱의 즐겨찾기를 확인할 수 없습니다" : s.spotify ? "Spotify 재생 줄을 확인할 수 없습니다" : "Spotify에서 사용할 수 있습니다") : undefined} aria-disabled={id==="star" && s.liked == null}
          class={{lit:id==="star" && s.liked===true, tapped:remoteHands.down===id}}>
          <Pix name={id==="star" ? (s.liked ? "loved" : "heart") : id==="back" ? "back" : id==="next" ? "next" : track?.state==="playing" ? "pause" : "play"} size={19}/>
        </span>
      {/each}
      {#if remoteHands.note || (remoteHands.over === "star" && s.liked == null)}<small>{remoteHands.note || (s.pressable ? "음악 앱의 즐겨찾기를 확인할 수 없습니다" : s.spotify ? "Spotify 재생 줄을 확인할 수 없습니다" : "Spotify에서 사용할 수 있습니다")}</small>{/if}
    </div>
  {/if}
  {#if track?.seconds}<div class="total"><SongClock {track} {exact} {position} {active} {still} {aim} {held} {pale} /></div>{/if}
  {#if !black && s.photo && s.prefs.hasPhoto && !still}<img class="photo" src={s.photo} alt="" />{/if}
</div>

<style>
  .remote { position:absolute; font-family:var(--ui-font); left:3cqw; bottom:auto; display:flex; z-index:18; opacity:.48; transition:opacity .18s; pointer-events:auto; }
  .remote.near { opacity:1 }
  .remote span { display:grid; place-items:center; width:46px; height:46px; transition:scale .16s ease-out }
  .remote span.tapped { scale:1.23 }
  .remote span.lit { color:#ff8126 }
  .remote span[aria-disabled=true] { opacity:.38 }
  @media (prefers-reduced-motion:reduce) { .remote,.remote span { transition:none } }
  .tune { position: relative; width: 100%; height: 100%; overflow: hidden; container-type: size; transition: background-color 650ms ease; color:var(--ink); --edge: #ffffff2b; }
  i { display: block; } img { display: block; object-fit: cover; } p { margin: 0; }
  /* The still picture for where there is no WebGL. */

  .pane { position: absolute; left: 7cqw; bottom: 12cqh; z-index: 12; box-sizing: border-box; display: grid; gap: 2.2cqh; width: 46cqh; padding: 2.6cqh; border-radius: 3.2cqh; box-shadow: inset 0 0 0 1px var(--edge), inset 0 1px 0 #ffffff3d; }
  .wide .pane { width: 40cqh; } .close .pane { width: 54cqh; }
  /* Over the wheel and the cards the light behind it is not all there is, so it is a little darker by itself. */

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
  .total { position: absolute; right: 7cqw; bottom: 11cqh; z-index: 4; --high: 15cqh; } .pixels .total { --high: 11.5cqh; bottom: 10cqh; } .wide .total { --high: 12cqh; } .close.glass .total { --high: 18cqh; }

  .disc, .wheel { position:absolute; top:73cqh; width:76cqh; height:76cqh; left:50%; margin-left:-38cqh; border-radius:50%; }
  .disc { background:var(--base); box-shadow:inset 0 0 0 1px var(--edge); }
  .wheel svg { width:100%; height:100%; transition: transform 1s linear; }
  .active.playing .wheel svg { will-change:transform; }
  .tune:not(.playing) .wheel svg { transition: transform 550ms ease-out; }
  .tune .wheel.stepped svg { transition:none; will-change:auto; }
  line { stroke:var(--ink); stroke-width:1.25; }
  .wheel i { position:absolute; left:50%; top:0; width:.5cqh; height:5cqh; margin-left:-.25cqh; border-radius:1cqh; background:var(--needle); }
  .fan { position:absolute; left:50%; top:calc(36cqh - var(--album) / 2); height:var(--album); width:0; z-index:2; }
  .cards { --album:min(40cqh, 43cqw); }
  .wide.cards { --album:min(33cqh, 43cqw); }
  .close.cards { --album:min(46cqh, 43cqw); }
  .larger.cards { --album:min(57cqh, 43cqw); }
  .full.cards { --album:min(70cqh, 43cqw); }
  .cards .card {
    aspect-ratio:.9;
    transform:translateX(calc(-50% + var(--n) * min(88%, 24cqw - var(--album) * .315))) rotate(calc(var(--n) * 13deg))
      translateY(calc(var(--depth) * 3cqh));
  }
  .cards .total { bottom:5cqh; --high:8cqh; pointer-events:auto; }
  .cards .fan { pointer-events:none; }
  .tune .song p, .tune .names p { color:var(--ink); opacity:1; }
  .tune .wheel { clip-path:inset(0 0 63%); }
  .tune .wheel svg { display:block; }
  .tune .pane, .tune .total { color:var(--ink); background:var(--base); border-radius:3cqh; text-shadow:none; }
  .tune:not(.active) .card img { animation:none; }
  .tune .pane, .tune .total, .disc { background-color:var(--base); }
  .tune .names .soft, .tune .song small, .tune .names b { color:inherit; opacity:1; }
  .tune.cards .pane { left:2cqw; width:calc(46cqw - var(--album) / 2); max-width:38cqh; }

  .tune.cards .pane { bottom:8cqh; }
  .tune.cards .total { width:min(70cqh, 74cqw); left:50%; right:auto; transform:translateX(-50%); display:grid; justify-items:center; }
  .cards .keys { grid-template-columns:repeat(5,minmax(0,1fr)); gap:0; }
  .cards .key { width:min(40px, 100%); }
  .tune.reduced, .tune.reduced .card, .tune:not(.active) .card { transition:none; }
  .tune .keys .key { color:var(--ink); }
  .tune .keys .key.on { color:var(--base); background:var(--ink); }

  .tune .pane, .tune .total, .disc { transition:background-color 650ms ease; }
  @media (prefers-reduced-motion: reduce) { .tune, .tune * { transition:none!important; } }
  .card img { animation: appear 320ms ease-out; }
  @media (prefers-reduced-motion: reduce) { .card img { animation: none; } }
  @keyframes appear { from { opacity: 0; } }
  .card { position: absolute; left: 0; top: 0; height: 100%; overflow: hidden; border-radius: 3.2cqh; background: radial-gradient(90% 70% at 50% 100%, var(--l5), var(--l4) 28%, var(--l3) 52%, var(--l1) 82%, #000); box-shadow: 0 3cqh 7cqh #000a; transition: transform 420ms cubic-bezier(0.2, 0.78, 0.2, 1); } .card img { width: 100%; height: 100%; } .card::after { content: ""; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px var(--edge), inset 0 1px 0 #ffffff4d; }

  /* So many points to a side, enlarged; the sharp round squares are the holes of a still mask. A whole number of points
     to each, so that the mask ends where the picture does. */
  .squares { --hole: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20'%3E%3Crect x='1' y='1' width='18' height='18' rx='4.4'/%3E%3C/svg%3E"); position: absolute; right: 7cqw; top: 9cqh; --side: 61cqh; --one: calc(var(--cut) * 1px); width: round(down, var(--side), var(--one)); height: round(down, var(--side), var(--one)); image-rendering: pixelated; -webkit-mask: var(--hole) 0 0 / calc(100% / var(--cut)) calc(100% / var(--cut)); mask: var(--hole) 0 0 / calc(100% / var(--cut)) calc(100% / var(--cut)); }
  .tight { --hole: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20'%3E%3Crect x='.7' y='.7' width='18.6' height='18.600' rx='4'/%3E%3C/svg%3E"); }
  .wide .squares { --side: 52cqh; top: 15cqh; } .close .squares { --side: 70cqh; top: 6cqh; }

  .photo { position: absolute; right: 7cqw; top: 11cqh; z-index: 5; width: 20cqh; height: 20cqh; border-radius: 2.8cqh; box-shadow: 0 2cqh 5cqh #0009; } .cards .photo { right: 3cqw; top: auto; bottom: 12cqh; } .pixels .photo { right: auto; left: 7cqw; }
  /* The song written large in the upper left, and its buttons alone below. */
  .names { position: absolute; left: 7cqw; top: 14cqh; z-index: 11; max-width: 50cqw; text-wrap: balance; word-break: keep-all; overflow-wrap: anywhere; text-shadow: 0 0.4cqh 3cqh #00000059; } .names b { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; font-size: 8.6cqh; font-weight: 780; letter-spacing: -0.035em; line-height: 1.1; } .names .soft { -webkit-line-clamp: 1; line-clamp: 1; opacity: 0.78; }
  .names p { display: grid; gap: 0.5cqh; margin-top: 2.6cqh; } .names p b { -webkit-line-clamp: 1; line-clamp: 1; font-size: 4cqh; font-weight: 720; letter-spacing: -0.02em; line-height: 1.2; } .wide .names b { font-size: 6.6cqh; } .close .names b { font-size: 10.4cqh; } .names p b, .wide .names p b, .close .names p b { font-size: 4cqh; }
  .words-large .pane { width: auto; padding: 1.4cqh 2cqh; border-radius: 5cqh; } .words-large .keys { gap: 6px; }
  /* What it has to say takes the place of the buttons for a moment, so that nothing moves. */
  .words-large .note { position: absolute; inset: 0; display: grid; place-items: center; border-radius: inherit; background: #17191d; } .pale.words-large .note { background: #fff; }
  .pixels .names { max-width: 44cqw; } .pixels.close .names { max-width: 38cqw; } .words-large:not(.cards) .photo { right: auto; left: 7cqw; top: auto; bottom: 27cqh; width: 16cqh; height: 16cqh; }
  .cards .names { left: 3cqw; top: auto; bottom: 24cqh; max-width: 22cqw; } .cards .names b { font-size: 4.4cqh; } .cards .names p { margin-top: 1.2cqh; } .cards .names p b { font-size: 2.7cqh; }
  .pale { color: #000; --edge: #00000014; } .pale .pane { box-shadow: 0 2cqh 6cqh #0000001a; } .pale .song small { color: #17191db8; } .pale .song img { box-shadow: 0 1cqh 3cqh #0003; }
  .pale .names { text-shadow: none; }
  .pale .card { box-shadow: 0 3cqh 7cqh #0000002e; background: radial-gradient(90% 70% at 50% 100%, var(--l5), color-mix(in srgb, var(--l5), #fff 45%) 45%, color-mix(in srgb, var(--l5), #fff 78%)); }
  .pale .ticks i { background: #17191d38; } .pale .ticks .hot { background: #17191d; } .pale .key.play { background: #17191d14; } .pale .key.on { background: #17191d; color: #fff; } .pale .key.over:not(.on) { background: #17191d1a; } .pale .key.down { background: #17191d33; }
  .pale .lists { background: #fffffff2; } .pale .lists .over { background: #17191d14; } .pale .lists .down { background: #17191d2b; } .pale .photo { box-shadow: 0 2cqh 5cqh #0003; }
  @media (prefers-reduced-motion: reduce) { .song img { animation: none; } .card, .key { transition: none; } }
  .lamp, .ribs { position: absolute; inset: 0; width: 100%; height: 100%; }
  .ribs { background: repeating-linear-gradient(90deg, #ffffff17 0 1px, #00000040 1px 2px, transparent 2px calc(100% / var(--ribs))); -webkit-mask-image: linear-gradient(#0000, #000 14% 62%, #0000 96%); mask-image: linear-gradient(#0000, #000 14% 62%, #0000 96%); }
  .plain .ribs { background: repeating-linear-gradient(90deg, #ffffff2e 0, #ffffff08 12%, #00000000 45%, #00000073 calc(100% / var(--ribs))); }
  .glass .lamp { opacity:var(--lamp-opacity); }
  .glass .pane { background:color-mix(in srgb,var(--base) 45%,transparent); }
  .tune { isolation:isolate; }
  .tune .names, .tune .names p {
    background:transparent;
    color:white;
    text-shadow:none;
    box-shadow:none;
  }
  .tune .names { mix-blend-mode:difference; box-sizing:border-box; }
  /* The opposite of a grey is the same grey: over the glass the words keep one ink. */
  .tune.mac.glass .names { mix-blend-mode:normal; }
  .tune.mac.glass .names, .tune.mac.glass .names p { color:#fff; }
  .tune.mac.glass.pale .names, .tune.mac.glass.pale .names p { color:#121212; }
  .tune.cards .names b { font-size:clamp(16px, 5cqh, 6cqw); }
  .tune.cards .names p b { font-size:clamp(12px, 2.7cqh, 4cqw); }
  .card[data-fill] { pointer-events:none; }
  .tune.cards .names { top:auto; bottom:24cqh; width:30cqw; max-width:45cqh; }
  .remote:global(.above) small { top:auto; bottom:100%; }
  .remote small { position:absolute; top:calc(100% + 2px); white-space:nowrap; inset-inline:0; text-align:center; font-size:11px; }
</style>
