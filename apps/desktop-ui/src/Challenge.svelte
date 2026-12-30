<script lang="ts">
  /** Asked before an app the user wanted to be slowed down for. */
  import { onMount } from "svelte";
  import { call, subscribe } from "./lib/api";
  import Dots from "./look/Dots.svelte";
  import Ground from "./look/Ground.svelte";
  import { today, tomorrow } from "./today/items";
  let held = $state<{ appId: string; name: string; code: string } | null>(null);
  let typed = $state("");
  let problem = $state("");
  let input = $state<HTMLInputElement>();
  const load = async () => { held = (await call("focus.today", { today: today(), tomorrow: tomorrow() })).held; typed = problem = ""; input?.focus(); };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "focus.held") void load(); }, () => {});
    return () => void stop.then((f) => f());
  });
  async function answer(a: { choice: "code"; code: string } | { choice: "anyway" } | { choice: "leave" }) {
    try { await call("guard.answer", a); } catch (e) { problem = e instanceof Error ? e.message : "처리하지 못했습니다."; typed = ""; }
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); void answer({ choice: "leave" }); } }} />
<Ground hue="clay" y={0.2} ry={0.9} />
<div class="ask" role="dialog" aria-labelledby="ask-title" aria-describedby="ask-what">
  {#if held}
    <h1 id="ask-title">{held.name}, 지금 열까요?</h1>
    <p class="dim" id="ask-what">아래 숫자를 입력하면 열립니다</p>
    <Dots text={held.code} size={76} label={`숫자 ${[...held.code].join(" ")}`} />
    <form onsubmit={(e) => { e.preventDefault(); void answer({ choice: "code", code: typed }); }}>
      <input bind:this={input} bind:value={typed} type="text" inputmode="numeric" maxlength="4" aria-label="숫자 입력" autocomplete="off" />
      <button class="btn" type="submit" disabled={typed.length !== 4}>열기</button>
    </form>
    <p role="alert" class="bad">{problem}</p>
    <div><button class="btn" type="button" onclick={() => answer({ choice: "leave" })}>열지 않기</button><button class="btn plain" type="button" onclick={() => answer({ choice: "anyway" })}>바로 열기</button></div>
  {/if}
</div>

<style>
  .ask { height: 100%; border-radius: var(--corner); display: grid; place-content: center; justify-items: center; gap: 12px; text-align: center; }
  h1 { margin: 0; font-size: 21px; }
  form, .ask div { display: flex; gap: 8px; }
  input { width: 130px; height: 40px; border: 0; border-radius: var(--corner); background: var(--surface); font-size: 20px; letter-spacing: 0.2em; text-align: center; user-select: text; -webkit-user-select: text; }
  form .btn { min-height: 40px; }
  .plain { border-color: transparent; background: none; color: var(--dim); }
  .bad { min-height: 20px; color: var(--bad); }
</style>
