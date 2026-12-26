<script lang="ts">
  /** AI usage and what coding agents tell while they work. */
  import { onMount } from "svelte";
  import { call, subscribe, type AgentState } from "../lib/api";
  import Spend from "../Spend.svelte";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  let agents = $state<AgentState | null>(null);
  let out = $state<string | null>(null);
  onMount(() => {
    const load = () => void call("agent.status", {}).then((a) => (agents = a), () => {});
    load();
    void call("pip.get", {}).then((p) => (out = p.card), () => {});
    const stop = subscribe(({ type, payload }) => { if (type === "spend.changed") load(); else if (type === "pip.changed") out = (payload as { card: string | null }).card; }, load);
    return () => void stop.then((f) => f());
  });
</script>

<Spend {act} full />
{#if agents}
  <h2>작업 알림</h2>
  <div class="group">
    <div class="row"><span class="grow">Claude Code 연결<span class="why">Claude Code의 설정 파일에 알림과 사용량 설정을 추가합니다.</span></span><button class="btn" type="button" aria-label={agents.connected ? "Claude Code 연결 해제" : "Claude Code 연결"} onclick={() => act(async () => { agents = await call("agent.connect", { connected: !agents?.connected }); })}>{agents.connected ? "연결 해제" : "연결"}</button></div>
    <Toggle name="답을 기다리면 알림 받기" checked={agents.notify} onchange={(on) => act(async () => { agents = await call("agent.notify", { on }); })} />
    <Toggle name="폴더와 도구 이름 표시" why="이름만 표시하고, 지시한 내용과 결과는 읽지 않습니다." checked={agents.detail} onchange={(on) => act(async () => { agents = await call("agent.detail", { on }); })} />
    <Toggle name="화면에 카드로 띄우기" checked={out === "agent"} onchange={(on) => act(async () => { out = (await call("pip.set", { card: on ? "agent" : "" })).card; })} />
  </div>
{/if}
