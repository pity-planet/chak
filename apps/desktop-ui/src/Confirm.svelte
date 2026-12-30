<script lang="ts">
  /** A question with exactly what would happen. Closing it means no. */
  import { onMount } from "svelte";
  import { call, subscribe } from "./lib/api";
  import Ground from "./look/Ground.svelte";
  let q = $state<{ id: number; title: string; lines: string[]; more: number; yes: string } | null>(null);
  let no = $state<HTMLButtonElement>();
  const load = async () => { q = await call("ask.get", {}).catch(() => null); };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "ask.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  // Return must never say yes to something nobody read.
  $effect(() => { if (q) no?.focus(); });
  const answer = (yes: boolean) => { if (q) void call("ask.answer", { id: q.id, yes }).catch(() => {}); };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); answer(false); } }} />
<Ground hue="steel" x={0.8} y={0.9} ry={0.9} />
<div class="ask" role="alertdialog" aria-labelledby="ask-title" aria-describedby="ask-what">
  {#if q}
    <h1 id="ask-title">{q.title}</h1>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <ul id="ask-what" tabindex="0">{#each q.lines as l, i (i)}<li>{l}</li>{/each}{#if q.more}<li>외 {q.more}개</li>{/if}</ul>
    <div><button bind:this={no} class="btn" type="button" onclick={() => answer(false)}>취소</button><button class="btn strong" type="button" onclick={() => answer(true)}>{q.yes}</button></div>
  {/if}
</div>

<style>
  .ask { height: 100%; border-radius: var(--corner); display: flex; flex-direction: column; gap: 12px; padding: 24px 24px 20px; }
  h1 { margin: 0; font-size: 21px; line-height: 1.3; } ul { flex: 1; min-height: 0; margin: 0; padding: 14px 18px; overflow: auto; border-radius: 18px; background: var(--entry); list-style: none; user-select: text; -webkit-user-select: text; } li { padding: 4px 0; font-size: 13px; overflow-wrap: anywhere; line-height: 1.45; }
  div div { display: flex; justify-content: flex-end; gap: 8px; } .btn { min-height: 36px; padding: 0 18px; }
</style>
