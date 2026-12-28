<script lang="ts">
  /** How the search looks, whether it takes what is selected, and the links it knows. */
  import { onMount } from "svelte";
  import { call, type FindStatus, type Link } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import { slidePrefs } from "./prefs.svelte";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  const prefs = slidePrefs(() => act);
  const LOOKS = [["list", "목록"], ["ring", "원형"], ["grid", "모든 앱"], ["files", "파일"]] as const;
  /** The search reads it anew each time it opens. */
  let look = $state(localStorage.getItem("palette.look") ?? "list");
  let links = $state<Link[]>([]);
  let files = $state<FindStatus | null>(null);
  onMount(() => void call("find.status", {}).then((f) => (files = f), () => {}));
  const set = (c: { on?: boolean; scope?: FindStatus["scope"]; without?: string }) => act(async () => { files = await call("find.set", c); });
  let label = $state(""), url = $state("");
  onMount(() => void call("links.list", {}).then((l) => (links = l), () => {}));
</script>

<div class="group">
  <div class="row"><span class="grow">보기 방식</span><div class="seg" role="radiogroup" aria-label="보기 방식">{#each LOOKS as [id, name] (id)}<button type="button" role="radio" aria-checked={look === id} onclick={() => { look = id; localStorage.setItem("palette.look", id); }}>{name}</button>{/each}</div></div>
  {#if prefs.now}<Toggle of="pick" name="선택한 텍스트·파일 사용" why="선택한 내용은 저장하거나 보내지 않습니다." checked={prefs.now.readSelection} onchange={(readSelection) => prefs.set({ readSelection })} />{/if}
</div>
{#if files}
  <h2>파일 찾기</h2>
  <div class="group">
    <Toggle name="파일 찾기" note="이름만 이 컴퓨터에 저장합니다. 검색할 때만 확인하고 평소에는 쉽니다." checked={files.on} onchange={(on) => set({ on })} />
    {#if files.on}
      <div class="row"><span class="grow">찾을 범위<span class="note">{files.scope === "mine" ? "숨김 파일과 앱 내부 파일은 뺍니다" : "숨김 파일과 시스템 파일도 찾습니다"}</span></span><div class="seg" role="radiogroup" aria-label="찾을 범위"><button type="button" role="radio" aria-checked={files.scope === "mine"} onclick={() => set({ scope: "mine" })}>내 파일</button><button type="button" role="radio" aria-checked={files.scope === "all"} onclick={() => set({ scope: "all" })}>모든 파일</button></div></div>
      <div class="row"><span class="grow">함께 찾을 폴더<span class="note">외장 디스크나 클라우드 폴더를 더할 수 있습니다</span></span><button class="btn" type="button" onclick={() => act(async () => { files = await call("find.folder", {}); })}>추가…</button></div>
      {#each files.more as dir (dir)}<div class="row"><span class="grow cut">{dir}</span><button class="x" type="button" aria-label={`${dir} 빼기`} title="빼기" onclick={() => set({ without: dir })}><Pix name="close" size={11} /></button></div>{/each}
    {/if}
  </div>
{/if}
<h2>바로가기</h2>
<div class="group">
  {#each links as l (l.id)}
    <div class="row"><span class="grow">{l.label}<span class="note">{l.path ?? l.url}</span></span><button class="x" type="button" aria-label={`${l.label} 삭제`} title="삭제" onclick={() => act(async () => { links = await call("links.remove", { id: l.id }); })}><Pix name="close" size={11} /></button></div>
  {/each}
  <form class="row" onsubmit={(e) => { e.preventDefault(); void act(async () => { links = await call("links.add", { label, url }); label = url = ""; }); }}>
    <input bind:value={label} type="text" maxlength="60" placeholder="이름" aria-label="바로가기 이름" />
    <input class="grow" bind:value={url} type="text" maxlength="2000" placeholder="주소" aria-label="바로가기 주소" />
    <button class="btn" type="submit" disabled={!label.trim() || !url.trim()}>추가</button>
  </form>
  <div class="row"><span class="grow"></span><button class="btn" type="button" onclick={() => act(async () => { links = await call("links.add_file", { folder: false }); })}>파일 추가</button><button class="btn" type="button" onclick={() => act(async () => { links = await call("links.add_file", { folder: true }); })}>폴더 추가</button></div>
</div>

<style> .cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .note { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } form input:first-child { width: 150px; } </style>
