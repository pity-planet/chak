<script lang="ts">
  /** The library: a wall of previews, details on the side. */
  import Blank from "./look/Blank.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type AtlasItem, type AtlasView } from "./lib/api";
  import Switch from "./lib/Switch.svelte";
  import Pix from "./look/Pix.svelte";
  import Thumb from "./Thumb.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  const KINDS: [AtlasItem["kind"]|"folder", string][] = [["folder","폴더"],["image", "사진"], ["video", "영상"], ["audio", "오디오"], ["pdf", "PDF"], ["text", "텍스트"], ["link", "링크"]];
  let v = $state<AtlasView | null>(null);
  let off = $state(false);
  let text = $state("");
  let kind = $state("");
  let tag = $state("");
  let collection = $state("");
  let rating = $state(0);
  let sort = $state<"newest" | "title" | "rating">("newest");
  let wall = $state(true);
  let chosen = $state<string[]>([]);
  let newTag = $state("");
  let newCollection = $state("");
  let prefix = $state("");
  let old = $state("");
  let copy = $state(false);
  let link = $state("");
  let projects = $state<{ id: string; name: string }[]>([]);
  let turn = 0;

  const load = async () => {
    const mine = ++turn;
    try {
      const r = await call("atlas.search", { text, kinds: kind ? [kind as AtlasItem["kind"]] : [], tags: tag ? [tag] : [], collection: collection || null, project: null, minRating: rating, sort });
      if (mine === turn) { v = r; off = false; chosen = chosen.filter((id) => r.items.some((i) => i.id === id)); }
      projects = await call("projects.list", {}).then((p) => p.projects.map(({ id, name }) => ({ id, name })), () => []);
    } catch { off = true; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "atlas.changed" || type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  const one = $derived(chosen.length === 1 ? (v?.items.find((i) => i.id === chosen[0]) ?? null) : null);
  function pick(e: MouseEvent, id: string) {
    if (e.metaKey || e.ctrlKey) chosen = chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id];
    else if (e.shiftKey && chosen.length && v) {
      const at = v.items.map((i) => i.id);
      const [a, b] = [at.indexOf(chosen[0] ?? ""), at.indexOf(id)].sort((x, y) => x - y);
      chosen = at.slice(a, (b ?? 0) + 1);
    } else chosen = [id];
  }
  /** The arrows go through the wall and take along what lies between with Shift; Enter opens, Space adds or takes away. */
  function walk(e: KeyboardEvent) {
    const all = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role="option"]')], from = all.indexOf(e.target as HTMLElement), id = v?.items[from]?.id;
    if (!v || !id) return;
    const below = all.findIndex((o) => o.offsetTop > (all[0]?.offsetTop ?? 0)), wide = below < 0 ? all.length : below;
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: wide, ArrowUp: -wide }[e.key];
    if (by) {
      const to = Math.min(all.length - 1, Math.max(0, from + by)), next = v.items[to]?.id;
      all[to]?.focus();
      if (next) chosen = e.shiftKey ? [...new Set([...chosen, next])] : [next];
    } else if (e.key === "Enter") void act(() => call("atlas.open", { id, reveal: false }));
    else if (e.key === " ") chosen = chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id];
    else if (e.key === "a" && (e.metaKey || e.ctrlKey)) chosen = v.items.map((i) => i.id);
    else return;
    e.preventDefault();
  }
  const edit = (c: Omit<Parameters<typeof call<"atlas.edit">>[1], "ids">) => act(() => call("atlas.edit", { ids: [...chosen], ...c }));
  const facts = (i: AtlasItem) => [
    i.facts.width && i.facts.height ? `${i.facts.width}×${i.facts.height}` : "", i.facts.pages ? `${i.facts.pages}쪽` : "",
    i.facts.seconds ? `${Math.floor(i.facts.seconds / 60)}:${String(Math.floor(i.facts.seconds % 60)).padStart(2, "0")}` : "", i.facts.characters ? `${i.facts.characters.toLocaleString("ko-KR")}자` : "",
    i.facts.bytes ? (i.facts.bytes < 1_000_000 ? `${Math.max(1, Math.round(i.facts.bytes / 1000))}KB` : `${(i.facts.bytes / 1_000_000).toFixed(1)}MB`) : "",
  ].filter(Boolean).join(" · ");
  const added = (r: { added: number; already: number; failed: [string, string][] }) => {
    if (r.failed.length) throw new Error(`${r.added}개를 추가했습니다. ${r.failed.length}개는 읽지 못했습니다: ${r.failed.slice(0, 2).map(([n, w]) => `${n}(${w})`).join(", ")}`);
  };
