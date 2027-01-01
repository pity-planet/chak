<script lang="ts">
  import { onMount } from "svelte";
  import { call, subscribe } from "../lib/api";
  import Toggle from "./Toggle.svelte";
  import type { Act } from "./index";

  let { act }: { act: Act } = $props();
  let automatic = $state<boolean | null>(null);
  let busy = $state(false);
  let message = $state("");
  let version = $state<string | null>(null);
  let notes = $state<string | null>(null);

  onMount(() => {
    const load = () => void call("settings.get", {}).then(s => automatic = s.autoUpdate !== "0", () => automatic = null);
    load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "update.progress" && typeof payload === "string") message = payload;
    }, load);
    return () => void stop.then(f => f());
  });

  async function run(install: boolean) {
    if (busy) return;
    busy = true;
    try {
      if (install) {
        message = "업데이트를 준비하고 있습니다.";
        await call("update.install", {});
      } else {
        message = "새 버전을 확인하고 있습니다.";
        version = notes = null;
        const result = await call("update.check", {});
        version = result.version;
        notes = result.notes;
        message = version ? `새 버전 ${version}` : "최신 버전입니다.";
      }
    } catch (error) {
      message = error instanceof Error ? error.message : "업데이트를 진행하지 못했습니다.";
    } finally {
      busy = false;
    }
  }
</script>

<Toggle name="하루에 한 번 자동으로 확인" note="GitHub에서 새 버전을 확인하고 알려 줍니다." checked={automatic === true} disabled={automatic === null}
  onchange={(on) => act(async () => { automatic = (await call("settings.set", { key: "autoUpdate", value: on ? "1" : "0" })).autoUpdate === "1"; })} />
<div class="row">
  <span class="grow" role="status">{message}</span>
  <button class="btn" type="button" disabled={busy} onclick={() => run(false)}>업데이트 확인</button>
</div>
{#if version}
  {#if notes}<div class="row"><span class="grow notes">{notes}</span></div>{/if}
  <div class="row">
    <span class="grow">설치하면 Chak이 다시 열립니다. 에어드롭은 원래 Wi-Fi로 돌아갑니다.</span>
    <button class="btn" type="button" disabled={busy} onclick={() => run(true)}>업데이트</button>
  </div>
{/if}

<style>
  .notes { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 14rem; overflow: auto; }
</style>
