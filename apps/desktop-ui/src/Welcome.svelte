<script lang="ts">
  import { onMount } from "svelte";
  import mark from "./brand/yhk-wild.svg";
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
    dialog.showModal();
    const end = setTimeout(close, 29500);
    return () => { clearTimeout(end); dialog.close(); };
  });
  $effect(() => {
    const current = step;
    if (current > 1) return;
    const timer = setTimeout(() => step = current + 1, current ? 8500 : 3800);
    return () => clearTimeout(timer);
  });
</script>

<dialog bind:this={dialog} aria-label="Chak 처음 안내" oncancel={close}>
  <div aria-live="polite" aria-atomic="true">
    {#if step === 0}
      <h1 aria-label="안녕하세요">
        <svg viewBox="0 0 355 78" aria-hidden="true">
          <path pathLength="1" d="M20 13 a13 13 0 1 0 .1 0 M47 6v39m0-21h13 M14 44v20h40
          M82 6v9q1 13 20 7 M82 6h18 M74 31h39m-20 0v11 M119 4v40 M99 45a12 11 0 1 0 .1 0
          M142 13h19m-28 9h37 M152 29a13 13 0 1 0 .1 0 M180 7v54m0-28h12
          M217 10q1 19-19 31m18-21 15 16 M224 25h15 M239 9v50 M251 5v56
          M294 9a17 15 0 1 0 .1 0 M284 42v15m21-15v15m-39 0h62"/>
        </svg>
      </h1>
      <div class="brand"><img src={mark} alt="yhk.wild" /> Chak</div>
    {:else if step === 1}
      <h1>가장자리를 밀어 보세요</h1><p>포인터를 화면 옆에 대고 한 번 더 밀어 보세요.</p>
    {:else if step === 2}
      <h1>아이폰을 연결할까요?</h1>
      <button class="btn strong" onclick={() => visit("iphone")}>연결</button>
    {:else if step === 3}
      <h1>다른 컴퓨터와 함께 쓸까요?</h1>
      <button class="btn strong" onclick={() => visit("share")}>기기 함께 쓰기</button>
    {:else if step === 4}
      <button class="btn strong" onclick={close}>바로 쓰기</button>
    {:else}
      <h1>둘러보기</h1>
      {#each unseen as [id, line]}
        <p><button class="btn" onclick={() => visit(id)}>{line}</button></p>
      {:else}<p>모두 써 보셨습니다.</p>{/each}
      <button class="btn" onclick={() => { dismiss(); close(); }}>그만 보기</button>
    {/if}
  </div>
  <footer>
    {#if step < 4}<button class="btn" onclick={() => step++}>{step < 2 ? "다음" : "나중에"}</button>{/if}
    <button class="btn" onclick={close}>{step === 5 ? "닫기" : "건너뛰기"}</button>
  </footer>
</dialog>

<style>
  dialog { background: transparent; color: inherit; border: none; text-align: center; max-height: 90vh; }
  dialog::backdrop { background: #8883; backdrop-filter: blur(38px); }
  svg { width: min(65vw, 420px); stroke: currentColor; stroke-linecap: round; stroke-width: 4; fill: none; }
  path { stroke-dasharray: 1; animation: ink 2.4s linear both; }
  .brand { font-size: 26px; animation: ink 0.5s 2.4s both; }
  img { width: 72px; }
  footer { margin-top: 24px; }
  @keyframes ink { from { stroke-dashoffset: 1; opacity: 0; } to { stroke-dashoffset: 0; opacity: 1; } }
  @media (prefers-reduced-motion: reduce) {
    path, .brand { animation: none; }
    img { display: none; }
  }
</style>
