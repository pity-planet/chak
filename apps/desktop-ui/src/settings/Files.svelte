<script lang="ts">
  /** The tools for files: their order, and those the user made. */
  import { onMount } from "svelte";
  import { call, type FilePreset, type FileTool } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  const NAMES: Record<FileTool, string> = { image: "이미지", compress: "압축", upscale: "확대", edit: "편집", pdf: "PDF", media: "영상", trim: "자르기", text: "받아쓰기", zip: "ZIP", document: "문서" };
  let order = $state<FileTool[]>([]);
  let presets = $state<FilePreset[]>([]);
  onMount(() => void act(async () => { const p = await call("files.preferences", {}); order = p.order; presets = p.presets; }));
  const move = (i: number, by: number) => act(async () => { const l = [...order]; l.splice(i + by, 0, ...l.splice(i, 1)); order = await call("files.order", { tools: l }); });
</script>

<h2>도구 순서</h2>
<div class="group">
  {#each order as t, i (t)}
    <div class="row"><span class="grow">{NAMES[t]}</span><button class="x" type="button" aria-label={`${NAMES[t]} 위로`} title="위로" disabled={i === 0} onclick={() => move(i, -1)}><Pix name="up" size={11} /></button><button class="x" type="button" aria-label={`${NAMES[t]} 아래로`} title="아래로" disabled={i === order.length - 1} onclick={() => move(i, 1)}><Pix name="down" size={11} /></button></div>
  {/each}
</div>
<h2>내 도구</h2>
<div class="group">
  {#each presets as p, i (p.label)}
    <div class="row"><span class="grow">{p.label}</span><button class="x" type="button" aria-label={`${p.label} 삭제`} title="삭제" onclick={() => act(async () => { presets = await call("files.presets", { presets: presets.filter((_, n) => n !== i) }); })}><Pix name="close" size={11} /></button></div>
  {:else}<div class="row"><span class="grow dim">파일을 변환할 때 설정을 저장하면 여기에 나타납니다</span></div>{/each}
</div>
