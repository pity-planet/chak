<script lang="ts">
  import { onMount } from "svelte";
  import { call } from "../lib/api";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  let rule = $state<boolean | null>(null);
  onMount(() => void act(async () => { rule = (await call("games.rule", {})).breakOnly; }));
</script>

{#if rule !== null}
  <div class="group"><Toggle name="쉬는 시간에만 게임하기" checked={rule} onchange={(breakOnly) => act(async () => { rule = (await call("games.set", { breakOnly })).breakOnly; })} /></div>
{/if}
