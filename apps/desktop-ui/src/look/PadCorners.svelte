<script lang="ts">
  import { onMount } from "svelte";
  import AppIcon from "../lib/AppIcon.svelte";
  import { call, subscribe, type Corners } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import { deedOf, found, NOTHING, type Deed, type Own } from "./corners";
  import Pix from "./Pix.svelte";
  import { light } from "./light.svelte";

  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  const PLACES = [["tl", "왼쪽 위"], ["tr", "오른쪽 위"], ["bl", "왼쪽 아래"], ["br", "오른쪽 아래"]] as const;
  let prefs = $state<Corners | null>(null);
  let own = $state<Own>({ apps: [], workflows: [], projects: [] });
  /** The place that is being filled: which corner, and whether for two taps or for resting. */
  let at = $state<{ corner: number; rested: boolean } | null>(null);
  let query = $state("");
  let lit = $state("");
  let visible = $state(false);
  const groups = $derived(found(query, own));

  const change = (patch: Partial<Corners>) => act(async () => { if (prefs) prefs = await call("corners.set", { ...prefs, ...patch }); });
  const chosen = (corner: number, rested: boolean) => (!prefs ? "none" : rested ? (prefs.rests[corner] ?? "none") : prefs[PLACES[corner]?.[0] ?? "tl"]);
  function ask(corner: number, rested: boolean) {
    at = at?.corner === corner && at.rested === rested ? null : { corner, rested };
    query = "";
  }
  function leave() {
    const from = at;
    at = null;
    if (from) document.getElementById(`corner-${from.corner}-${from.rested}`)?.focus();
  }
  function choose(id: string) {
    if (!at || !prefs) return;
    const { corner, rested } = at, place = PLACES[corner]?.[0];
    if (rested) void change({ rests: prefs.rests.map((r, i) => (i === corner ? id : r)) });
    else if (place) void change({ [place]: id });
    leave();
  }
  function observe(node: HTMLElement) {
    const observer = new IntersectionObserver(([entry]) => (visible = !!entry?.isIntersecting));
    observer.observe(node);
    return () => observer.disconnect();
  }
  onMount(() => {
    let timer: ReturnType<typeof setTimeout>;
    const load = () => {
      void call("corners.get", {}).then((v) => (prefs = v), () => {});
      // A part that is switched off has none.
      void call("apps.list", {}).then((v) => (own.apps = v), () => {});
      void call("workflow.list", {}).then((v) => (own.workflows = v.workflows.map((w) => ({ id: w.workflow.id, name: w.workflow.name }))), () => {});
      void call("projects.list", {}).then((v) => (own.projects = v.projects.filter((p) => !p.archived)), () => {});
    };
    load();
    const stop = subscribe((event) => {
      if (event.type !== "corners.ran") return;
      const p = event.payload as { corner: number; rested: boolean };
      lit = `${p.corner}-${p.rested}`;
      clearTimeout(timer);
      timer = setTimeout(() => (lit = ""), 480);
    }, load);
    return () => { clearTimeout(timer); void stop.then((off) => off()); };
  });
</script>

