<script lang="ts">
  /** Settings page for players and the desktop scene. */
  import Pix from "./look/Pix.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type AmbientState } from "./lib/api";
  import Ground from "./look/MusicGround.svelte";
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
  const set = (c: Change) => act(async () => {
    const state = await call("ambient.set", c);
    if (s) s = { ...s, prefs: state.prefs };
  });
  const SCENES: [AmbientState["prefs"]["scene"], string][] = [["color", "색"], ["glass", "글래스"], ["cards", "카드"], ["pixels", "픽셀"]];
  const WORDS: [AmbientState["prefs"]["words"], string][] = [["large", "크게"], ["card", "카드"], ["none", "없음"]];
  const DETAILS: [AmbientState["prefs"]["detail"], string][] = [["coarse", "굵게"], ["medium", "보통"], ["fine", "촘촘하게"]];
  const FRAMES: [AmbientState["prefs"]["framing"], string][] = [["wide", "작게"], ["medium", "보통"], ["close", "크게"], ["larger", "아주 크게"], ["full", "가득"]];
  const SEASONS: [AmbientState["prefs"]["season"], string][] = [["none", "없음"], ["spring", "봄"], ["summer", "여름"], ["autumn", "가을"], ["winter", "겨울"], ["auto", "자동"]];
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
  <div class="group">
    <Ground {s} {set} />
    <div class="row"><span class="grow">종류</span><div class="seg" role="radiogroup" aria-label="종류">
      {#each SCENES as [scene, name] (scene)}
        <button type="button" role="radio" aria-checked={scene === s.prefs.scene} onclick={() => set({ scene })}>{name}</button>
      {/each}
    </div></div>
    <div class="row"><span class="grow">노래 이름</span><div class="seg" role="radiogroup" aria-label="노래 이름">{#each WORDS as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.words === id} onclick={() => set({ words: id })}>{name}</button>{/each}</div></div>
    {#if navigator.userAgent.includes("Windows")}
      <div class="row"><span class="grow">브라우저 음악 허용</span><Switch checked={s.prefs.browserMusic} label="브라우저 음악 허용" onchange={(browserMusic) => set({ browserMusic })} /></div>
    {/if}
    {#if !navigator.userAgent.includes("Mac") || s.prefs.words === "none"}<div class="row"><span class="grow">바탕화면에 리모컨 보기</span><Switch checked={s.prefs.remote !== false} label="바탕화면에 리모컨 보기" onchange={(remote) => set({ remote })} /></div>{/if}
    <div class="row"><span class="grow">재생 중에만 표시</span><Switch checked={s.prefs.onlyPlaying} label="재생 중에만 표시" onchange={(onlyPlaying) => set({ onlyPlaying })} /></div>
    <div class="row"><span class="grow">음악 소리에 맞춰 움직이기<span class="note" id="sound-why">{s.soundMissing ?? (s.prefs.sound && s.soundSilent ? "소리가 전달되지 않습니다. 시스템 설정 > 개인정보 보호 및 보안 > 화면 및 시스템 오디오 녹음에서 허용하세요." : "음악 앱의 소리 크기만 확인합니다. 녹음하거나 저장하지 않습니다.")}</span></span><Switch checked={s.prefs.sound} disabled={!!s.soundMissing} label="음악 소리에 맞춰 움직이기" describedby="sound-why" onchange={(sound) => set({ sound })} /></div>
    {#if s.prefs.scene !== "color"}<div class="row"><span class="grow">앨범 이미지 크기</span><div class="seg" role="radiogroup" aria-label="앨범 이미지 크기">{#each (s.prefs.scene === "cards" ? FRAMES : FRAMES.slice(0, 3)) as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.framing === id} onclick={() => set({ framing: id })}>{name}</button>{/each}</div></div>{/if}
    {#if s.prefs.scene === "pixels"}<div class="row"><span class="grow">앨범 픽셀</span><div class="seg" role="radiogroup" aria-label="앨범 픽셀">{#each DETAILS as [id, name] (id)}<button type="button" role="radio" aria-checked={s.prefs.detail === id} onclick={() => set({ detail: id })}>{name}</button>{/each}</div></div>{/if}
    {#if mac || s.prefs.scene === "glass"}
      <label class="row"><span class="grow">계절 효과</span><select class="btn" value={s.prefs.season} onchange={(e) => set({ season: e.currentTarget.value as AmbientState["prefs"]["season"] })}>{#each SEASONS as [id, name] (id)}<option value={id}>{name}</option>{/each}</select></label>
    {/if}
    <div class="row"><span class="grow">배경에 넣을 사진</span>
      <button class="btn" type="button" onclick={() => act(() => call("ambient.photo", { remove: false }))}>{s.prefs.hasPhoto ? "변경…" : "선택…"}</button>
      {#if s.prefs.hasPhoto}<button class="btn" type="button" onclick={() => act(() => call("ambient.photo", { remove: true }))}>제거</button>{/if}
    </div>
  </div>
{/if}

<style>
  .grow { flex: 1; }
  .headline { display: flex; align-items: center; gap: 10px; margin: 22px 0 10px; } .headline h2 { margin: 0; }
</style>
