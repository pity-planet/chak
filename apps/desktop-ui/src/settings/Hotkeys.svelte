<script lang="ts">
  /** Shortcuts: all of them, or only those of one page. */
  import { onMount } from "svelte";
  import { call, subscribe, type Hotkey, type SpecialKeys } from "../lib/api";
  import { keyCaps, toAccelerator } from "../lib/keys";
  import Switch from "../lib/Switch.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  import { mac } from "./prefs.svelte";
  let { act, only }: { act: Act; only?: readonly string[] | undefined } = $props();
  let all = $state<Hotkey[]>([]);
  let recording = $state<string | null>(null);
  /** Null where there is no such choice. */
  let special = $state<SpecialKeys | null>(null);
  const shown = $derived(only ? all.filter((h) => only.includes(h.action)) : all);
  onMount(() => {
    const load = () => void call("hotkeys.list", {}).then((l) => (all = l), () => {});
    load();
    if (!mac && !only) void call("keys.special", {}).then((k) => (special = k), () => {});
    const stop = subscribe(({ type }) => { if (type === "hotkeys.changed" || type === "modules.changed") load(); }, load);
    return () => void stop.then((f) => f());
  });
  const set = (action: string, accelerator: string | null) => act(async () => { all = await call("hotkeys.set", { action, accelerator }); });
  /** While one is recorded every key belongs to it, Escape as well. */
  function key(e: KeyboardEvent) {
    if (!recording || e.isComposing) return;
    e.preventDefault(); e.stopImmediatePropagation();
    if (e.key === "Escape") { recording = null; return; }
    const accelerator = toAccelerator(e), action = recording;
    if (!accelerator) return;
    recording = null;
    void set(action, accelerator);
  }
  /** What a key of the upper row can do. The keyboard decides which it is; every one can be chosen anew. */
  const DOES = [["none", "그대로"], ["mute", "음소거"], ["softer", "소리 작게"], ["louder", "소리 크게"], ["mic", "마이크"], ["darker", "어둡게"], ["lighter", "밝게"], ["screens", "화면 전환"], ["play", "재생"]] as const;
  const put = (row: SpecialKeys["row"]) => act(async () => { special = await call("keys.set_special", { row }); });
</script>

<svelte:window onkeydowncapture={key} />

{#if special}
  <div class="group">
    <div class="row"><span class="grow">Caps Lock을 한영 키로 사용<span class="why" id="why-caps">대문자 고정은 Shift+Caps Lock으로 켜고 끕니다.</span></span><Switch checked={special.hangul} label="Caps Lock을 한영 키로 사용" describedby="why-caps" onchange={(on) => act(async () => { special = await call("keys.set_special", { hangul: on }); })} /></div>
    <div class="row"><span class="grow">코파일럿 키를 Alt로 사용<span class="why" id="why-copilot">누르고 있는 동안 왼쪽 Alt 키가 됩니다. 이 앱의 Alt 단축키에도 쓸 수 있습니다.</span></span><Switch checked={special.alt} label="코파일럿 키를 Alt로 사용" describedby="why-copilot" onchange={(on) => act(async () => { special = await call("keys.set_special", { alt: on }); })} /></div>
    <div class="row"><span class="grow">기능 키(F1~F12)를 Chak이 바로 받기<span class="why" id="why-row">{special.lock === null ? "밝기 키가 느린 노트북에서 켜세요. Fn+Esc 등으로 Fn 잠금도 켜야 합니다. 방법은 제조사마다 다릅니다." : "밝기 키가 바로 반응합니다. Fn 잠금은 Chak이 켜고, 끄면 되돌립니다."} 원래 F키는 Windows 키와 함께 누르세요.</span></span><Switch checked={special.row.on} label="기능 키를 Chak이 바로 받기" describedby="why-row" onchange={(on) => put({ ...special!.row, on })} /></div>
    {#if special.row.on}<div class="row keys">{#each special.row.keys as does, i (i)}<label><small>F{i + 1}</small><select class="btn" aria-label={`F${i + 1}`} value={does} onchange={(e) => put({ on: true, keys: special!.row.keys.map((k, n) => (n === i ? e.currentTarget.value : k)) })}>{#each DOES as [id, name] (id)}<option value={id}>{name}</option>{/each}</select></label>{/each}</div>{/if}
  </div>
{/if}

<div class="group">
  {#each shown as h (h.action)}
    <div class="row"><span class="grow">{h.label}{#if h.reason && h.accelerator}<span class="note">{h.reason}</span>{:else if mac && /^F\d+$/.test(h.accelerator ?? "")}<span class="note">맥북 키보드에서는 fn과 함께 누르세요</span>{/if}</span>
      {#if h.accelerator && h.accelerator !== h.defaultAccelerator && h.defaultAccelerator}<button class="x quiet" type="button" aria-label={`${h.label} 단축키를 기본값으로`} title="기본값으로" onclick={() => set(h.action, h.defaultAccelerator)}><Pix name="recall" size={12} /></button>{/if}
      {#if h.accelerator && recording !== h.action}<button class="x quiet" type="button" aria-label={`${h.label} 단축키 삭제`} title="삭제" onclick={() => set(h.action, null)}><Pix name="close" size={10} /></button>{/if}
      <button class={["caps", { recording: recording === h.action }]} type="button" aria-label={`${h.label} 단축키 ${h.accelerator ? "변경" : "추가"}`} onclick={() => (recording = recording ? null : h.action)} onblur={() => (recording = null)}>{#if recording === h.action}<span role="status">새 단축키를 누르세요</span>{:else if h.accelerator}{#each keyCaps(h.accelerator, mac ? "macOS" : "Windows") as k, i (i)}<kbd>{k}</kbd>{/each}{:else}<Pix name="plus" size={11} />{/if}</button></div>
  {/each}
</div>

<style>
  .keys { display: grid; grid-template-columns: repeat(6, 1fr); gap: 8px; } .keys label { display: grid; gap: 4px; min-width: 0; } .keys select { width: 100%; }
  .quiet { opacity: 0.45; transition: opacity 120ms; } .row:hover .quiet, .quiet:focus-visible { opacity: 0.9; }
  .caps { display: flex; gap: 4px; align-items: center; min-height: 30px; padding: 2px 6px; border: 0; border-radius: 12px; background: none; } .caps:hover { background: var(--hover); }
  kbd { min-width: 24px; padding: 2px 6px; border: 0; border-radius: 8px; background: color-mix(in srgb, var(--text), transparent 90%); font: inherit; text-align: center; }
  .recording { padding: 2px 12px; background: var(--selected) !important; color: var(--on-selected); }
</style>
