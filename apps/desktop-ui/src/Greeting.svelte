<script lang="ts">
  import { onMount } from "svelte";
  import { follow } from "./look/paint";
  import mark from "./brand/yhk-wild.svg";
  let logo = $state(false);
  onMount(() => {
    const stop = follow(["motion"]);
    const timer = setTimeout(() => logo = true, 1900);
    return () => { clearTimeout(timer); stop(); };
  });
</script>

<div>
  {#if logo}<img src={mark} alt="yhk.wild" />{:else}<h1>안녕하세요</h1>{/if}
</div>

<style>
  div { position: fixed; inset: 0; display: grid; place-items: center; pointer-events: none; }
  h1, img { margin: 0; filter: drop-shadow(0 2px 5px #0004); animation: fade 1.85s ease-in-out both; }
  h1 { font: 700 min(14vw, 80px) "Pretendard Variable", sans-serif; color: #252525; }
  img { width: min(56vw, 340px); height: auto; }
  @keyframes fade { 0%, 100% { opacity: 0; } 30%, 70% { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { h1, img { animation: none; } }
  :global(:root[data-motion="reduced"]) :is(h1, img) { animation: none; }
</style>
