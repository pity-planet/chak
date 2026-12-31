<script lang="ts">
  import type { SlidePrefs } from "../lib/api";
  let { p, set }: { p: SlidePrefs; set: (change: Partial<Pick<SlidePrefs, "edgeCalls" | "pushEffort">>) => void } = $props();
  const HOW = [["push", "한 번 더 밀면"], ["touch", "닿으면 바로"], ["click", "클릭하면"]] as const;
</script>

<div class="row"><span class="grow">여는 방법</span><div class="seg" role="radiogroup" aria-label="여는 방법">{#each HOW as [id, name] (id)}<button type="button" role="radio" aria-checked={p.edgeCalls === id} onclick={() => set({ edgeCalls: id })}>{name}</button>{/each}</div></div>

{#if p.edgeCalls === "push" && navigator.userAgent.includes("Windows")}
  <div class="row">
    <span class="grow">미는 감도</span>
    <label class="effort">가볍게
      <input type="range" min="1" max="5" step="1" list="effort-levels" value={p.pushEffort ?? 3} aria-label="미는 감도"
        oninput={(e) => set({pushEffort:e.currentTarget.valueAsNumber})}/>
      세게
    </label>
    <datalist id="effort-levels">{#each [1,2,3,4,5] as value (value)}<option {value}></option>{/each}</datalist>
  </div>
{/if}
<style>
  .effort { display:flex; align-items:center; gap:12px; font:500 12px Pretendard,sans-serif; color:var(--dim) }
  .effort input { width:148px; cursor:pointer; accent-color:var(--accent); background:radial-gradient(circle,currentColor 1.4px,transparent 2px) center bottom / 20% 5px repeat-x }
</style>
