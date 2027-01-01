<script lang="ts">
  /** The archive of music, to write a diary by: a month with the days that had music lit, and what was heard on the one
      that is chosen, with the hour and the songs that became favourites. */
  import { onMount } from "svelte";
  import { call, subscribe, type AmbientState, type SongArchive } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import Twice from "../lib/Twice.svelte";
  import { light } from "../look/light.svelte";
  import Pix from "../look/Pix.svelte";
  import { month } from "../look/song";
  import type { Act } from "./index";

  let { act }: { act: Act } = $props();
  let a = $state.raw<SongArchive | null>(null);
  let history = $state<boolean | null>(null);
  let stars = $state(false);
  let showSources = $state(false);
  let problem = $state("");
  /** The day the person picked; until then the latest one with music. */
  let picked = $state<string | null>(null);
  let shown = $state.raw<[year: number, month: number]>([new Date().getFullYear(), new Date().getMonth()]);
  const parts = (day: string) => day.split("-").map(Number) as [number, number, number];
  const date = (day: string) => { const [y, m, d] = parts(day); return new Date(y, m - 1, d); };
  let asked = 0;
  async function load() {
    const mine = ++asked;
    try {
      const next = await call("media.archive", picked ? { day: picked } : {});
      if (mine !== asked) return;
      const first = !a;
      a = next; problem = "";
      if (first && next.day) { const [y, m] = parts(next.day); shown = [y, m - 1]; }
    } catch (e) { if (mine === asked) problem = e instanceof Error ? e.message : "음악 보관함을 불러오지 못했습니다."; }
  }
  const prefs = async () => { const s: AmbientState | null = await call("media.status", {}).catch(() => null); history = s?.prefs.history ?? null; };
  onMount(() => {
    void load(); void prefs();
    const stop = subscribe(({ type }) => { if (type === "songs.changed" || type === "modules.changed") void load(); if (type === "ambient.changed" || type === "modules.changed") void prefs(); }, () => { void load(); void prefs(); });
    return () => void stop.then((f) => f());
  });
  const of = $derived(new Map(a?.days.map((d) => [d.day, d])));
  const most = $derived(Math.max(8, ...(a?.days.map((d) => d.heard) ?? [])));
  const cells = $derived(month(...shown));
  const nth = (y: number, m: number) => y * 12 + m;
  const ends = $derived.by(() => {
    const now = new Date(), last = a?.days.at(-1)?.day, [y, m] = last ? parts(last) : [now.getFullYear(), now.getMonth() + 1];
    return [nth(y, m - 1), nth(now.getFullYear(), now.getMonth())] as const;
  });
  const at = $derived(nth(...shown));
  const turn = (by: number) => { shown = [Math.floor((at + by) / 12), (at + by) % 12]; };
  const pick = (day: string) => { picked = day; void load(); };
  const title = $derived(a?.day ? date(a.day).toLocaleDateString("ko-KR", { month: "long", day: "numeric", weekday: "long" }) : "");
  const count = $derived(a?.songs.filter((s) => s.what === "heard").length ?? 0);
  const hour = (iso: string) => new Date(iso).toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit", hour12: false });
  const say = (day: string) => { const d = of.get(day); return `${date(day).toLocaleDateString("ko-KR", { month: "long", day: "numeric" })}, ${d ? `${d.heard}곡${d.liked ? `, 즐겨찾기 ${d.liked}곡` : ""}` : "들은 음악 없음"}`; };
</script>

