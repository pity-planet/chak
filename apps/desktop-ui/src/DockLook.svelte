<script lang="ts">
  /** Settings page of the Dock. */
  import { onMount, tick as painted } from "svelte";
  import { today, tomorrow } from "./today/dates";
  import { call, subscribe, type BarPrefs } from "./lib/api";
  import { josa } from "./lib/josa";
  import Pick from "./lib/Pick.svelte";
  import Switch from "./lib/Switch.svelte";
  import { tick } from "./lib/tick";
  import { light } from "./look/light.svelte";
  import Mini from "./look/Mini.svelte";
  import Pix from "./look/Pix.svelte";
  import { Carry } from "./shelf/carry.svelte";
  import Face from "./shelf/Face.svelte";
  import { moved, without } from "./shelf/order";
  import { known, nameOf, TILES, type Tile } from "./shelf/tiles";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let p = $state<BarPrefs | null>(null);
  let problem = $state("");
  const mac = navigator.userAgent.includes("Mac");
  let busy = false;
  let hasBattery = $state(false);
  onMount(() => {
    void call("focus.today", { today: today(), tomorrow: tomorrow() })
      .then(day => hasBattery = !!day.battery, () => {});
    const load = async () => { try { p = await call("bar.get", {}); } catch { problem = "Dock 설정을 읽지 못했습니다"; } };
    void load();
    const stop = subscribe(({ type, payload }) => { if (type === "bar.changed" && !busy) p = payload as BarPrefs; }, () => void load());
    return () => { carry.free(); void stop.then((f) => f()); };
  });
  const set = async (c: Partial<BarPrefs>) => {
    // Nothing is switched off meanwhile: what is disabled loses the keyboard.
    if (busy) return;
    busy = true;
    await act(async () => { p = await call("bar.set", c); });
    busy = false;
  };

  // ---- what stands in it
  const carry = new Carry();
  let list = $state<HTMLElement>();
  let said = $state("");
  const widgets = $derived((p?.widgets ?? []).filter(t => t !== "battery" || hasBattery) as Tile[]);
  const rest = $derived<Tile[]>([...TILES.map(([id]) => id).filter((id) => !widgets.includes(id) && known(id) && (id !== "battery" || hasBattery)), "line"]);
  /** Lines are alike, so they are told apart by their number. */
  const keys = $derived(widgets.map((t, i) => (t === "line" ? `line-${widgets.slice(0, i).filter((w) => w === "line").length}` : t)));
  const seats = () => [...(list?.querySelectorAll<HTMLElement>("[data-seat]") ?? [])];
  /** Shown at once and saved behind it. Several quick changes are saved as the last one. */
  let saving = false, again = false;
  async function put(next: Tile[], words: string) {
    if (!p) return;
    // Keep a hidden battery in the saved layout if the power source changes.
    const batteryAt = p.widgets.indexOf("battery");
    if (!hasBattery && batteryAt >= 0) next.splice(batteryAt, 0, "battery");
    p = { ...p, widgets: next };
    said = words;
    if (saving) { again = true; return; }
    saving = busy = true;
    await act(async () => {
      try {
        do { again = false; const saved = await call("bar.set", { widgets: [...(p?.widgets ?? [])] }); if (!again) p = saved; } while (again);
      } catch (e) { p = await call("bar.get", {}); throw e; }
    });
    saving = busy = false;
  }
  const move = (from: number, to: number) => put(moved(widgets, from, to), `${nameOf(widgets[from] ?? "")}, ${to + 1}번째`);
  const add = (t: Tile, to = widgets.length) => put([...widgets.slice(0, to), t, ...widgets.slice(to)], `${josa(nameOf(t), "을")} 추가했습니다`);
  const remove = (at: number) => put(without(widgets, at), `${josa(nameOf(widgets[at] ?? ""), "을")} 제거했습니다`);
  function grab(e: PointerEvent, from: number, t: Tile) {
    const item = (e.currentTarget as HTMLElement);
    if (!list || (e.target as Element).closest(".off")) return;
    taken = from < 0 ? t : null;
    carry.press(e, { item, list, all: seats(), from, drop: (to) => void (from < 0 ? add(t, to) : move(from, to)), ...(from < 0 ? {} : { lose: () => void remove(from) }) });
  }
  /** Of those that are not in it, the one that is being carried. */
  let taken = $state<Tile | null>(null);
  async function key(e: KeyboardEvent, i: number) {
    const by = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key], gone = e.key === "Delete" || e.key === "Backspace";
    if ((!by && !gone) || e.metaKey || e.ctrlKey || e.altKey) return;
    e.preventDefault(); e.stopPropagation();
    const to = by ? Math.min(widgets.length - 1, Math.max(0, i + by)) : Math.min(i, widgets.length - 2);
    if (by && to === i) return;
    if (by) { tick(); void move(i, to); } else void remove(i);
    await painted();
    seats()[to]?.querySelector<HTMLElement>("button")?.focus();
  }
  const COLORS = [["#f2f2f5", "흰색"], ["#9aa0a8", "회색"], ["#ffb14a", "주황색"], ["#7cc4ff", "하늘색"], ["#8fe0a8", "연두색"], ["#ff9fb2", "분홍색"]] as const;
