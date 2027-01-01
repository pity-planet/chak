<script lang="ts">
  import { onMount } from "svelte";
  import { call } from "./lib/api";
  import Pix from "./look/Pix.svelte";
  import type { PageId } from "./settings/index";
  let { step = $bindable(), go, unseen, dismiss }: {
    step: number;
    go: (page: PageId) => void;
    unseen: readonly (readonly [PageId, string])[];
    dismiss: () => void;
  } = $props();
  let dialog: HTMLDialogElement;
  const close = () => step = -1;
  function visit(page: PageId) { close(); go(page); }
  onMount(() => {
    dialog.show();
    return () => dialog.close();
  });
  let pending = Promise.resolve();
  function greeting(show: boolean) {
    pending = pending.then(() => call("tour.greeting", { show })).then(() => {}, () => {});
  }
  $effect(() => {
    const current = step;
    if (current < 0 || current > 1) return;
    if (current === 0) greeting(true);
    const timer = setTimeout(() => step = current + 1, current ? 8500 : 3800);
    return () => {
      clearTimeout(timer);
      if (current === 0) greeting(false);
    };
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); close(); } }} />
<dialog class={{ intro: step === 0 }} bind:this={dialog} aria-label="Chak 처음 안내" oncancel={close}>
  <div aria-live="polite" aria-atomic="true">
    {#if step === 1}
      <h1>가장자리를 밀어 보세요</h1><p>포인터를 화면 옆에 대고 한 번 더 밀어 보세요.</p>
    {:else if step === 2}
      <h1>아이폰을 연결할까요?</h1>
      <button class="btn strong" onclick={() => visit("iphone")}>연결</button>
    {:else if step === 3}
      <h1>다른 컴퓨터와 함께 쓸까요?</h1>
      <button class="btn strong" onclick={() => visit("share")}>기기 함께 쓰기</button>
    {:else if step === 4}
      <h1>준비됐습니다</h1>
    {:else if step === 5}
      <h1>둘러보기</h1>
      {#each unseen as [id, line]}
        <p><button class="btn" onclick={() => visit(id)}>{#if id === "windows"}<Pix name="beside" size={13} /> {/if}{line}</button></p>
      {:else}<p>모두 써 보셨습니다.</p>{/each}
      <button class="btn" onclick={() => { dismiss(); close(); }}>그만 보기</button>
    {/if}
  </div>
  <footer>
    {#if step < 4}<button class="btn" onclick={() => step++}>{step < 2 ? "다음" : "나중에"}</button>{/if}
    <button class="btn" onclick={close}>{step === 5 ? "닫기" : step === 4 ? "바로 쓰기" : "건너뛰기"}</button>
  </footer>
</dialog>

<style>
  dialog { position: fixed; inset: auto 16px 16px auto; margin: 0; z-index: 10; background: var(--shell); color: inherit; border: none; border-radius: 18px; padding: 20px; box-shadow: 0 6px 26px #0002; max-width: min(360px, 90vw); max-height: 85vh; }
  dialog.intro { background: transparent; padding: 0; box-shadow: none; }
  h1 { font-size: 19px; }
  footer { display: flex; justify-content: end; gap: 8px; margin-top: 16px; }
</style>