{#snippet picture(d: Deed, size: number)}{#if d.app}<AppIcon id={d.app} name={d.name} size={size + 4} />{:else}<Pix name={d.pic ?? "ring"} {size} />{/if}{/snippet}

{#if prefs}
  <div class="row corners">
    <div class="heading">모서리 두 번 탭<Switch checked={prefs.on} label="모서리 두 번 탭" onchange={(on) => change({ on })} /></div>
    <div class="heading">모서리 길게 누르기<Switch checked={prefs.rest} label="모서리에 손가락을 반 초 대고 있기" onchange={(rest) => change({ rest })} /></div>
    <div class={["pad", { off: !prefs.on && !prefs.rest }]} {@attach light("sky")} {@attach observe}>
      {#each PLACES as [key, title], corner (key)}
        <div class="place">
          {#each [false, true] as rested (rested)}
            {#if rested ? prefs.rest : prefs.on || !prefs.rest}
              {const d = $derived(deedOf(chosen(corner, rested), own))}
              <button id={`corner-${corner}-${rested}`} type="button" class={{ lit: lit === `${corner}-${rested}` }} disabled={rested ? !prefs.rest : !prefs.on} aria-expanded={at?.corner === corner && at.rested === rested} aria-label={`${title} ${rested ? "길게 누르기" : "두 번 탭"}: ${d.name}`} onclick={() => ask(corner, rested)}>
                {@render picture(d, 16)}<span>{d.name}</span>{#if prefs.on && prefs.rest}<small aria-hidden="true">{rested ? "길게" : "두 번"}</small>{/if}
              </button>
            {/if}
          {/each}
        </div>
      {/each}
      {#if visible && prefs.on}<i aria-hidden="true"></i>{/if}
    </div>
    {#if at}
      {const now = $derived(at ? chosen(at.corner, at.rested) : "none")}
      <div class="chooser" role="group" aria-label={`${PLACES[at.corner]?.[1]} ${at.rested ? "길게 누르기" : "두 번 탭"}`}>
        <div class="line">
          <!-- svelte-ignore a11y_autofocus -->
          <input type="text" bind:value={query} autofocus placeholder="동작, 앱, 프로젝트" aria-label="동작 검색" onkeydown={(e) => { const first = groups[0]?.[1][0]; if (e.key === "Enter" && !e.isComposing && query.trim() && first) choose(first.id); }} />
          <button class="btn" type="button" disabled={now === "none"} onclick={() => choose(NOTHING.id)}>동작 제거</button>
          <button class="btn" type="button" data-esc onclick={leave}>닫기</button>
        </div>
        <div class="all">
          {#each groups as [group, deeds] (group)}
            <h3>{group}</h3>
            <div class="deeds">{#each deeds as d (d.id)}<button type="button" class="deed" aria-pressed={d.id === now} onclick={() => choose(d.id)}>{@render picture(d, 18)}<span>{d.name}</span></button>{/each}</div>
          {:else}<p class="dim" role="status">검색 결과가 없습니다</p>{/each}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .corners { display: grid; gap: 12px; padding: 12px; }
  .heading { display: flex; align-items: center; justify-content: space-between; }
  .pad { position: relative; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 64px 8px; padding: 10px; border-radius: 20px; color: white; }
  .off { opacity: 0.56; }
  .place { display: grid; gap: 6px; justify-items: start; align-content: start; min-width: 0; }
  .place:nth-of-type(even) { justify-items: end; } .place:nth-of-type(n + 3) { align-content: end; }
  .place button { display: flex; align-items: center; gap: 7px; max-width: 100%; padding: 9px 12px; border: 0; border-radius: 16px; font-size: 13px; color: inherit; background: #ffffff1f; transition: background-color var(--press); }
  .place span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } small { font-size: 11px; opacity: 0.8; }
  .place button:hover:not(:disabled), .place button.lit, .place [aria-expanded="true"] { background: #ffffff33; }
  .place button.lit, .place [aria-expanded="true"] { outline: 2px solid currentColor; }
  .chooser { display: grid; gap: 10px; }
  .line { display: flex; gap: 8px; } .line input { flex: 1; min-width: 0; height: 32px; padding: 0 14px; border: 0; border-radius: 16px; background: var(--entry); user-select: text; -webkit-user-select: text; }
  .all { max-height: 340px; overflow-y: auto; scrollbar-width: none; } h3 { margin: 12px 2px 6px; font-size: 12px; font-weight: 500; color: var(--dim); } h3:first-child { margin-top: 0; }
  .deeds { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 6px; }
  .deed { display: flex; align-items: center; gap: 9px; min-height: 38px; padding: 6px 12px; border: 0; border-radius: 14px; text-align: left; color: inherit; background: color-mix(in srgb, var(--text), transparent 93%); }
  .deed span { min-width: 0; overflow-wrap: anywhere; line-height: 1.25; } .deed:hover { background: color-mix(in srgb, var(--text), transparent 86%); } .deed[aria-pressed="true"] { outline: 2px solid var(--selected); outline-offset: -2px; }
  i { position: absolute; top: 46%; left: 12%; width: 9px; height: 9px; border-radius: 50%; background: currentColor; animation: tap 2.4s infinite; }
  @keyframes tap {
    0%, 10%, 20%, 100% { opacity: 0; transform: scale(1.6); }
    5%, 15% { opacity: 1; transform: scale(1); }
  }
  :global(:root[data-motion="reduced"]) i { animation: none; display: none; } @media (prefers-reduced-motion: reduce) { i { animation: none; display: none; } }
</style>
