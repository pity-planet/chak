<script lang="ts">
  /** Settings of the menu bar, with a small one that shows them at once. */
  import { onMount } from "svelte";
  import { call, subscribe, type MenubarPrefs, type MenubarState } from "./lib/api";
  import Switch from "./lib/Switch.svelte";
  import Pix from "./look/Pix.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let s = $state<MenubarState | null>(null);
  let problem = $state("");
  /** Of the slider while it is held. */
  let held = $state<number | null>(null);
  let busy = false;
  const p = $derived(s?.prefs);
  const load = async () => { try { s = await call("menubar.get", {}); problem = ""; } catch { problem = "‘창과 Slide Over’를 켜면 사용할 수 있습니다"; } };
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => { if (type === "menubar.changed") s = payload as MenubarState; else if (type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  const set = async (c: Partial<MenubarPrefs>) => {
    if (busy || !p) return;
    busy = true;
    const next = { ...$state.snapshot(p), ...c };
    await act(async () => { s = await call("menubar.set", next); });
    busy = false;
    held = null;
  };
  const COLORS = [["#ffffff", "흰색"], ["#14161c", "검은색"], ["#ffb14a", "주황색"], ["#7cc4ff", "하늘색"], ["#8fe0a8", "연두색"], ["#ff9fb2", "분홍색"]] as const;
  const can = $derived(!!s?.supported && !!s.access);
  const clear = $derived(held ?? p?.clear ?? 1);
  const words = $derived(p?.tint && can ? p.ink : s?.plain.bright === false ? "#111" : "#fff");
  const fill = $derived(!p || p.kind === "blur" ? "none" : p.kind === "color" ? p.color : `linear-gradient(90deg, ${p.color}, ${p.end})`);
  const shade = (hex: string) => {
    const full = hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join("") : hex.slice(1);
    const [r = 0, g = 0, b = 0] = [0, 2, 4].map((i) => (parseInt(full.slice(i, i + 2), 16) / 255) ** 2.2);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  /** Words nobody can read on a fill of nearly their own colour. */
  const faint = $derived.by(() => {
    if (!p?.ground || !can || p.kind === "blur" || clear > 0.5) return false;
    const a = shade(words);
    return [p.color, ...(p.kind === "gradient" ? [p.end] : [])].some((c) => (Math.max(a, shade(c)) + 0.05) / (Math.min(a, shade(c)) + 0.05) < 2.5);
  });
</script>

{#snippet colors(label: string, value: string, pick: (c: string) => void)}
  <div class="colors" role="radiogroup" aria-label={label}>
    {#each COLORS as [c, name] (c)}<button type="button" role="radio" aria-label={name} title={name} aria-checked={value === c} style:background={c} onclick={() => pick(c)}></button>{/each}
    <input type="color" {value} aria-label={`${label} 직접 선택`} title="다른 색" onchange={(e) => pick(e.currentTarget.value)} />
  </div>
{/snippet}

{#if problem}
  <div class="group"><div class="row"><span class="grow">{problem}</span></div></div>
{:else if s && p}
  <div class="show" aria-hidden="true">
    <div class="bar" style:color={words}>
      {#if p.ground && can}<i class={["fill", { blur: p.kind === "blur" }]} style:background={fill} style:opacity={1 - clear}></i>{:else}<i class="fill" style:background={s.plain.color}></i>{/if}
      <b>Finder</b><span>파일</span><span>편집</span><span>보기</span><span class="grow"></span>
      {#if !p.folder}<Pix name="music" size={11} /><Pix name="usage" size={11} /><Pix name="weather" size={11} />{:else}<Pix name="stack" size={11} />{/if}<Pix name="battery" size={12} /><span>9:41</span>
    </div>
    {#if p.folder}<div class={["hang", { inline: p.opens === "bar" || !s.access }]}><Pix name="music" size={11} /><Pix name="usage" size={11} /><Pix name="weather" size={11} /></div>{/if}
  </div>
  <div class="group">
    {#if !s.supported}<div class="row"><span class="grow">배경과 아이콘 색<span class="note">이 macOS 버전에서는 사용할 수 없습니다</span></span></div>
    {:else if !s.access}<div class="row"><span class="grow">배경과 아이콘 색<span class="note">화면 기록 권한이 필요합니다</span></span><button class="btn strong" type="button" aria-label="화면 기록 허용하기" onclick={() => act(() => call("permissions.open", { id: "screen_recording" }))}>허용</button></div>
    {:else}
      <div class="row"><span class="grow">배경 바꾸기</span><Switch checked={p.ground} label="메뉴 막대 바탕 바꾸기" onchange={(ground) => set({ ground })} /></div>
      {#if p.ground}
        <label class="row"><span class="grow">투명도</span><input type="range" min="0" max="1" step="0.05" value={clear} style:--v={clear} aria-label="메뉴 막대 투명도" aria-valuetext={`${Math.round(clear * 100)}%`} oninput={(e) => (held = e.currentTarget.valueAsNumber)} onchange={(e) => set({ clear: e.currentTarget.valueAsNumber })} /></label>
        <div class="row"><span class="grow">채우기</span><div class="seg" role="radiogroup" aria-label="메뉴 막대 채우기">{#each [["blur", "흐림"], ["color", "색"], ["gradient", "그라데이션"]] as const as [id, name] (id)}<button type="button" role="radio" aria-checked={p.kind === id} onclick={() => set({ kind: id })}>{name}</button>{/each}</div></div>
        {#if p.kind !== "blur"}<div class="row"><span class="grow">{p.kind === "color" ? "색" : "왼쪽"}{#if faint}<span class="note" role="status">글자가 잘 안 보일 수 있습니다</span>{/if}</span>{@render colors("바탕 색", p.color, (color) => void set({ color }))}</div>{/if}
        {#if p.kind === "gradient"}<div class="row"><span class="grow">오른쪽</span>{@render colors("오른쪽 색", p.end, (end) => void set({ end }))}</div>{/if}
      {/if}
      <div class="row"><span class="grow">아이콘과 글자를 한 색으로 표시</span><Switch checked={p.tint} label="아이콘과 글자를 한 색으로" onchange={(tint) => set({ tint })} /></div>
      {#if p.tint}<div class="row"><span class="grow">색</span>{@render colors("아이콘 색", p.ink, (ink) => void set({ ink }))}</div>{/if}
    {/if}
    <div class="row"><span class="grow">아이콘 폴더{#if p.folder}<span class="note">⌘을 누른 채 아이콘을 폴더 왼쪽으로 끌어 넣으세요. 시계와 제어 센터는 옮길 수 없습니다.</span>{/if}</span><Switch checked={p.folder} label="메뉴 막대 아이콘 폴더" onchange={(folder) => set({ folder })} /></div>
    {#if p.folder}
      {#if s.access}<div class="row"><span class="grow">펼치는 곳<span class="note">폴더를 오른쪽 클릭하면 항상 메뉴 막대에 펼쳐집니다</span></span><div class="seg" role="radiogroup" aria-label="아이콘을 펼치는 곳">{#each [["sheet", "메뉴 막대 아래"], ["bar", "메뉴 막대"]] as const as [id, name] (id)}<button type="button" role="radio" aria-checked={p.opens === id} onclick={() => set({ opens: id })}>{name}</button>{/each}</div></div>{/if}
      <div class="row"><span class="grow">자동으로 접기</span><div class="seg" role="radiogroup" aria-label="다시 접을 때까지">{#each [5, 10, 30] as n (n)}<button type="button" role="radio" aria-checked={p.seconds === n} onclick={() => set({ seconds: n })}>{n}초</button>{/each}</div></div>
    {/if}
  </div>
{/if}

<style>
  .show { position: relative; height: 74px; margin-bottom: 8px; overflow: hidden; border-radius: 16px; background: radial-gradient(60% 120% at 22% 0%, #d98a4e, transparent), radial-gradient(50% 130% at 78% 10%, #5f93b8, transparent), linear-gradient(#5b4a3e, #26313a); }
  .bar { position: relative; z-index: 0; display: flex; align-items: center; gap: 10px; height: 24px; padding: 0 12px; font-size: 11px; }
  .fill { position: absolute; inset: 0; z-index: -1; } .blur { -webkit-backdrop-filter: blur(9px); backdrop-filter: blur(9px); }
  .hang:not(.inline)::before, .hang:not(.inline)::after { content: ""; position: absolute; top: 0; width: var(--corner); height: var(--corner); background: radial-gradient(circle var(--corner) at 0 100%, transparent calc(100% - 1px), #000 100%); }
  .hang::before { right: 100%; } .hang::after { left: 100%; transform: scaleX(-1); }
  .hang { position: absolute; top: 24px; right: 58px; display: flex; gap: 14px; padding: 11px 16px 12px; border-radius: 0 0 var(--corner) var(--corner); background: #000; color: #fff; } .hang.inline { top: 0; right: 94px; height: 24px; padding: 6px 10px; background: none; opacity: 0.45; }
  .grow { flex: 1; }
  .colors { display: flex; align-items: center; gap: 8px; }
  .colors button, .colors input { width: 28px; height: 28px; padding: 0; border: 1px solid var(--line); border-radius: 50%; }
  .colors [aria-checked="true"] { outline: 2px solid var(--focus); outline-offset: 2px; }
  .colors input { overflow: hidden; background: none; } .colors input::-webkit-color-swatch-wrapper { padding: 0; } .colors input::-webkit-color-swatch { border: 0; border-radius: 50%; }
</style>
