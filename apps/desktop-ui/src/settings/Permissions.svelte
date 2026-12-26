<script lang="ts">
  import { onMount } from "svelte";
  import { call, subscribe, type Capability } from "../lib/api";
  import State from "../lib/State.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  let caps = $state<Capability[]>([]);
  const TONE = { available: "good", needs_permission: "wait", unsupported: "off", disconnected: "off", busy: "wait" } as const;
  const TEXT = { available: "허용됨", needs_permission: "권한 필요", unsupported: "지원 안 됨", disconnected: "연결 안 됨", busy: "사용 중" } as const;
  onMount(() => {
    const load = () => void call("capabilities.snapshot", {}).then((c) => (caps = c), () => {});
    load();
    // The person comes back from the settings of the system.
    window.addEventListener("focus", load);
    const stop = subscribe(({ type }) => { if (type === "access.changed") load(); }, load);
    return () => { window.removeEventListener("focus", load); void stop.then((f) => f()); };
  });
</script>

<div class="group">
  {#each caps as c (c.id)}
    <div class="row"><span class="grow">{c.label}{#if c.reason}<span class="why">{c.reason}</span>{/if}</span>
      {#if c.state === "available"}<span class="yes" role="img" aria-label="허용됨"><Pix name="ok" size={13} /></span>
      {:else if c.canOpenSettings}<button class="btn strong" type="button" aria-label={`${c.label} 허용하기`} onclick={() => act(() => call("permissions.open", { id: c.id }))}>허용</button>
      {:else}<State tone={TONE[c.state]} text={TEXT[c.state]} />{/if}</div>
  {/each}
</div>

<style> .yes { color: var(--good); } </style>
