<script lang="ts">
  /** What the dial holds, how it turns and what comes with the volume and brightness keys. */
  import { onMount } from "svelte";
  import { call, subscribe, type DialJob, type SlidePrefs } from "../lib/api";
  import Pick from "../lib/Pick.svelte";
  import Switch from "../lib/Switch.svelte";
  import { ALL, JOBS } from "../look/jobs";
  import { light } from "../look/light.svelte";
  import Mini from "../look/Mini.svelte";
  import Pix from "../look/Pix.svelte";
  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let p = $state<SlidePrefs | null>(null);
  onMount(() => {
    const load = () => void call("slide.get", {}).then((v) => (p = v), () => {});
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "slide.changed") p = payload as SlidePrefs; }, load);
    return () => void stop.then((f) => f());
  });
  const set = (c: Partial<Omit<SlidePrefs, "floating">>) => act(async () => { p = await call("slide.set", c); });
  const has = (j: DialJob) => !!p?.dialHolds.includes(j);
  const turn = (j: DialJob) => { if (!p) return; const l = p.dialHolds; void set({ dialHolds: has(j) ? l.filter((x) => x !== j) : [...l, j] }); };
  const first = (j: DialJob) => { if (p) void set({ dialHolds: [j, ...p.dialHolds.filter((x) => x !== j)] }); };
</script>

{#if p}
  <div class="jobs">
    {#each ALL as j (j)}
      <div class={["job", { on: has(j) }]} {@attach light(() => ({ hue: JOBS[j][2], rest: has(j) ? 0.6 : 0.16 }))}>
        <button class="pick" type="button" role="switch" aria-checked={has(j)} aria-label={JOBS[j][0]} disabled={has(j) && p.dialHolds.length === 1} title={has(j) && p.dialHolds.length === 1 ? "하나는 있어야 합니다" : JOBS[j][0]} onclick={() => turn(j)}><Pix name={JOBS[j][1]} size={24} /><b>{JOBS[j][0]}</b></button>
        <button class="first" type="button" aria-pressed={p.dialHolds[0] === j} disabled={!has(j)} onclick={() => first(j)}>{p.dialHolds[0] === j ? "처음에 나옴" : "처음에 표시"}</button>
      </div>
    {/each}
  </div>
  <p class="dim">다이얼 가운데를 누르면 여기서 켠 기능 중에 고를 수 있습니다.</p>
  <div class="group">
    <div class="row picks"><Pick label="모양" value={p.dialLook} options={[["light", "빛"], ["plain", "눈금"]] as const} onpick={(dialLook) => set({ dialLook })}>{#snippet picture(id)}<Mini of={id} size={58} />{/snippet}</Pick></div>
    <div class="row"><span class="grow">한 칸에 조절할 양</span><div class="seg" role="radiogroup" aria-label="한 칸에 조절할 양">{#each [0.01, 0.02, 0.05, 0.1] as n (n)}<button type="button" role="radio" aria-checked={Math.abs(p.dialStep - n) < 0.001} onclick={() => set({ dialStep: n })}>{Math.round(n * 100)}%</button>{/each}</div></div>
    <div class="row"><span class="grow">돌리는 방향 반대로</span><Switch checked={p.dialReverse} label="돌리는 방향 반대로" onchange={(dialReverse) => set({ dialReverse })} /></div>
  </div>
  <h2>음량과 밝기</h2>
  <div class="group">
    <div class="row"><Mini of="slider" /><span class="grow">키보드로 조절할 때 이 앱의 표시 사용{#if navigator.userAgent.includes("Windows")}<span class="note">Alt를 누른 채 음량 키를 누르면 밝기가 바로 바뀝니다</span>{/if}</span><Switch checked={p.keyDisplay} label="키보드로 조절할 때 이 앱의 표시 사용" onchange={(keyDisplay) => set({ keyDisplay })} /></div>
    <label class="row"><span class="grow">가장 어두울 때</span><input type="range" min="0" max="0.5" step="0.05" value={p.darkest} aria-label="가장 어두울 때" aria-valuetext={p.darkest ? `${Math.round(p.darkest * 100)}%` : "화면 꺼짐"} onchange={(e) => set({ darkest: e.currentTarget.valueAsNumber })} /><span class="dim">{p.darkest ? `${Math.round(p.darkest * 100)}%` : "꺼짐"}</span></label>
  </div>
{/if}

<style>
  .grow { flex: 1; } .picks { display: block; padding: 12px; }
  .jobs { display: grid; grid-template-columns: repeat(auto-fill, minmax(112px, 1fr)); gap: 10px; }
  .job { display: grid; border-radius: 20px; color: #fff; overflow: hidden; } .job > button { border: 0; background: none; color: inherit; } .job .pick { display: grid; justify-items: center; gap: 9px; padding: 18px 6px 10px; opacity: 0.55; } .on .pick { opacity: 1; }
  .first { min-height: 30px; padding: 0 6px 8px; font-size: 11.5px; opacity: 0.8; } .first:disabled { visibility: hidden; } .first[aria-pressed="true"] { font-weight: 700; opacity: 1; }
  p { margin: 10px 2px 14px; }
</style>
