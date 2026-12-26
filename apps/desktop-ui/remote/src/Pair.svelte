<script lang="ts">
  /** First meeting with a computer. */
  import { light } from "../../src/look/light.svelte";
  import { onMount } from "svelte";
  import { hasCamera, onCode, phone, scan, why, type PhoneState } from "./link";

  let { onpaired, oncancel }: { onpaired: (s: PhoneState) => void; oncancel: (() => void) | null } = $props();
  let digits = $state("");
  let text = $state("");
  let problem = $state("");
  let busy = $state(false);
  onMount(() => {
    const stop = onCode((d) => (digits = d));
    return () => void stop.then((f) => f());
  });
  const name = /iPhone/.test(navigator.userAgent) ? "iPhone" : /iPad/.test(navigator.userAgent) ? "iPad" : /Android/.test(navigator.userAgent) ? "Android 휴대폰" : "시험용 창";

  async function pair(code: () => Promise<string>) {
    problem = digits = "";
    busy = true;
    try {
      onpaired(await phone.pair(await code(), name));
    } catch (e) {
      problem = why(e);
    }
    busy = false;
    digits = "";
  }
</script>

<main><section {@attach light({ hue: "sky", root: ["bottom"], y: 0.93 })}>
  {#if digits}
    <p>컴퓨터에 같은 숫자가 보이면 컴퓨터에서 <b>연결</b>을 누르세요.</p>
    <strong aria-live="polite">{digits.slice(0, 3)} {digits.slice(3)}</strong>
    <p class="dim">컴퓨터에서 승인을 기다리고 있습니다</p>
  {:else}
    <h1>컴퓨터 연결</h1>
    <p class="dim">컴퓨터의 Operating Layer 설정에서 ‘휴대폰 리모컨’ > ‘QR 코드 보기’를 누르세요</p>
    {#if busy}<p role="status">연결 확인 중…</p>{/if}
    {#if hasCamera}<button class="btn strong" type="button" disabled={busy} onclick={() => pair(scan)}>QR 코드 찍기</button>{/if}
    <details open={!hasCamera}>
      <summary>코드 붙여넣기</summary>
      <textarea bind:value={text} aria-label="연결 코드" autocapitalize="off" autocomplete="off" spellcheck="false"></textarea>
      <button class="btn" type="button" disabled={busy || !text.trim()} onclick={() => pair(async () => text)}>연결</button>
    </details>
  {/if}
  {#if problem}<p class="bad" role="alert">{problem}</p>{/if}
  {#if oncancel && !busy}<button class="btn plain" type="button" onclick={oncancel}>돌아가기</button>{/if}
</section></main>

<style>
  main { height: 100%; overflow: auto; display: flex; flex-direction: column; padding-top: max(20px, env(safe-area-inset-top)); }
  section { flex: none; margin-top: auto; display: grid; gap: 16px; padding: 32px max(20px, env(safe-area-inset-right)) calc(24px + env(safe-area-inset-bottom)) max(20px, env(safe-area-inset-left)); border-radius: 20px 20px 0 0; }
  h1 { margin: 0; font-size: 1.75rem; }
  strong { font-size: min(3.5rem, 13vw); font-weight: 300; font-variant-numeric: tabular-nums; }
  .plain { border: 0; background: none; }
  details { display: grid; }
  details[open] { padding-bottom: 4px; }
  summary { min-height: 44px; color: var(--dim); }
  details .btn { width: 100%; margin-top: 8px; }
  .bad { color: var(--bad); }
</style>