</script>

{#if problem}
  <div class="group"><div class="row"><span class="grow">{problem}</span></div></div>
{:else if p}
  <div class="group">
    <div class="row"><span class="grow">.wildchak Dock<span class="why" id="bar-why">화면 아래에 표시됩니다</span></span>
      <Switch checked={p.on} label=".wildchak Dock" describedby="bar-why" onchange={(on) => set({ on })} /></div>
    {#if mac}
    <div class="row"><span class="grow">macOS Dock{#if p.conflict}<span class="note">두 Dock이 겹칩니다. macOS Dock을 왼쪽이나 오른쪽으로 옮기거나 숨기세요.</span>{/if}</span><div class="seg" role="radiogroup" aria-label="macOS Dock">{#each [[true, "표시"], [false, "숨기기"]] as const as [keep, label] (label)}<button type="button" role="radio" aria-checked={p.keep === keep} onclick={() => set({ keep })}>{label}</button>{/each}</div></div>
    {:else if p.conflict}<div class="row"><span class="grow">작업 표시줄<span class="note">Dock과 같은 아래쪽에 있어 겹칠 수 있습니다. ‘작업 표시줄’ 설정에서 왼쪽이나 오른쪽으로 옮기세요.</span></span></div>
    {/if}
    <div class="row"><Mini of="hide" /><span class="grow">자동으로 숨기기<span class="why" id="hide-why">화면 아래쪽에 마우스를 대면 나타납니다</span></span>
      <Switch checked={p.autoHide} label="자동으로 숨기기" describedby="hide-why" onchange={(autoHide) => set({ autoHide })} /></div>
    <div class="row"><span class="grow">전체 화면에서도 사용</span>
      <Switch checked={p.overFull} label="전체 화면에서도 사용" onchange={(overFull) => set({ overFull })} /></div>
  </div>

  <h2>모양</h2>
  <div class="group">
    <div class="row picks"><Pick label="Dock 모양" value={p.kind} options={[["plain", "투명"], ["widgets", "위젯"]] as const} onpick={(kind) => set({ kind })}>{#snippet picture(id)}<Mini of={id === "plain" ? "clear" : "tiles"} size={64} />{/snippet}</Pick></div>
    {#if p.kind === "plain"}
      <label class="row"><span class="grow">아이콘</span>
        <select class="btn" value={p.look} onchange={(e) => set({ look: e.currentTarget.value as BarPrefs["look"] })}>
          <option value="marks">단색</option><option value="shades">단색(음영)</option><option value="original">원래 색상</option>
        </select></label>
      {#if p.look !== "original"}
        <div class="row"><span class="grow">색</span>
          <div class="colors" role="radiogroup" aria-label="아이콘 색">
            {#each COLORS as [value, name] (value)}
              <button type="button" aria-label={name} title={name} role="radio" aria-checked={p.color === value} style:background={value} onclick={() => set({ color: value })}></button>
            {/each}
            <input type="color" value={p.color} aria-label="다른 색 선택" title="다른 색" onchange={(e) => set({ color: e.currentTarget.value })} />
          </div></div>
      {/if}
    {:else}
      <div class="row"><span class="grow">시계 모양</span><div class="seg" role="radiogroup" aria-label="시계 모양">{#each [["led", "도트"], ["round", "둥근 글꼴"], ["plain", "기본"]] as const as [id, name] (id)}<button type="button" role="radio" aria-checked={p.clock === id} onclick={() => set({ clock: id })}>{name}</button>{/each}</div></div>
    {/if}
  </div>

  {#if p.kind === "widgets"}
    <h2>Dock 구성</h2>
    <p class="note" id="order-how">끌어서 순서를 바꾸고, 밖으로 끌어내면 제거됩니다</p>
    <div class="stage">
      <div class="glass" aria-hidden="true" {@attach light({ hue: "ink", x: 0.5, y: 1, rx: 0.5, ry: 1.3, rest: 0.36 })}></div>
      <ul class={["list", { moving: carry.now }]} aria-label="Dock에 있는 항목" bind:this={list}>
        {#each widgets as t, i (keys[i])}
          {const up = $derived(carry.now?.from === i ? carry.now : null)}
          <li class={["seat", { up, home: up?.home, out: up?.out }]} data-seat={i} style:transform={carry.at(i)} onpointerdown={(e) => grab(e, i, t)}>
            <button type="button" class="body" title={nameOf(t)} aria-label={`${nameOf(t)}, ${i + 1}번째. 화살표 키로 옮기고 Delete 키로 제거합니다`} onclick={(e) => e.currentTarget.focus()} onkeydown={(e) => key(e, i)}><Face {t} clock={p.clock} /></button>
            <button type="button" class="off" tabindex="-1" aria-label={`${nameOf(t)} 제거`} onclick={() => remove(i)}><Pix name="close" size={8} /></button>
          </li>
        {/each}
      </ul>
      {#if !widgets.length}<p class="none">비어 있습니다</p>{/if}
    </div>
    <ul class="pool" aria-label="넣을 수 있는 항목">
      {#each rest as t (t)}
        {const up = $derived(carry.now?.from === -1 && taken === t ? carry.now : null)}
        <li class={["seat", { up, home: up?.home }]} style:transform={up ? carry.own : undefined} onpointerdown={(e) => grab(e, -1, t)}>
          <button type="button" class={["body", { bare: t === "line" }]} title={nameOf(t)} aria-label={`${nameOf(t)} 추가`} onclick={() => add(t)}><Face {t} clock={p.clock} /></button>
        </li>
      {/each}
    </ul>
    <p class="spoken" role="status">{said}</p>
  {/if}
{/if}

<style>
  .picks { display: block; padding: 12px; }
  .grow { flex: 1; }
  .colors { display: flex; align-items: center; gap: 8px; }
  .colors button, .colors input { width: 28px; height: 28px; padding: 0; border: 1px solid var(--line); border-radius: 50%; }
  .colors [aria-checked="true"] { outline: 2px solid var(--focus); outline-offset: 2px; }
  .colors input { overflow: hidden; background: none; }
  .colors input::-webkit-color-swatch-wrapper { padding: 0; }
  .colors input::-webkit-color-swatch { border: 0; border-radius: 50%; }
  h2 + .note { margin: -4px 0 10px; }
  ul { display: flex; flex-wrap: wrap; gap: 6px; margin: 0; list-style: none; }
  /* The Dock as it comes out of the lower edge: black, round above. Its light lies on a plate of its own, so that nothing
     that is pulled out of it is cut off. */
  .stage { position: relative; z-index: 1; color: #fff; --focus: #fff; } .glass { position: absolute; inset: 0; border-radius: var(--corner) var(--corner) 0 0; }
  .list { position: relative; min-height: 68px; padding: 8px; }
  .none { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  .pool { position: relative; padding: 12px 8px 0; }
  .seat { position: relative; touch-action: none; }
  .moving > .seat { transition: transform 170ms var(--go); } .seat.up, .moving > .seat.up { z-index: 3; transition: opacity 120ms; } .seat.up.home, .moving > .seat.up.home { transition: transform 160ms var(--go); } .out { opacity: 0.4; }
  /* One that is carried up from below passes over the Dock. */
  .pool:has(.up) { z-index: 2; }
  .body { display: block; padding: 0; border: 0; border-radius: 13px; background: #101114; transition: filter 90ms; } .list .body { background: none; } .body:hover { filter: brightness(1.25); } .up .body { background: #33353b; box-shadow: 0 6px 20px #0009; }
  .bare { padding: 0 8px; }
  .off { position: absolute; top: -5px; right: -5px; display: grid; place-items: center; width: 20px; height: 20px; padding: 0; border: 0; border-radius: 50%; background: #fff; color: #0a0c11; opacity: 0; pointer-events: none; transition: opacity 90ms; }
  .seat:is(:hover, :focus-within):not(.up) .off { opacity: 1; pointer-events: auto; } .moving .off { opacity: 0 !important; }
</style>
