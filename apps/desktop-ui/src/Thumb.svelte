<script lang="ts">
  /** Preview of one item, made only when it comes into view. */
  import { call, type AtlasItem } from "./lib/api";
  let { item, side }: { item: AtlasItem; side: number } = $props();
  let box = $state<HTMLElement>();
  let image = $state("");
  let wave = $state<number[]>([]);
  const SIGN = { image: "사진", video: "영상", audio: "오디오", pdf: "PDF", text: "텍스트", link: "링크", other: "파일" } as const;
  $effect(() => {
    const { id, kind, state } = item;
    if (!box || kind === "link" || kind === "other" || state === "missing") return;
    const eye = new IntersectionObserver(([e]) => {
      if (!e?.isIntersecting) return;
      eye.disconnect();
      // No picture is no fault: the sign of its kind stays.
      call("atlas.thumb", { id, side }).then((t) => { image = t?.image ?? ""; wave = t?.wave ?? []; }, () => {});
    }, { rootMargin: "200px" });
    eye.observe(box);
    return () => eye.disconnect();
  });
</script>

<span class="box" bind:this={box}>
  {#if image}<img src={image} alt="" />
  {:else if wave.length}<svg viewBox={`0 0 ${wave.length} 40`} preserveAspectRatio="none" aria-hidden="true">{#each wave as h, i (i)}<rect x={i} y={20 - h * 19} width="0.7" height={Math.max(0.6, h * 38)} />{/each}</svg>
  {:else}<i>{SIGN[item.kind]}</i>{/if}
</span>

<style>
  .box { display: grid; place-items: center; width: 100%; aspect-ratio: 4 / 3; overflow: hidden; border-radius: 10px; background: var(--side); }
  img { width: 100%; height: 100%; object-fit: cover; }
  svg { width: 88%; height: 60%; fill: var(--lit); }
  i { color: var(--dim); font-size: 12px; font-style: normal; }
</style>
