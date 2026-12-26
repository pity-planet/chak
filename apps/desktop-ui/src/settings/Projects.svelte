<script lang="ts">
  /** Projects as a whole; what belongs to one of them is changed in the panel. */
  import { onMount } from "svelte";
  import { call } from "../lib/api";
  import type { Act } from "./index";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  let on = $state<boolean | null>(null);
  onMount(() => void act(async () => { on = (await call("projects.follow", { on: null })).on; }));
</script>

{#if on !== null}
  <div class="group"><Toggle name="창 자동 배치" note="프로젝트의 앱을 쓰면 창을 저장한 위치로 옮깁니다" checked={on} onchange={(next) => act(async () => { on = (await call("projects.follow", { on: next })).on; })} /></div>
{/if}
