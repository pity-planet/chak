<script lang="ts">
  /** The song, unfolded out of the Dock: its controls, the playlists it can go into and the songs heard before it. */
  import { onMount } from "svelte";
  import { call, subscribe, type AmbientState, type HeardSong, type Playlist } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import { place } from "../look/place.svelte";
  import { length, reason } from "../look/song";

  /** `onmove` pushes the light of the card. */
  let { onmove }: { onmove: (x: number, y: number) => void } = $props();
  let s = $state.raw<AmbientState | null>(null);
  let lists = $state.raw<Playlist[] | null>(null);
  let heard = $state.raw<HeardSong[]>([]);
  let side = $state<"heard" | "lists">("heard");
  let busy = $state(""), said = $state("");
  let seen = $state(!document.hidden);
  /** Playlists the current song was put into from here. */
  let into = $state<Record<string, "new" | "already">>({});

  async function perform(name: string, work: () => Promise<string | void>) {
    if (busy) return;
    [busy, said] = [name, ""];
    try { said = (await work()) ?? ""; } catch (e) { said = e instanceof Error ? e.message : reason(e); }
    busy = "";
  }
  const take = (v: AmbientState) => {
    if (v.track?.title !== s?.track?.title || v.track?.artist !== s?.track?.artist) into = {};
    s = { ...v, sourceApp: v.sourceApp === undefined ? s?.sourceApp ?? null : v.sourceApp };
  };
  const source = $derived(s?.player === "system" ? s.sourceApp :
    s?.player === "apple_music" ? { id: "com.apple.Music", name: "음악" } :
    s?.player === "spotify" ? { id: "com.spotify.client", name: "Spotify" } : null);
  async function openSource() {
    if (source) await call("apps.launch", { id: source.id });
  }
  const songs = async () => { heard = await call("media.heard", { limit: 30 }).catch(() => []); };
  async function show(to: typeof side) {
    onmove(to === "lists" ? 700 : -700, 0);
    side = to;
    if (to === "lists" && !lists && s?.keeps) await perform("lists", async () => { lists = await call("media.playlists", {}); });
  }
  onMount(() => {
    let request = 0;
    const load = async (card = false) => {
      const turn = ++request;
      try {
        const v = await call("media.status", { card });
        if (turn === request) take(v);
      } catch (e) {
        if (turn === request) said = e instanceof Error ? e.message : reason(e);
      }
    };
    const listsRequested = localStorage.getItem("tile.media") === "lists";
    localStorage.removeItem("tile.media");
    void load(true).then(() => { if (listsRequested) void show("lists"); });
    void songs();
    const stop = subscribe(({ type, payload }) => {
      if (type === "ambient.changed") {
        const v = payload as AmbientState;
        const changed = v.track?.title !== s?.track?.title || v.track?.artist !== s?.track?.artist || v.player !== s?.player;
        take({ ...v, players: s?.players ?? [], sourceApp: changed ? null : s?.sourceApp ?? null });
        if (changed && v.player === "system") load();
      }
      else if (type === "songs.changed") void songs();
    }, () => { load(); void songs(); });
    return () => { request++; void stop.then((f) => f()); };
  });
  const track = $derived(s?.track?.title ? s.track : null);
  const plays = $derived(s?.track?.state === "playing");
  const at = place(() => s?.track, () => seen);
  const share = $derived(track?.seconds && at.now !== null ? Math.min(1, at.now / track.seconds) : 0);
  const control = (action: "previous" | "play_pause" | "next") => {
    onmove(action === "previous" ? -900 : action === "next" ? 900 : 0, action === "play_pause" ? -700 : 0);
    void perform(action, async () => take(await call("media.control", { action })));
  };
</script>

<svelte:document onvisibilitychange={() => { seen = !document.hidden; }} />

