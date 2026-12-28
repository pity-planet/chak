<script lang="ts">
  /** What takes up the disk: rings to go into, a list of the same, and what could go. Nothing goes without being chosen,
      and then only to the trash. */
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { call, subscribe, type Disk, type Part, type Spare, type SpaceView, type Twins } from "../lib/api";
  import { folderName, way } from "../lib/places";
  import Twice from "../lib/Twice.svelte";
  import { light } from "../look/light.svelte";
  import Pix from "../look/Pix.svelte";
  import Sun from "../look/Sun.svelte";
  import { bytes } from "../shelf/tiles";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();

  const WHY: [Spare["why"], string, string][] = [
    ["remade", "다시 만들어지는 파일", "앱과 개발 도구가 필요할 때 다시 만듭니다"], ["installer", "설치 파일", "설치가 끝났으면 없어도 됩니다"],
    ["download", "오래된 다운로드", "다운로드 폴더에 한 달 넘게 그대로 있습니다"], ["large", "오래된 큰 파일", "500 MB가 넘고 반년 넘게 그대로 있습니다"],
  ];
  let disk = $state<Disk | null>(null);
  let view = $state.raw<SpaceView | null>(null);
  let spare = $state.raw<Spare[]>([]);
  let reading = $state(false);
  /** A small folder is done before the answer to the start has come back. */
  let ended = false;
  let seen = $state({ bytes: 0, files: 0 });
  let show = $state<"map" | "spare" | "twins">("map");
  let twins = $state.raw<Twins[] | null>(null);
  let comparing = $state(false);
  /** Chosen among equal files. Kept apart, because one of each has to stay. */
  const doubled = new SvelteSet<number>();
  const lost = $derived(twins?.reduce((n, t) => n + t.size * (t.files.length - 1), 0) ?? 0);
  const won = $derived(twins?.reduce((n, t) => n + t.size * t.files.filter((f) => doubled.has(f.id)).length, 0) ?? 0);
  let over = $state.raw<Part | null>(null);
  /** By number, with the size, so that the sum stays right on other pages too. */
  const chosen = new SvelteSet<number>();
  const sizes = new Map<number, number>();
  const sum = $derived([...chosen].reduce((n, id) => n + (sizes.get(id) ?? 0), 0));

  const measure = async () => { disk = await call("space.disk", {}); };
  async function look(id: number) {
    const v = await call("space.look", { id });
    // The rest of the disk that no folder accounts for.
    const other = v.disk && id === 0 && disk ? disk.total - disk.free - v.all : 0;
    if (other > 1e8) v.part = { ...v.part, size: v.part.size + other, parts: [...v.part.parts, { id: -1, name: "시스템과 볼 수 없는 곳", size: other, files: 0, kind: "closed" as const, denied: false, parts: [] }].sort((a, b) => b.size - a.size) };
    view = v;
    over = null;
  }
  async function ready() {
    reading = false;
    await measure();
    await look(0);
    twins = await call("space.twins", {});
    spare = await call("space.spare", {});
  }
  const start = (what: "disk" | "home" | "folder") => act(async () => {
    ended = false;
    if (!(await call("space.read", { what })).started) return;
    chosen.clear(); sizes.clear(); doubled.clear(); [twins, comparing] = [null, false];
    if (ended) { show = "map"; return; }
    [view, spare, seen, reading, show] = [null, [], { bytes: 0, files: 0 }, true, "map"];
  });
  const stop = () => act(async () => { await call("space.close", {}); reading = false; view = null; await measure(); });
  onMount(() => {
    void act(async () => { await measure(); reading = disk?.reading ?? false; if (disk?.ready) await ready(); });
    const stopped = subscribe(({ type, payload }) => {
      if (type === "space.progress") seen = payload as typeof seen;
      else if (type === "space.twins") { ended = true; comparing = false; const why = (payload as { failed: string | null }).failed; void act(async () => { if (why) throw new Error(why); twins = await call("space.twins", {}); }); }
      else if (type === "space.ready") { ended = true; const why = (payload as { failed: string | null }).failed; if (why) { reading = false; void act(async () => { throw new Error(why); }); } else void act(ready); }
    }, () => {});
    // Back from the settings of the system, where more may have been allowed.
    const back = () => void measure().catch(() => {});
    window.addEventListener("focus", back);
    return () => { window.removeEventListener("focus", back); void stopped.then((f) => f()); };
  });

  const start_name = $derived(view?.disk ? "디스크" : view?.home ? "내 폴더" : (view?.trail[0]?.[1] || "디스크"));
  /** Folders of the home are shown the way the Finder does; the same name further down is somebody's own. */
  const shown = (name: string, depth: number) => (depth <= (view?.disk ? 3 : 1) ? folderName(name) : name);
  const depth = $derived(view?.trail.length ?? 1);
  const nameOf = (p: Part) => (p.id === 0 ? `작은 항목 ${p.files.toLocaleString("ko-KR")}개` : shown(p.name, depth));
  const middle = $derived(over ?? view?.part ?? null);
  const pick = (id: number, size: number) => { if (chosen.has(id)) chosen.delete(id); else { chosen.add(id); sizes.set(id, size); } };
  /** A folder opens. Anything else is chosen, or first shown in the list of its folder. */
  const press = (p: Part, inside: number) => {
    if (p.id <= 0) return;
    if (p.kind === "folder") void act(() => look(p.id));
    else if (inside !== view?.part.id) void act(() => look(inside));
    else if (view.movable.includes(p.id)) pick(p.id, p.size);
  };
  const up = () => { const t = view?.trail.at(-2); if (t) void act(() => look(t[0])); };
  const compare = () => act(async () => { ended = false; seen = { bytes: 0, files: 0 }; await call("space.compare", {}); comparing = !ended; });
  /** All but one of each; the first is the one to keep. */
  const thin = (of: Twins[]) => of.forEach((t) => t.files.forEach((f, i) => { if (i) doubled.add(f.id); else doubled.delete(f.id); }));
  const mark = (t: Twins, id: number) => { if (doubled.has(id)) doubled.delete(id); else if (t.files.filter((f) => !doubled.has(f.id)).length > 1) doubled.add(id); };
  const away = () => act(async () => {
    const pairs = show === "twins", picked = pairs ? doubled : chosen;
    const r = await call("space.move", { ids: [...picked], twins: pairs });
    picked.clear();
    if (twins) twins = await call("space.twins", {});
    await measure();
    const here = view?.part.id ?? 0;
    await look(here).catch(() => look(0));
    spare = await call("space.spare", {});
    if (r.failed.length) throw new Error(`${r.moved}개를 옮겼습니다. ${r.failed.length}개는 옮기지 못했습니다: ${r.failed.slice(0, 2).map(([n, w]) => `${n}(${w})`).join(", ")}`);
    return `${r.moved}개를 옮겼습니다. 휴지통을 비우면 ${bytes(r.size)}만큼 빈 공간이 생깁니다.`;
  });
  const used = $derived(disk ? (disk.total - disk.free) / disk.total : 0);
