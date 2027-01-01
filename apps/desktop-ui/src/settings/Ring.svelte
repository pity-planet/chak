<script lang="ts">
  /** What the ring under the pointer holds when nothing is chosen. */
  import { onMount } from "svelte";
  import { call, type RingView } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import { deedOf, found, NOTHING, type Own } from "../look/corners";
  import { light } from "../look/light.svelte";
  import AppIcon from "../lib/AppIcon.svelte";
  import Pix from "../look/Pix.svelte";
  import Ring, { type Slice } from "../look/Ring.svelte";
  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let v = $state<RingView | null>(null);
  let own = $state<Own>({ apps: [], workflows: [], projects: [] });
  let at = $state(-1), aim = $state(-1), query = $state("");
  onMount(() => {
    void call("ring.get", {}).then((r) => (v = r), () => {});
    void call("apps.list", {}).then((a) => (own.apps = a), () => {});
    void call("workflow.list", {}).then((w) => (own.workflows = w.workflows.map((x) => ({ id: x.workflow.id, name: x.workflow.name }))), () => {});
    void call("projects.list", {}).then((p) => (own.projects = p.projects.filter((x) => !x.archived)), () => {});
  });
  const set = (change: Partial<RingView["prefs"]>) => act(async () => { if (v) v = await call("ring.set", { ...$state.snapshot(v.prefs), ...change }); });
  const slices = $derived((v?.prefs.items ?? []).map((id, i): Slice => { const d = deedOf(id, own); return { id: `${i}`, label: d.name, pic: d.pic, app: d.app }; }));
  const put = (id: string) => { const n = at; at = -1; query = ""; void set({ items: (v?.prefs.items ?? []).map((x, i) => (i === n ? id : x)) }); };
</script>

{#if v}
  <div class="group">
    <div class="row"><span class="grow">오른쪽 버튼을 길게 누르면 링 열기<span class="why" id="ring-why">짧게 누르면 원래 메뉴가 나옵니다. 파일이나 글을 선택하고 누르면 그에 맞는 링이 나옵니다.{#if !navigator.userAgent.includes("Mac")} 파일을 선택하면 ‘에어드롭으로 보내기’와 Windows ‘공유’를 쓸 수 있습니다.{/if}</span></span>
      <Switch checked={v.prefs.on} label="오른쪽 버튼을 길게 누르면 링 열기" describedby="ring-why" onchange={(on) => set({ on })} /></div>
  </div>
  <div class={["stage", { off: !v.prefs.on }]}><div class="plate" {@attach light({ hue: "sky" })}><Ring {slices} bind:aim hue="sky" name="링에 넣을 기능" onpick={(i) => { at = at === i ? -1 : i; query = ""; }}>{#snippet core()}<div>{#if at >= 0}<b>{at + 1}번</b><small>아래에서 선택</small>{:else}<small>눌러서 바꾸기</small>{/if}</div>{/snippet}</Ring></div></div>
  {#if at >= 0}
    <div class="group pick">
      <input type="text" bind:value={query} placeholder="기능이나 앱 검색" aria-label="기능이나 앱 검색" spellcheck="false" />
      {#each [["", [NOTHING]] as const, ...found(query, own)] as [name, all] (name)}
        {#if name}<h3>{name}</h3>{/if}
        <div class="all">{#each all as d (d.id)}<button class="btn" type="button" aria-pressed={v.prefs.items[at] === d.id} onclick={() => put(d.id)}>{#if d.app}<AppIcon id={d.app} name={d.name} size={16} />{:else}<Pix name={d.pic ?? "ring"} size={12} />{/if}{d.name}</button>{/each}</div>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .grow { flex: 1; }
  .stage { display: grid; place-items: center; margin: 16px 0; transition: opacity 160ms; } .off { opacity: 0.45; }
  .plate { border-radius: 50%; }
  .pick { display: grid; gap: 8px; padding: 14px; } .pick input { height: 38px; padding: 0 16px; border: 0; border-radius: 19px; background: var(--surface); } h3 { margin: 4px 2px 0; font-size: 12px; color: var(--dim); font-weight: 550; }
  .all { display: flex; flex-wrap: wrap; gap: 6px; } .all button { display: inline-flex; align-items: center; gap: 7px; }
</style>
