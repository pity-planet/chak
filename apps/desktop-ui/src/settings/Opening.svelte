<script lang="ts">
  import type { SlidePrefs } from "../lib/api";
  let { p, set }: { p: SlidePrefs; set: (change: Pick<SlidePrefs, "edgeCalls">) => void } = $props();
  const HOW = [["push", "한 번 더 밀면"], ["touch", "닿으면 바로"], ["click", "클릭하면"]] as const;
</script>

<div class="row"><span class="grow">여는 방법<span class="why">{p.edgeCalls === "push" ? "가장자리에 닿으면 살짝 볼록해집니다. 그대로 한 번 더 밀면 열립니다." : p.edgeCalls === "touch" ? "지나가다 닿기만 해도 열립니다." : "가장자리를 클릭하면 열립니다."}</span></span><div class="seg" role="radiogroup" aria-label="여는 방법">{#each HOW as [id, name] (id)}<button type="button" role="radio" aria-checked={p.edgeCalls === id} onclick={() => set({ edgeCalls: id })}>{name}</button>{/each}</div></div>
