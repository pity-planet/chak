<script lang="ts">
  /** What belongs to a function that can be switched off. While it is off its switch stands right here, and nothing is asked for in vain. */
  import { onMount, type Snippet } from "svelte";
  import { call, subscribe } from "../lib/api";
  import Blank from "../look/Blank.svelte";
  import type { Name } from "../look/light";
  import type { Pic } from "../look/Pix.svelte";
  let { id, pic, name, hue = "ink", act, foot, children }: { id: "focus" | "games"; pic: Pic; name: string; hue?: Name; act: (work: () => Promise<string | void>) => Promise<void>; /** Stands below the switch. */ foot?: Snippet; children: Snippet } = $props();
  /** Null until it is known. */
  let on = $state<boolean | null>(null);
  const load = async () => { on = (await call("modules.list", {})).find((m) => m.id === id)?.enabled ?? false; };
  onMount(() => {
    void act(load);
    const stop = subscribe(({ type, payload }) => { if (type === "modules.changed") { const m = payload as { id: string; enabled: boolean }; if (m.id === id) on = m.enabled; } }, () => void load().catch(() => {}));
    return () => void stop.then((f) => f());
  });
</script>

{#if on}{@render children()}
{:else if on === false}
  <div class="off"><Blank {pic} {name} {hue} label="켜기" onclick={() => act(async () => { on = (await call("modules.set", { id, enabled: true })).enabled; })} /></div>
  {@render foot?.()}
{/if}

<style> .off { flex: 1; min-height: 0; padding: 4px 12px 14px; } </style>
