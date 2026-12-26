<script lang="ts">
  /** A page of a PDF to draw on: every box that is drawn is gone from the copy. */
  import Pix from "./look/Pix.svelte";
  import { call } from "./lib/api";

  let { id, areas = $bindable(), digest = $bindable(), act }: { id: number; areas: number[][]; digest: string; act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let page = $state(1);
  let count = $state(0);
  let canvas = $state<HTMLCanvasElement>();
  let from = $state<[number, number] | null>(null);
  let to = $state<[number, number]>([0, 0]);
  let typed = $state([10, 10, 60, 12]);
  const EDGES = ["왼쪽", "위", "오른쪽", "아래"];

  async function draw(paper: number, number: number) {
    const d = await call("bureau.page", { id: paper, page: number });
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || paper !== id || number !== page) return;
    // Another file, or the same one changed since: boxes drawn on the old one mean nothing.
    if (digest !== d.digest) areas = [];
    digest = d.digest;
    count = d.count;
    canvas.width = d.width;
    canvas.height = d.height;
    const image = ctx.createImageData(d.width, d.height);
    d.pixels.forEach((v, i) => image.data.set([v, v, v, 255], i * 4));
    ctx.putImageData(image, 0, 0);
  }
  $effect(() => { const [paper, number] = [id, page]; void act(() => draw(paper, number)); });

  const at = (e: PointerEvent): [number, number] => {
    const b = (e.currentTarget as Element).getBoundingClientRect();
    const part = (v: number) => Math.min(1000, Math.max(0, v * 1000));
    return [part((e.clientX - b.left) / b.width), part((e.clientY - b.top) / b.height)];
  };
  /** Whole thousandths of the page, rounded outwards so that nothing at the edge stays. */
  const box = (a: [number, number], b: [number, number]) => [Math.floor(Math.min(a[0], b[0])), Math.floor(Math.min(a[1], b[1])), Math.ceil(Math.max(a[0], b[0])), Math.ceil(Math.max(a[1], b[1]))];
  function up() {
    if (!from) return;
    const [l = 0, t = 0, r = 0, b = 0] = box(from, to);
    // A plain click is no box.
    if (Math.abs(from[0] - to[0]) > 6 && Math.abs(from[1] - to[1]) > 4) areas = [...areas, [page, l, t, r, b]];
    from = null;
  }
  const here = $derived(areas.map((a, i) => ({ a, i })).filter(({ a }) => a[0] === page));
  const place = (b: number[]) => `left:${(b[0] ?? 0) / 10}%;top:${(b[1] ?? 0) / 10}%;width:${((b[2] ?? 0) - (b[0] ?? 0)) / 10}%;height:${((b[3] ?? 0) - (b[1] ?? 0)) / 10}%`;
  const fits = $derived(typed.every((n) => Number.isFinite(n) && n >= 0 && n <= 100) && (typed[0] ?? 0) < (typed[2] ?? 0) && (typed[1] ?? 0) < (typed[3] ?? 0));
</script>

<div class="line"><button class="btn" type="button" aria-label="이전 쪽" disabled={page <= 1} onclick={() => (page -= 1)}><Pix name="left" size={10} /></button><span>{page} / {count || "…"}쪽</span><button class="btn" type="button" aria-label="다음 쪽" disabled={page >= count} onclick={() => (page += 1)}><Pix name="right" size={10} /></button>
  <span class="grow dim">가릴 곳을 드래그해 여유 있게 덮으세요</span><span>{areas.length}곳</span></div>
<div class="sheet" role="application" aria-label={`PDF ${page}쪽. 가릴 곳을 드래그하세요.`} onpointerdown={(e) => { if (e.button !== 0 || (e.target as Element).closest("button")) return; (e.currentTarget as Element).setPointerCapture(e.pointerId); from = at(e); to = from; }} onpointermove={(e) => { if (from) to = at(e); }} onpointerup={up} onpointercancel={() => (from = null)}>
  <canvas bind:this={canvas}></canvas>
  {#each here as { a, i } (i)}<button class="box" type="button" style={place(a.slice(1))} aria-label={`${i + 1}번째 영역 삭제`} title="삭제" onclick={() => (areas = areas.filter((_, n) => n !== i))}></button>{/each}
  {#if from}<div class="box" style={place(box(from, to))}></div>{/if}
</div>
<details><summary>숫자로 위치 입력</summary><div class="line">{#each EDGES as name, i (name)}<label>{name} <input type="number" min="0" max="100" step="0.1" bind:value={typed[i]} />%</label>{/each}<button class="btn" type="button" disabled={!fits || !count} onclick={() => (areas = [...areas, [page, ...typed.map((n) => Math.round(n * 10))]])}>{page}쪽에 추가</button></div></details>

<style>
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; } .grow { flex: 1; min-width: 180px; }
  .sheet { position: relative; justify-self: center; width: min(100%, 460px); overflow: hidden; border-radius: 10px; background: #fff; box-shadow: 0 0 0 1px var(--line); cursor: crosshair; touch-action: none; }
  canvas { display: block; width: 100%; }
  .box { position: absolute; min-width: 0; min-height: 0; padding: 0; border: 0; border-radius: 2px; background: #111; opacity: 0.86; } button.box:hover { background: var(--mark, #e2622f); }
  summary { color: var(--dim); font-size: 12.5px; } details .line { padding-top: 8px; } input { width: 72px; text-align: right; }
</style>
