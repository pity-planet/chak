<script lang="ts">
  /** A trackpad that shows a gesture instead of describing it: where the fingers come from and where they go. */
  import Mini from "./Mini.svelte";
  let { of: g }: { of: "outside" | "down" | "sides" } = $props();
</script>

<span class={["pad", g]} aria-hidden="true">
  <svg viewBox="0 0 74 48">
    <rect x="12" y="4" width="50" height="40" rx="6" />
    <g>{#if g === "outside"}<circle cx="69" cy="19" r="3.6" /><circle cx="69" cy="29" r="3.6" />{:else if g === "sides"}<circle cx="58" cy="34" r="3.6" />{:else}<circle cx="27" cy="13" r="3.6" /><circle cx="37" cy="10.5" r="3.6" /><circle cx="47" cy="13" r="3.6" />{/if}</g>
  </svg>
  <b>→</b>
  {#if g === "outside"}<Mini of="right" size={56} />{:else if g === "sides"}<svg class="to" viewBox="0 0 46 30"><rect class="screen" x="1" y="1" width="44" height="28" rx="5" /><rect class="card" x="40" y="7" width="3" height="16" rx="1.5" /><rect class="card" x="3" y="13" width="3" height="10" rx="1.5" /></svg>{:else}<svg class="to" viewBox="0 0 46 30"><rect class="screen" x="1" y="1" width="44" height="28" rx="5" /><rect class="card" x="28" y="4" width="14" height="6" rx="2" /><rect class="card" x="28" y="12" width="14" height="6" rx="2" /><rect class="card" x="28" y="20" width="14" height="5" rx="2" /></svg>{/if}
</span>

<style>
  .pad { display: flex; align-items: center; justify-content: center; gap: 14px; height: 74px; border-radius: 16px; background: color-mix(in srgb, var(--text), transparent 93%); } b { font-weight: 400; opacity: 0.5; }
  svg { width: 86px; height: 56px; overflow: visible; } rect { fill: #ffffff14; stroke: var(--text); stroke-width: 1.4; } .to { width: 56px; height: 37px; } .card { fill: var(--l5, #9bd); stroke: none; } .screen { opacity: 0.85; }
  circle { fill: var(--l5, #9bd); } g { animation: in 2.6s cubic-bezier(0.3, 0, 0.2, 1) infinite; } .down g { animation-name: down; } .sides g { animation-name: up; }
  @keyframes in { 0%, 12% { transform: none; opacity: 0; } 22% { opacity: 1; } 62% { transform: translateX(-34px); opacity: 1; } 78%, 100% { transform: translateX(-34px); opacity: 0; } }
  @keyframes up { 0%, 12% { transform: none; opacity: 0; } 22% { opacity: 1; } 62% { transform: translateY(-20px); opacity: 1; } 78%, 100% { transform: translateY(-20px); opacity: 0; } }
  @keyframes down { 0%, 12% { transform: none; opacity: 0; } 22% { opacity: 1; } 62% { transform: translateY(22px); opacity: 1; } 78%, 100% { transform: translateY(22px); opacity: 0; } }
  :global(:root[data-motion="reduced"]) g { animation: none; } @media (prefers-reduced-motion: reduce) { g { animation: none; } }
</style>
