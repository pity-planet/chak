<script lang="ts">
  /** How the search looks, whether it takes what is selected, and the links it knows. */
  import { onMount } from "svelte";
  import { call, type Link } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import { slidePrefs } from "./prefs.svelte";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  const prefs = slidePrefs(() => act);
  const LOOKS = [["list", "목록"], ["ring", "원형"], ["grid", "모든 앱"]] as const;
  /** The search reads it anew each time it opens. */
  let look = $state(localStorage.getItem("palette.look") ?? "list");
  let links = $state<Link[]>([]);
  let label = $state(""), url = $state("");
  onMount(() => void call("links.list", {}).then((l) => (links = l), () => {}));
</script>

<div class="group">
  <div class="row"><span class="grow">보기 방식</span><div class="seg" role="radiogroup" aria-label="보기 방식">{#each LOOKS as [id, name] (id)}<button type="button" role="radio" aria-checked={look === id} onclick={() => { look = id; localStorage.setItem("palette.look", id); }}>{name}</button>{/each}</div></div>
  {#if prefs.now}<Toggle of="pick" name="선택한 텍스트·파일 사용" why="선택한 내용은 저장하거나 보내지 않습니다." checked={prefs.now.readSelection} onchange={(readSelection) => prefs.set({ readSelection })} />{/if}
</div>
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

<style> .note { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } form input:first-child { width: 150px; } </style>