</script>

{#if off}
  <Blank pic="stack" name="보관함" hue="dusk" why="사진, 영상, 문서, 링크를 한곳에 모아 봅니다. 원래 파일은 옮기지 않습니다." label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "atlas", enabled: true }); await load(); })} />
{:else if v}
  <div class="tools">
    <input type="text" bind:value={text} oninput={() => void load()} placeholder="검색" aria-label="보관함 검색" />
    <select class="btn" bind:value={kind} onchange={() => void load()} aria-label="종류"><option value="">모든 종류</option>{#each KINDS as [id, n] (id)}<option value={id}>{n}</option>{/each}</select>
    {#if v.tags.length}<select class="btn" bind:value={tag} onchange={() => void load()} aria-label="태그"><option value="">모든 태그</option>{#each v.tags as t (t)}<option value={t}>{t}</option>{/each}</select>{/if}
    {#if v.collections.length}<select class="btn" bind:value={collection} onchange={() => void load()} aria-label="모음"><option value="">모든 모음</option>{#each v.collections as t (t)}<option value={t}>{t}</option>{/each}</select>{/if}
    <select class="btn" value={String(rating)} onchange={(e) => { rating = Number(e.currentTarget.value); void load(); }} aria-label="별점"><option value="0">모든 별점</option>{#each [1, 2, 3, 4, 5] as n (n)}<option value={String(n)}>{"★".repeat(n)} 이상</option>{/each}</select>
    <select class="btn" bind:value={sort} onchange={() => void load()} aria-label="정렬"><option value="newest">최근 추가순</option><option value="title">이름순</option><option value="rating">별점순</option></select>
    <button class="btn" type="button" onclick={() => (wall = !wall)}>{wall ? "목록으로 보기" : "이미지로 보기"}</button>
  </div>
  <div class="split">
    <div class={{ wall, list: !wall }} role="listbox" tabindex="-1" aria-label="자료" aria-multiselectable="true" onkeydown={walk}>
      {#each v.items as i (i.id)}
        <button type="button" role="option" tabindex={i.id === (chosen.at(-1) ?? v.items[0]?.id) ? 0 : -1} aria-selected={chosen.includes(i.id)} class={{ gone: i.state === "missing" }} onclick={(e) => pick(e, i.id)} ondblclick={() => act(() => call("atlas.open", { id: i.id, reveal: false }))}>
          {#if i.folder}<span class="folder" aria-hidden="true"><Pix name="layouts" size={30} /></span>{:else}<Thumb item={i} side={wall ? 260 : 64} />{/if}<span class="name">{i.title}</span>
          {#if !wall}<span class="dim">{facts(i)}</span>{/if}
          {#if i.rating || i.state !== "ok"}<small>{#if i.rating}<span role="img" aria-label={`별 ${i.rating}개`}>{"★".repeat(i.rating)}</span>{/if}{i.state === "missing" ? " 파일을 찾을 수 없음" : i.state === "changed" ? " 파일이 바뀜" : ""}</small>{/if}
        </button>
      {:else}<div class="none"><Blank pic="stack" name={v.total ? "검색 결과가 없습니다" : "보관한 자료가 없습니다"} hue="dusk" /></div>{/each}
    </div>
    {#if chosen.length}
      <aside class="group">
        {#if one}
          <input type="text" value={one.title} aria-label="제목" onchange={(e) => edit({ title: e.currentTarget.value })} />
          <p class="dim">{one.original ? "원본 "+one.original+" · ":""}{one.path?.split(/[\\/]/).at(-2)??""} {facts(one) || (one.link ?? "")}</p>
          {#if one.state === "changed"}<p>파일 내용이 바뀌었습니다 <button class="btn" type="button" onclick={() => act(() => call("atlas.refresh", { id: one.id }))}>새로 고침</button></p>{/if}
          <textarea value={one.note} placeholder="메모" aria-label="메모" onchange={(e) => edit({ note: e.currentTarget.value })}></textarea>
        {:else}<b>{chosen.length}개 선택됨</b>{/if}
        <div class="line" role="group" aria-label="별점">{#each [1, 2, 3, 4, 5] as n (n)}<button class="star" type="button" aria-label={`별 ${n}개`} aria-pressed={(one?.rating ?? 0) >= n} onclick={() => edit({ rating: one?.rating === n ? 0 : n })}>{(one?.rating ?? 0) >= n ? "★" : "☆"}</button>{/each}</div>
        <div class="chips">{#each one?.tags ?? [] as t (t)}<button class="btn" type="button" aria-label={`${t} 태그 삭제`} onclick={() => edit({ removeTags: [t] })}>{t} <Pix name="close" size={9} /></button>{/each}</div>
        <form class="line" onsubmit={(e) => { e.preventDefault(); void edit({ addTags: newTag.split(",") }); newTag = ""; }}><input type="text" bind:value={newTag} placeholder="태그 추가" aria-label="태그 추가" /></form>
        <div class="chips">{#each one?.collections ?? [] as t (t)}<button class="btn" type="button" aria-label={`${t} 모음에서 제거`} onclick={() => edit({ removeCollections: [t] })}>{t} <Pix name="close" size={9} /></button>{/each}</div>
        <form class="line" onsubmit={(e) => { e.preventDefault(); void edit({ addCollections: [newCollection] }); newCollection = ""; }}><input type="text" bind:value={newCollection} placeholder="모음에 추가" aria-label="모음에 추가" /></form>
        {#if projects.length}<select class="btn" value="" aria-label="프로젝트에 추가" onchange={(e) => { const id = e.currentTarget.value; e.currentTarget.value = ""; if (id) void edit(one?.projectIds.includes(id) ? { removeProjects: [id] } : { addProjects: [id] }); }}><option value="">프로젝트에 추가…</option>{#each projects as p (p.id)}<option value={p.id}>{one?.projectIds.includes(p.id) ? "✓ " : ""}{p.name}</option>{/each}</select>{/if}
        {#if one}<div class="line"><button class="btn" type="button" disabled={one.state === "missing"} onclick={() => act(() => call("atlas.open", { id: one.id, reveal: false }))}>열기</button>{#if one.kind !== "link"}<button class="btn" type="button" disabled={one.state === "missing"} onclick={() => act(() => call("atlas.open", { id: one.id, reveal: true }))}>폴더에서 보기</button>{/if}</div>{/if}
<button class="btn" type="button" onclick={()=>act(()=>call("atlas.files",{ids:chosen}),"")}>파일 변환</button>
 <input type="text" placeholder="새 이름 앞에 붙일 글자" aria-label="새 이름 앞에 붙일 글자" bind:value={prefix}/>
 <button type="button" class="btn" disabled={!prefix.trim()} onclick={()=>act(async()=>{
 const list=v?.items.filter(i=>chosen.includes(i.id))??[];
 if(list.some(i=>i.folder||!i.path||i.state!=="ok"))throw new Error("폴더, 링크, 없어지거나 바뀐 파일은 빼고 선택하세요.");
 const pairs=list.map(i=>({from:i.path!,to:prefix+i.path!.split(/[\\/]/).at(-1)}));
 for(const pair of pairs){const r=await call("flow.rename",{...pair,copy:true});if(!r.done)throw new Error(r.failed[0]?.[1]??"이름을 바꾸지 못했습니다.")}
 await load();return `사본 ${pairs.length}개를 원본 옆에 만들었습니다`;
 })}>사본 만들기</button>
        <button class="btn" type="button" onclick={() => act(() => call("atlas.remove", { ids: [...chosen] }), "보관함에서 삭제했습니다. 원래 파일은 그대로 있습니다.")}>보관함에서 삭제</button>
      </aside>
    {/if}
  </div>
  <div class="group">
    <div class="row wrap"><b class="grow">추가</b>
      <button class="btn" type="button" onclick={() => act(async () => added(await call("atlas.add", { copy })))}>파일…</button><button class="btn" type="button" onclick={() => act(async () => added(await call("atlas.folder", {})))}>폴더…</button>
      <form class="line" onsubmit={(e) => { e.preventDefault(); void act(async () => { const url = /^https?:/.test(link) ? link.trim() : `https://${link.trim()}`; await call("atlas.add_link", { url, title: new URL(url).host + new URL(url).pathname.replace(/\/$/, "") }); link = ""; }); }}><input type="text" bind:value={link} placeholder="링크 주소" aria-label="링크 주소" /><button class="btn" type="submit" disabled={!link.trim()}>링크 추가</button></form></div>
    <div class="row"><span class="grow">복사본 저장<span class="why">끄면 파일의 위치만 저장합니다.</span></span><Switch checked={copy} label="복사본 저장" onchange={(v) => (copy = v)} /></div>
    <details class="row"><summary>관리</summary>
    <div class="row wrap"><span class="grow">위치가 바뀐 파일 찾기</span><button class="btn" type="button" onclick={() => act(async () => { const r = await call("atlas.find_moved", {}); return r.missing ? `없어진 파일 ${r.missing}개 중 ${r.found}개를 찾았습니다` : "없어진 파일이 없습니다"; })}>찾기</button></div>
    <div class="row wrap"><span class="grow">폴더 위치 변경</span><input type="text" bind:value={old} placeholder="이전 폴더 경로" aria-label="이전 폴더 경로" /><button class="btn" type="button" disabled={!old.trim()} onclick={() => act(async () => { const n = await call("atlas.remap", { old: old.trim() }); await load(); return `자료 ${n}개의 위치를 바꿨습니다`; })}>새 폴더…</button></div>
    <div class="row wrap"><span class="grow">{v.total ? `자료 ${v.found}개${v.found > v.items.length ? ` 중 ${v.items.length}개 표시` : ""}` : "내보내기"}</span><button class="btn" type="button" disabled={!v.total} onclick={() => act(() => call("atlas.export", { ids: [...chosen], sheet: false }))}>목록 저장</button><button class="btn" type="button" disabled={!v.total} onclick={() => act(() => call("atlas.export", { ids: [...chosen], sheet: true }))}>이미지 한 장으로 저장</button></div>
    </details>
  </div>
{/if}

<style>
  .grow { flex: 1; }
  .tools { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 0 12px; }
  .split { display: flex; gap: 14px; margin-bottom: 14px; }
  .none { grid-column: 1 / -1; } .folder { display: grid; place-items: center; aspect-ratio: 1.3; border-radius: 10px; background: var(--entry); }
  .row.wrap { flex-wrap: wrap; } details[open] { display: block; } details .row { padding: 8px 0; } .row input[type="text"] { width: 190px; }
  .wall { display: grid; flex: 1; grid-template-columns: repeat(auto-fill, minmax(128px, 1fr)); align-content: start; gap: 10px; }
  .list { display: grid; flex: 1; align-content: start; }
  .wall button, .list button { min-width: 0; padding: 6px; border: 0; border-radius: 16px; background: none; text-align: left; content-visibility: auto; contain-intrinsic-size: auto 150px; }
  .list button { display: grid; grid-template-columns: 44px 1fr auto auto; align-items: center; gap: 10px; contain-intrinsic-size: auto 48px; }
  [role="option"]:hover { background: var(--hover); }
  [role="option"][aria-selected="true"] { background: var(--hover); box-shadow: inset 0 0 0 2px var(--focus); }
  .gone { opacity: 0.5; }
  .name { display: block; overflow: hidden; font-size: 12.5px; text-overflow: ellipsis; white-space: nowrap; }
  small { color: var(--dim); font-size: 11.5px; }
  aside { display: grid; flex: none; align-content: start; gap: 9px; width: 210px; padding: 12px; }
  input[type="text"] { width: 100%; }
  .tools input { width: 150px; }
  textarea { height: 64px; }
  .line { display: flex; align-items: center; gap: 6px; }
  .chips { display: flex; flex-wrap: wrap; gap: 5px; }
  .star { padding: 0 2px; border: 0; background: none; color: var(--dim); font-size: 18px; }
  .star[aria-pressed="true"] { color: var(--wait); }
</style>
