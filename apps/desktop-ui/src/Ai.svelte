<script lang="ts">
  /** Which helper may read text, if any, and what it may cost. */
  import { onMount } from "svelte";
  import { call, type AiStatus } from "./lib/api";
  import State from "./lib/State.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let s = $state<AiStatus | null>(null);
  let key = $state("");
  let model = $state("");
  onMount(() => { void act(async () => { s = await call("ai.status", {}); model = s.prefs.localModel; }); });
  const set = (change: Partial<AiStatus["prefs"]>) => act(async () => { if (s) try { s = await call("ai.configure", { ...$state.snapshot(s.prefs), ...change }); } finally { s = await call("ai.status", {}); } });
</script>

{#if s}
  <div class="group">
    <label class="row"><input type="radio" name="provider" checked={s.prefs.provider === "none"} onchange={() => set({ provider: "none" })} /><span class="grow">사용 안 함</span></label>
    <label class="row"><input type="radio" name="provider" checked={s.prefs.provider === "local"} disabled={!s.prefs.localModel} onchange={() => set({ provider: "local" })} /><span class="grow">이 컴퓨터의 AI<span class="note">무료이고, 글이 밖으로 나가지 않습니다.{s.prefs.localModel ? "" : " 아래에 모델 이름을 먼저 입력하세요."}</span></span></label>
    <div class="row"><span class="grow">모델 이름</span><input type="text" bind:value={model} placeholder="예: gemma3" aria-label="모델 이름" onchange={() => set({ localModel: model.trim(), provider: s?.prefs.provider === "local" && !model.trim() ? "none" : (s?.prefs.provider ?? "none") })} /></div>
    <label class="row"><input type="radio" name="provider" checked={s.prefs.provider === "claude"} disabled={!s.canReachClaude || !s.hasKey} onchange={() => set({ provider: "claude" })} /><span class="grow">Claude<span class="note">글을 인터넷으로 보내고, 사용한 만큼 요금이 나옵니다. 보낸 글은 최대 30일 보관됩니다.{!s.canReachClaude ? " 이 운영체제에서는 아직 사용할 수 없습니다." : s.hasKey ? "" : " 아래에 API 키를 먼저 입력하세요."}</span><span class="why">개인정보를 가린 뒤, 보낼 글을 먼저 보여 줍니다.</span></span></label>
    {#if s.canReachClaude}
      <div class="row"><span class="grow">API 키<span class="why">Claude Console에서 만들 수 있습니다. 이 컴퓨터의 키체인에만 저장합니다.</span></span>
        {#if s.hasKey}<State tone="good" text="저장됨" /><button class="btn" type="button" onclick={() => act(async () => { if (s?.prefs.provider === "claude") await call("ai.configure", { ...$state.snapshot(s.prefs), provider: "none" }); s = await call("ai.key", { key: null }); })}>삭제</button>
        {:else}<form onsubmit={(e) => { e.preventDefault(); const k = key; key = ""; void act(async () => { s = await call("ai.key", { key: k }); }); }}><input type="password" bind:value={key} autocomplete="off" placeholder="sk-ant-…" aria-label="API 키" /><button class="btn" type="submit" disabled={!key.trim()}>저장</button></form>{/if}</div>
      <div class="row"><span class="grow">모델{#each s.models.filter((m) => m.id === s?.prefs.model) as m (m.id)}<span class="note">100만 토큰당 입력 ${m.in}, 출력 ${m.out}</span>{/each}</span><select class="btn" value={s.prefs.model} aria-label="Claude 모델" onchange={(e) => set({ model: e.currentTarget.value })}>{#each s.models as m (m.id)}<option value={m.id}>{m.name}</option>{/each}</select></div>
    {/if}
    <div class="row"><span class="grow">하루 최대 횟수<span class="note">오늘 {s.usedToday}번 사용했습니다</span></span><input type="number" min="1" max="200" value={s.prefs.perDay} aria-label="하루 최대 횟수" onchange={(e) => set({ perDay: Number(e.currentTarget.value) })} /><span class="dim">번</span></div>
  </div>
{/if}

<style>
  .grow { flex: 1; }
  form { display: flex; gap: 6px; }
  input[type="number"] { width: 74px; }
</style>