</script>

{#if disk}
  <div class={["bar", { slim: view }]} {@attach light(() => ({ hue: "sun", x: Math.max(0.06, used), y: 0.5, rx: 0.55, ry: 1.7, rest: 0.5 }))}>
    <div class="line"><strong>{bytes(disk.free)}</strong><span>남음</span><span class="grow"></span><span>{bytes(disk.total)} 중 {bytes(disk.total - disk.free)} 사용</span></div>
    <div class="track" role="img" aria-label={`${Math.round(used * 100)}% 사용`}><i style:width={`${used * 100}%`}></i></div>
  </div>
{/if}

{#if reading}
  <div class="group"><div class="row"><span class="grow" role="status">확인하는 중<span class="note">파일 {seen.files.toLocaleString("ko-KR")}개 · {bytes(seen.bytes)}</span></span><button class="btn" type="button" onclick={stop}>그만두기</button></div></div>
{:else if !view}
  <div class="group">
    <div class="row"><span class="grow">디스크 전체<span class="note">무엇이 자리를 차지하는지 봅니다. 파일 이름과 크기만 확인합니다.</span></span><button class="btn strong" type="button" onclick={() => start("disk")}>확인</button></div>
    <div class="row"><span class="grow">내 폴더만</span><button class="btn" type="button" onclick={() => start("home")}>확인</button></div>
    <div class="row"><span class="grow">다른 폴더나 외장 디스크</span><button class="btn" type="button" onclick={() => start("folder")}>선택…</button></div>
  </div>
{:else}
  <div class="tools">
    <div class="seg" role="radiogroup" aria-label="보기"><button type="button" role="radio" aria-checked={show === "map"} onclick={() => (show = "map")}>전체 보기</button><button type="button" role="radio" aria-checked={show === "spare"} onclick={() => (show = "spare")}>정리할 만한 파일</button><button type="button" role="radio" aria-checked={show === "twins"} onclick={() => (show = "twins")}>중복 파일</button></div>
    <span class="grow"></span><button class="btn" type="button" onclick={() => act(() => call("space.trash", {}))}>휴지통 열기</button><button class="btn" type="button" onclick={stop}>처음으로</button>
  </div>
  {#if show === "map"}
    <nav aria-label="위치">{#each view.trail as [id, name], i (id)}{#if i}<Pix name="right" size={8} />{/if}<button type="button" aria-current={i === view.trail.length - 1 ? "location" : undefined} onclick={() => act(() => look(id))}>{i ? shown(name, i) : start_name}</button>{/each}</nav>
    <div class="split">
      <Sun part={view.part} bind:over {chosen} onopen={press} onup={up}>{#snippet core()}{#if middle}<b>{middle === view?.part ? (depth > 1 ? shown(middle.name, depth - 1) : start_name) : middle.id === 0 ? "작은 항목" : middle.name}</b><strong>{bytes(middle.size)}</strong>{#if middle === view?.part && depth > 1}<small>눌러서 위로</small>{:else if middle.files}<small>{middle.files.toLocaleString("ko-KR")}개</small>{/if}{/if}{/snippet}</Sun>
      <ul>
        {#each view.part.parts as p, i (`${p.id}-${i}`)}
          {const free = $derived(view.movable.includes(p.id))}
          <li class={{ over: over === p }} onpointerenter={() => (over = p)} onpointerleave={() => (over = null)}>
            <input type="checkbox" disabled={!free} checked={chosen.has(p.id)} aria-label={`${nameOf(p)} 선택`} title={free ? undefined : p.id > 0 ? "시스템이나 앱이 쓰는 항목이라 옮기지 않습니다" : undefined} onchange={() => pick(p.id, p.size)} />
            {#if p.kind === "folder" && p.id > 0}<button type="button" class="name" onclick={() => act(() => look(p.id))}>{nameOf(p)}</button>{:else}<span class="name">{nameOf(p)}</span>{/if}
            <span class="size">{bytes(p.size)}</span>
            {#if p.id > 0}<button class="x" type="button" aria-label={`${nameOf(p)} 위치 보기`} title="위치 보기" onclick={() => act(() => call("space.reveal", { id: p.id }))}><Pix name="out" size={11} /></button>{:else}<span class="x"></span>{/if}
          </li>
        {:else}<li class="dim">비어 있습니다</li>{/each}
      </ul>
    </div>
    {#if disk && !disk.whole && view.unseen}<div class="group"><div class="row"><span class="grow">다른 앱의 데이터는 크기를 모릅니다<span class="note">전체 디스크 접근을 허용하고 다시 확인하면 앱마다 크기만 보여 줍니다. 내용과 파일 이름은 보지 않습니다.</span></span><button class="btn" type="button" onclick={() => act(() => call("permissions.open", { id: "full_disk" }))}>허용</button></div></div>{/if}
  {:else if show === "twins"}
    {#if comparing}<div class="group"><div class="row"><span class="grow" role="status">같은 파일을 찾는 중<span class="note">{bytes(seen.bytes)} 비교함</span></span><button class="btn" type="button" onclick={() => act(async () => { await call("space.stop", {}); comparing = false; })}>그만두기</button></div></div>
    {:else if !twins}<div class="group"><div class="row"><span class="grow">같은 파일 찾기<span class="note">내 폴더에서 1 MB가 넘고 크기가 같은 파일의 내용을 비교합니다</span></span><button class="btn strong" type="button" onclick={compare}>찾기</button></div></div>
    {:else if !twins.length}<p class="dim">중복 파일이 없습니다</p>
    {:else}
      <div class="group"><div class="row"><span class="grow">겹치는 용량 {bytes(lost)}<span class="note">맨 위 파일을 남기고 나머지를 고릅니다</span></span><button class="btn" type="button" onclick={() => thin(twins ?? [])}>하나씩만 남기기</button></div></div>
      {#each twins as t (t.files[0]?.id)}
        <div class="group twins">{#each t.files as f (f.id)}
          {const last = $derived(!doubled.has(f.id) && t.files.filter((x) => !doubled.has(x.id)).length === 1)}
          <label class="row"><input type="checkbox" checked={doubled.has(f.id)} disabled={last} aria-label={`${f.name}, ${way(f.folder)} 선택`} onchange={() => mark(t, f.id)} /><span class="grow cut">{f.name}<span class="note cut">{way(f.folder)}</span></span>{#if last}<span class="stay">남김</span>{:else}<span class="size">{bytes(t.size)}</span>{/if}<button class="x" type="button" aria-label={`${f.name} 위치 보기`} title="위치 보기" onclick={() => act(() => call("space.reveal", { id: f.id }))}><Pix name="out" size={11} /></button></label>
        {/each}</div>
      {/each}
    {/if}
  {:else}
    {#each WHY as [why, name, line] (why)}
      {const all = $derived(spare.filter((s) => s.why === why))}
      {#if all.length}
        {const every = $derived(all.every((s) => chosen.has(s.id)))}
        <h2>{name} <span class="dim">{bytes(all.reduce((n, s) => n + s.size, 0))}</span></h2>
        <div class="group">
          <div class="row"><span class="grow dim">{line}</span><button class="btn" type="button" aria-label={`${name} ${every ? "선택 해제" : "모두 선택"}`} onclick={() => all.forEach((s) => { if (every) chosen.delete(s.id); else { chosen.add(s.id); sizes.set(s.id, s.size); } })}>{every ? "선택 해제" : "모두 선택"}</button></div>
          {#each all as s (s.id)}
            <label class="row"><input type="checkbox" checked={chosen.has(s.id)} onchange={() => pick(s.id, s.size)} /><span class="grow cut">{s.name}<span class="note cut">{way(s.folder) || "내 폴더"}{s.days > 30 ? ` · ${s.days > 365 ? `${Math.floor(s.days / 365)}년` : `${Math.floor(s.days / 30)}달`} 전` : ""}</span></span><span class="size">{bytes(s.size)}</span><button class="x" type="button" aria-label={`${s.name} 위치 보기`} title="위치 보기" onclick={() => act(() => call("space.reveal", { id: s.id }))}><Pix name="out" size={11} /></button></label>
          {/each}
        </div>
      {/if}
    {/each}
    {#if !spare.length}<p class="dim">정리할 만한 파일이 없습니다</p>{/if}
  {/if}
  {const picked = $derived(show === "twins" ? doubled : chosen)}
  {#if picked.size}
    <div class="go"><span class="grow">{picked.size}개 선택 · {bytes(show === "twins" ? won : sum)}</span><button class="btn" type="button" onclick={() => picked.clear()}>선택 해제</button><Twice label="휴지통으로 옮기기" ask="한 번 더 누르면 옮깁니다" onclick={away} /></div>
  {/if}
{/if}

<style>
  .grow { flex: 1; min-width: 0; }
  .bar { margin-bottom: 12px; padding: 18px 20px 20px; border-radius: 24px; } .line { display: flex; align-items: baseline; gap: 7px; } .line strong { font-size: 28px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .track { height: 8px; margin-top: 12px; border-radius: 4px; background: #ffffff38; overflow: hidden; } .track i { display: block; height: 100%; border-radius: 4px; background: #fff; }
  .slim { display: flex; align-items: center; gap: 16px; padding: 10px 18px; } .slim .line { flex: none; } .slim .line strong { font-size: 18px; } .slim .grow { display: none; } .slim .track { flex: 1; order: 1; margin: 0; }
  .tools { display: flex; align-items: center; gap: 8px; margin: 4px 0 8px; }
  nav { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; min-height: 30px; margin-bottom: 6px; } nav button { max-width: 180px; overflow: hidden; padding: 4px 8px; border: 0; border-radius: 13px; background: none; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; } nav button:hover { background: var(--hover); } nav [aria-current] { color: inherit; font-weight: 650; }
  .split { display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); align-items: start; gap: 18px; margin-bottom: 14px; }
  ul { max-height: 380px; margin: 0; padding: 0; overflow-y: auto; list-style: none; }
  li { display: flex; align-items: center; gap: 9px; min-height: 33px; padding: 0 4px 0 9px; border-radius: 17px; } li.over { background: var(--hover); }
  input[type="checkbox"] { flex: none; width: 15px; height: 15px; margin: 0; accent-color: var(--selected); } input:disabled { opacity: 0.25; }
  .name { flex: 1; min-width: 0; overflow: hidden; padding: 6px 0; border: 0; background: none; text-align: left; text-overflow: ellipsis; white-space: nowrap; }
  .size { flex: none; font-variant-numeric: tabular-nums; } .cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .twins { margin-top: 10px; } .stay { color: var(--dim); font-size: 12px; }
  h2 .dim { margin-left: 6px; font-weight: 400; }
  .go { position: sticky; bottom: 0; display: flex; align-items: center; gap: 8px; margin-top: 12px; padding: 10px 12px 10px 18px; border-radius: 24px; background: var(--side); box-shadow: 0 6px 22px #0006; }
</style>