{#if problem}
  <div class="group"><div class="row"><span class="grow">{problem}</span><button class="btn" type="button" onclick={() => void load()}>다시 시도</button></div></div>
{:else if a}
  <div class="headline">
    <button class="btn" type="button" aria-pressed={!stars} onclick={() => stars = false}>날짜별</button>
    <button class="btn" type="button" aria-pressed={stars} onclick={() => stars = true}>즐겨찾기</button>
  </div>
  {#if stars}
    <div class="group">
      {#each a.favourites ?? [] as h (h.id)}
        <button class="row song" type="button" onclick={() => act(() => call("media.play", {id:h.id}))}>
          <Pix name={h.player === "system" || h.player === "apple_music" ? "loved" : "star"} size={14}/>
          <span class="grow">{h.title}</span><small>{h.artist}</small>
        </button>
      {:else}<p class="dim">즐겨찾기한 곡이 없습니다</p>{/each}
    </div>
  {:else}
  <section class="month" aria-label="음악 달력" {@attach light(() => ({ hue: "rose", x: 0.72, y: 0.1, rx: 0.9, ry: 1.1, rest: 0.6 }))}>
    <header><b>{shown[0]}년 {shown[1] + 1}월</b>
      <button type="button" aria-label="이전 달" disabled={at <= ends[0]} onclick={() => turn(-1)}><Pix name="left" size={13} /></button>
      <button type="button" aria-label="다음 달" disabled={at >= ends[1]} onclick={() => turn(1)}><Pix name="right" size={13} /></button></header>
    <div class="days">
      {#each ["일", "월", "화", "수", "목", "금", "토"] as d (d)}<small aria-hidden="true">{d}</small>{/each}
      {#each cells as day, i (day ?? `none-${i}`)}
        {#if day}
          {const d = $derived(of.get(day))}
          <button type="button" class={["day", { chosen: a.day === day, some: !!d }]} style:--much={d ? 0.14 + 0.4 * Math.min(1, d.heard / most) : 0} disabled={!d} aria-pressed={a.day === day} aria-label={say(day)} onclick={() => pick(day)}>{parts(day)[2]}{#if d?.liked}<i></i>{/if}</button>
        {:else}<span></span>{/if}
      {/each}
    </div>
  </section>

  {#if a.day}
    <div class="headline"><h2>{title}</h2><span class="dim">{count}곡</span><span class="grow"></span><button class="btn" type="button" onclick={() => act(() => call("media.copy_day", { day: a?.day ?? "" }), "복사했습니다")}>일기용으로 복사</button></div>
    <div class="group">
      {#each a.songs as h (h.id)}
        <button class={["row", "song", h.what]} type="button" aria-label={h.what === "heard" ? `${h.title}, ${h.artist} 재생` : `${h.title}, ${h.what === "liked" ? "즐겨찾기에 추가함" : "즐겨찾기를 취소함"}`} onclick={() => act(() => call("media.play", { id: h.id }))}>
          <time datetime={h.at}>{hour(h.at)}</time>
          <span class="grow">{h.title}</span>
          {#if h.what === "heard"}<small>{h.artist}</small>{:else}<small class="mark"><Pix name={h.player === "system" || h.player === "apple_music" ? h.what === "liked" ? "loved" : "heart" : "star"} size={12} />{h.what === "liked" ? "즐겨찾기" : "즐겨찾기 취소"}</small>{/if}
        </button>
      {/each}
    </div>
  {:else}<p class="dim">{history === false ? "기록을 켜면 여기에 들은 음악이 쌓입니다" : "음악을 들으면 여기에 쌓입니다"}</p>{/if}

  {/if}
  <div class="group"><div class="row"><span class="grow">들은 음악 기록<span class="note" id="heard-why">이 컴퓨터에만 저장합니다.</span></span>{#if a.days.length}<Twice label="모두 삭제" ask="정말 삭제할까요?" name="들은 음악" onclick={() => act(async () => { await call("media.forget", {}); picked = null; await load(); })} />{/if}{#if history !== null}<Switch checked={history} label="들은 음악 기록" describedby="heard-why" onchange={(on) => act(async () => { await call("ambient.set", { history: on }); await prefs(); })} />{/if}</div></div>
  {#if a.days.length && navigator.userAgent.includes("Windows")}
    <button class="btn" aria-expanded={showSources} onclick={() => showSources = !showSources}>영상 기록 정리</button>
    {#if showSources}
      <p class="dim" role="status">기존 기록에는 재생 앱과 영상 여부가 남아 있지 않아 골라 지울 수 없습니다.</p>
    {/if}
  {/if}
{/if}

<style>
  .headline button[aria-pressed="true"] { background:var(--ink); color:var(--base) }
  .grow { flex: 1; }
  .month { position: relative; margin-bottom: 18px; padding: 16px 18px 18px; border-radius: 22px; color: #fff; }
  header { display: flex; align-items: center; gap: 6px; margin-bottom: 12px; } header b { flex: 1; font-size: 17px; }
  header button { display: grid; width: 30px; height: 30px; place-items: center; border: 0; border-radius: 50%; background: #ffffff29; color: inherit; } header button:disabled { opacity: 0.35; }
  .days { display: grid; grid-template-columns: repeat(7, 1fr); gap: 5px; text-align: center; } .days small { opacity: 0.75; font-size: 11.5px; }
  .day { position: relative; height: 36px; border: 0; border-radius: 12px; background: rgb(255 255 255 / var(--much)); color: #ffffff8f; font: inherit; font-size: 13px; font-variant-numeric: tabular-nums; } .day.some { color: #fff; font-weight: 650; } .day.some:hover { background: #ffffff8c; } .day.chosen { background: #fff; color: #111; }
  .day i { position: absolute; right: 7px; top: 7px; width: 5px; height: 5px; border-radius: 50%; background: currentColor; }
  .headline { display: flex; align-items: center; gap: 10px; margin: 0 0 10px; } .headline h2 { margin: 0; }
  .song { width: 100%; border: 0; background: none; color: inherit; font: inherit; text-align: left; } .song:hover { background: var(--hover); }
  .song .grow, .song small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .song small { max-width: 40%; font-size: 12px; } .song time { flex: none; width: 44px; font-size: 12px; font-variant-numeric: tabular-nums; color: var(--dim); }
  .mark { display: flex; align-items: center; gap: 5px; } .unliked { opacity: 0.6; }
  .group { margin-bottom: 16px; }
</style>
