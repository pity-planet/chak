<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type PagerPage } from "../lib/api";
  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let pages = $state<PagerPage[]>([]);
  let at = $state(0);
  const p = $derived(pages[Math.min(at, pages.length - 1)]);
  onMount(() => {
    const load = async () => { try { pages = await call("pager.list", {}); } catch { /* What is shown stays. */ } };
    void load();
    const stop = subscribe(({ type, payload }) => { if (type === "pager.changed") { pages = payload as PagerPage[]; at = 0; } }, () => void load());
    return () => void stop.then((f) => f());
  });
</script>

{#if p}
  <p><b>{p.text}</b></p>
  <div class="line"><small class="grow">{p.source} · {new Date(p.at).toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" })} {pages.length > 1 ? ` · ${Math.min(at, pages.length - 1) + 1}/${pages.length}` : ""}</small>
    {#if pages.length > 1}<button class="x" type="button" aria-label="이전 알림" disabled={at >= pages.length - 1} onclick={() => at++}><Pix name="left" size={10} /></button><button class="x" type="button" aria-label="다음 알림" disabled={at === 0} onclick={() => at--}><Pix name="right" size={10} /></button>{/if}</div>
  <div class="line"><button class="btn" type="button" onclick={() => act(async () => { await call("pager.open", { id: p.id }); })}>열기</button><button class="btn" type="button" onclick={() => act(async () => { pages = await call("pager.dismiss", { id: p.id }); at = Math.max(0, at - 1); })}>삭제</button></div>
{:else}<p class="dim">새 알림이 없습니다</p>{/if}

<style> .grow { flex: 1; } </style>