<div class="top">
  {#if s?.cover}<img src={s.cover} alt="" />{:else}<span class="none" aria-hidden="true"><Pix name="music" size={30} /></span>{/if}
  <p><b>{track?.title ?? "음악"}</b>{#if track?.artist}<small>{track.artist}</small>{:else if s && !s.prefs.connected.length}<small>음악 앱 연결</small>{/if}{#if source}<button type="button" class="source" title={source.name} onclick={() => perform("open", openSource)}>{source.name} 열기</button>{/if}</p>
  {#if (s?.keeps || s?.spotify) && track}<button class="star" disabled={(s?.spotify || s?.pressable) && s?.liked == null} type="button" aria-label="즐겨찾기" title={s?.pressable && s.liked == null ? "음악 앱의 즐겨찾기를 확인할 수 없습니다" : s?.spotify && s?.liked == null ? "Spotify에서 좋아요를 확인할 수 없습니다" : "즐겨찾기"} aria-pressed={s.liked === true} onclick={() => { onmove(0, -500); void perform("star", async () => take(await call("media.like", { on: s?.liked !== true }))); }}><Pix name={s?.spotify || s?.pressable ? (s?.liked ? "loved" : "heart") : "star"} size={15} /></button>{/if}
</div>
<div class="way" role="progressbar" aria-label="재생 위치" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share * 100)}><i style:width={`${share * 100}%`}></i></div>
<p class="times"><span>{track && at.now !== null ? length(at.now) : ""}</span><span>{track?.seconds ? length(track.seconds) : ""}</span></p>
<div class="keys">
  <button type="button" aria-label="이전 곡" onclick={() => control("previous")}><Pix name="back" size={16} /></button>
  <button type="button" class={["play", { busy: busy === "play_pause" }]} aria-label={plays ? "일시 정지" : "재생"} onclick={() => control("play_pause")}><Pix name={plays ? "pause" : "play"} size={20} /></button>
  <button type="button" aria-label="다음 곡" onclick={() => control("next")}><Pix name="next" size={16} /></button>
</div>
<div class="seg" role="radiogroup" aria-label="보여 줄 목록">{#each [["heard", "들은 곡"], ["lists", "플레이리스트에 추가"]] as const as [k, name] (k)}<button type="button" role="radio" aria-checked={side === k} onclick={() => show(k)}>{name}</button>{/each}</div>
<div class="rows">
  {#if side === "heard"}
    {#each heard as h (h.id)}<button type="button" aria-label={`${h.title}, ${h.artist} 재생`} onclick={() => { onmove(0, -900); void perform("song", async () => take(await call("media.play", { id: h.id }))); }}><b>{h.title}</b><small>{h.artist}</small></button>
    {:else}<p class="empty">{s?.prefs.history === false ? "기록하지 않도록 설정했습니다." : "아직 들은 곡이 없습니다."}</p>{/each}
  {:else if s && !s.keeps}<p class="empty">Apple Music에서만 사용할 수 있습니다.</p>
  {:else if !track}<p class="empty">재생 중인 곡이 없습니다.</p>
  {:else}
    {#each lists ?? [] as l (l.id)}<button type="button" disabled={!!into[l.id]} onclick={() => { onmove(0, -500); void perform("add", async () => { const { outcome } = await call("media.add", { playlist: l.id }); into[l.id] = outcome; }); }}><b>{l.name}</b><small>{into[l.id] === "new" ? "추가했습니다." : into[l.id] ? "이미 있습니다." : ""}</small></button>
    {:else}{#if lists}<p class="empty">플레이리스트가 없습니다.</p>{/if}{/each}
  {/if}
</div>
<span class="said" role="status">{busy === "play_pause" && !plays ? "음악 앱을 열고 있습니다." : busy === "lists" ? "불러오고 있습니다." : busy === "add" ? "추가하고 있습니다." : said}</span>

<style>
  button.star:disabled { opacity: .36 }
  button.star[aria-pressed="true"] { color: #ff832b }
  button.star:active { scale: 1.22 }
  button.star[aria-pressed="true"]:enabled { animation:confirm-like .22s ease-out }
  @keyframes confirm-like { 50% { scale:1.2 } }
  @media (prefers-reduced-motion:reduce) { button.star[aria-pressed="true"]:enabled { animation:none } }
  button.star { transition:scale 140ms ease-out }
  .top { display: flex; align-items: center; gap: 12px; } .top img, .none { flex: none; width: 96px; height: 96px; border-radius: 15px; object-fit: cover; } .none { display: grid; place-items: center; background: #ffffff1f; }
  .source { display: block; max-width: 100%; margin-top: 5px; padding: 3px 9px; border-radius: 10px; background: #ffffff21; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font: inherit; font-size: 12px; }
  .top p { flex: 1; min-width: 0; margin: 0; } .top :is(b, small) { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 1; line-clamp: 1; } .top b { font-size: 16px; font-weight: 650; line-height: 1.25; } .top small { margin-top: 3px; font-size: 12.5px; color: var(--dim); }
  button { color: inherit; border: 0; }
  .star { flex: none; display: grid; place-items: center; width: 34px; height: 34px; padding: 0; border-radius: 50%; background: #ffffff1f; } .star[aria-pressed="true"] { background: #fff; color: #0a0c11; }
  .way { height: 4px; overflow: hidden; border-radius: 2px; background: #ffffff33; } .way i { display: block; height: 100%; border-radius: inherit; background: #fff; }
  .times { display: flex; justify-content: space-between; min-height: 15px; margin: -5px 0 0; font-size: 11px; font-variant-numeric: tabular-nums; color: var(--dim); }
  .keys { display: flex; align-items: center; justify-content: center; gap: 18px; margin-top: -10px; } .keys button { display: grid; place-items: center; width: 40px; height: 40px; padding: 0; border-radius: 50%; background: none; transition: transform var(--press), background-color var(--press); } .keys button:hover { background: #ffffff24; } .keys button:active { transform: scale(0.92); } .keys .play { width: 52px; height: 52px; background: #fff; color: #0a0c11; } .keys .busy { opacity: 0.6; }
  .seg { align-self: stretch; display: flex; } .seg button { flex: 1; min-height: 26px; padding: 0 8px; font-size: 12px; }
  .rows { display: grid; gap: 2px; align-content: start; flex: 1; min-height: 0; margin: 0 -6px; padding: 2px 6px; overflow-y: auto; } .rows button { display: flex; align-items: baseline; gap: 10px; min-width: 0; padding: 7px 10px; border-radius: 10px; background: none; text-align: left; } .rows button:hover:not(:disabled) { background: #ffffff24; } .rows b { flex: 1; overflow: hidden; font-size: 13px; font-weight: 550; text-overflow: ellipsis; white-space: nowrap; } .rows small { flex: none; max-width: 42%; overflow: hidden; font-size: 11.5px; text-overflow: ellipsis; white-space: nowrap; color: var(--dim); }
  .empty { margin: 14px 0; font-size: 12.5px; text-align: center; color: var(--dim); } .said { min-height: 16px; font-size: 12px; line-height: 1.35; text-align: center; }
</style>
