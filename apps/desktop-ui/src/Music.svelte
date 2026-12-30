<script lang="ts">
  /** Settings page for players and the desktop scene. */
  import Pix from "./look/Pix.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type AmbientState } from "./lib/api";
  import Tune from "./look/Tune.svelte";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let s = $state<AmbientState | null>(null);
  let problem = $state("");
  const load = async () => {
    try { s = await call("media.status", {}); problem = ""; } catch (e) { problem = e instanceof Error ? e.message : "음악 정보를 불러오지 못했습니다."; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "ambient.changed" || type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  type Change = Parameters<typeof call<"ambient.set">>[1];
  const set = (c: Change) => act(async () => { await call("ambient.set", c); });
  const SCENES: [AmbientState["prefs"]["scene"], string][] = [["color", "색"], ["glass", "글래스"], ["cards", "카드"], ["pixels", "픽셀"]];
  const GROUNDS: [AmbientState["prefs"]["ground"], string][] = [["dark", "검정"], ["light", "흰색"]];
  const WORDS: [AmbientState["prefs"]["words"], string][] = [["large", "크게"], ["card", "카드"], ["none", "없음"]];
  const DETAILS: [AmbientState["prefs"]["detail"], string][] = [["coarse", "굵게"], ["medium", "보통"], ["fine", "촘촘하게"]];
  const FRAMES: [AmbientState["prefs"]["framing"], string][] = [["wide", "작게"], ["medium", "보통"], ["close", "크게"]];
  const SEASONS: [AmbientState["prefs"]["season"], string][] = [["none", "없음"], ["spring", "봄"], ["summer", "여름"], ["autumn", "가을"], ["winter", "겨울"], ["auto", "자동"]];
  /** The picker shows the scenes as they are now, each with the user's own cover and photo, but without words. */
  const shown = (scene: AmbientState["prefs"]["scene"]): AmbientState | null => (s ? { ...s, prefs: { ...s.prefs, scene, framing: "medium" } } : null);
  const mac = navigator.userAgent.includes("Mac");
  const any = $derived(!!s?.players.some((p) => p.installed));
  const stateText = { playing: "재생 중", paused: "일시 정지", stopped: "정지" } as const;
</script>

{#if problem}
  <div class="group"><div class="row"><span class="grow">{problem}</span></div></div>
{:else if s}
  <div class="group">
    {#each s.players as p (p.id)}
      <div class="row">
        <span class="grow">{p.name}{#if !mac}<span class="note">윈도우에서는 Spotify를 추천합니다. 여러 앱이 함께 재생되면 Spotify를 먼저 보여 줍니다</span>{/if}{#if !p.installed}<span class="note">설치되어 있지 않습니다</span>{:else if !p.running && !s.prefs.connected.includes(p.id)}<span class="note">앱을 먼저 여세요</span>{/if}</span>
        {#if p.installed}
          <button class="btn" type="button" disabled={!s.prefs.connected.includes(p.id) && !p.running}
            onclick={() => act(async () => { await call("media.connect", { player: p.id, connected: !s?.prefs.connected.includes(p.id) }); })}>{s.prefs.connected.includes(p.id) ? "연결 해제" : "연결"}</button>
        {/if}
      </div>
    {/each}
    <div class="row">
      <span class="grow">{#if s.track?.title}{s.track.title}<span class="note">{s.track.artist}{s.track.album ? ` · ${s.track.album}` : ""}</span>{:else}<span class="dim">{s.prefs.connected.length ? "재생 중인 곡이 없습니다" : any ? "재생을 누르면 음악 앱에 연결합니다" : "설치된 음악 앱이 없습니다"}</span>{/if}</span>
      {#if s.track?.title}<State tone={s.track.state === "playing" ? "good" : "off"} text={stateText[s.track.state]} />{/if}
      <button class="btn" type="button" aria-label="이전 곡" disabled={!s.prefs.connected.length} onclick={() => act(() => call("media.control", { action: "previous" }))}><Pix name="back" size={13} /></button>
      <button class="btn" type="button" aria-label="재생/일시정지" disabled={!any} onclick={() => act(() => call("media.control", { action: "play_pause" }))}><Pix name={s.track?.state === "playing" ? "pause" : "play"} size={13} /></button>
      <button class="btn" type="button" aria-label="다음 곡" disabled={!s.prefs.connected.length} onclick={() => act(() => call("media.control", { action: "next" }))}><Pix name="next" size={13} /></button>
    </div>
  </div>
  <div class="headline"><h2>음악 배경화면</h2><span class="grow"></span><Switch checked={s.prefs.on} label="음악 배경화면" onchange={(on) => set({ on })} /></div>
  <div class="scenes" role="radiogroup" aria-label="배경화면 종류">{#each SCENES as [id, name] (id)}{const one = $derived(shown(id))}<button type="button" role="radio" aria-checked={s.prefs.scene === id} aria-label={name} onclick={() => set({ scene: id })}><span class="face">{#if one}<Tune s={one} still />{/if}</span><small>{name}</small></button>{/each}</div>
  <div class="group">
    <div class="row"><span class="grow">바탕{#if s.prefs.scene === "glass"}<span class="note" id="ground-why">글래스는 검은 바탕만 있습니다</span>{/if}</span><div class="seg" role="radiogroup" aria-label="바탕" aria-describedby={s.prefs.scene === "glass" ? "ground-why" : undefined}>{#each GROUNDS as [id, name] (id)}<button type="button" role="radio" disabled={s.prefs.scene === "glass"} aria-checked={s.prefs.scene === "glass" ? id === "dark" : s.prefs.ground === id} onclick={() => set({ ground: id })}>{name}</button>{/each}</div></div>
    <div class="row"><span class="grow">노래 이름</span><div class="seg" role="radiogroup" aria-label="노래 이름">{#each WORDS as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.words === id} onclick={() => set({ words: id })}>{name}</button>{/each}</div></div>
    {#if navigator.userAgent.includes("Windows")}
      <div class="row"><span class="grow">브라우저의 소리도 음악으로 보기</span><Switch checked={s.prefs.browserMusic} label="브라우저의 소리도 음악으로 보기" onchange={(browserMusic) => set({ browserMusic })} /></div>
    {/if}
    <div class="row"><span class="grow">재생 중에만 표시</span><Switch checked={s.prefs.onlyPlaying} label="재생 중에만 표시" onchange={(onlyPlaying) => set({ onlyPlaying })} /></div>
    <div class="row"><span class="grow">음악 소리에 맞춰 움직이기<span class="note" id="sound-why">{s.soundMissing ?? (s.prefs.sound && s.soundSilent ? "소리가 전달되지 않습니다. 시스템 설정 > 개인정보 보호 및 보안 > 화면 및 시스템 오디오 녹음에서 허용하세요." : "음악 앱의 소리 크기만 확인합니다. 녹음하거나 저장하지 않습니다.")}</span></span><Switch checked={s.prefs.sound} disabled={!!s.soundMissing} label="음악 소리에 맞춰 움직이기" describedby="sound-why" onchange={(sound) => set({ sound })} /></div>
    {#if s.prefs.scene !== "color"}<div class="row"><span class="grow">앨범 이미지 크기</span><div class="seg" role="radiogroup" aria-label="앨범 이미지 크기">{#each FRAMES as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.framing === id} onclick={() => set({ framing: id })}>{name}</button>{/each}</div></div>{/if}
    {#if s.prefs.scene === "pixels"}<div class="row"><span class="grow">앨범 픽셀</span><div class="seg" role="radiogroup" aria-label="앨범 픽셀">{#each DETAILS as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.detail === id} onclick={() => set({ detail: id })}>{name}</button>{/each}</div></div>{/if}
    <label class="row"><span class="grow">계절 효과</span><select class="btn" value={s.prefs.season} onchange={(e) => set({ season: e.currentTarget.value as AmbientState["prefs"]["season"] })}>{#each SEASONS as [id, name] (id)}<option value={id}>{name}</option>{/each}</select></label>
    <div class="row"><span class="grow">배경에 넣을 사진</span>
      <button class="btn" type="button" onclick={() => act(() => call("ambient.photo", { remove: false }))}>{s.prefs.hasPhoto ? "변경…" : "선택…"}</button>
      {#if s.prefs.hasPhoto}<button class="btn" type="button" onclick={() => act(() => call("ambient.photo", { remove: true }))}>제거</button>{/if}
    </div>
  </div>
{/if}

<style>
  .grow { flex: 1; }
  .headline { display: flex; align-items: center; gap: 10px; margin: 22px 0 10px; } .headline h2 { margin: 0; }
  .scenes { display: grid; margin-bottom: 14px; grid-template-columns: repeat(4, 1fr); gap: 10px; }
  .scenes button { display: grid; gap: 6px; padding: 0; border: 0; background: none; color: inherit; text-align: center; }
  .face { position: relative; aspect-ratio: 1.42; overflow: hidden; border-radius: 16px; } .face::after { content: ""; position: absolute; inset: 0; border: 2px solid var(--selected); border-radius: 16px; opacity: 0; transition: opacity 160ms; } .scenes [aria-checked="true"] .face::after { opacity: 1; }
  small { font-size: 12px; } .scenes [aria-checked="true"] small { font-weight: 650; }
</style>
