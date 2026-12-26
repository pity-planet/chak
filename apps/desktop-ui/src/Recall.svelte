<script lang="ts">
  /** The memory: search, use, forget. What may be remembered at all is chosen in the settings. */
  import Pix from "./look/Pix.svelte";
  import Blank from "./look/Blank.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type RecallItem, type RecallState } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";

  let { act, onset }: { act: (work: () => Promise<string | void>) => Promise<void>; /** Opens the settings of this page. */ onset: () => void } = $props();
  let s = $state<RecallState | null>(null);
  let off = $state(false);
  let issue = $state("");
  let items = $state<RecallItem[]>([]);
  let project=$state("");let projects=$state<{id:string;name:string}[]>([]);let query = $state("");
  let kind = $state<RecallItem["kind"] | "">("");
  let days = $state("");
let shot=$state<{id:number;image:string}|null>(null);let taking=$state(false);let closed=false;
 const capture=()=>act(async()=>{if(taking||shot)return;taking=true;try{
 const result=await call("recall.capture",{});
 if(closed){await call("recall.capture_decide",{id:result.id,save:false});return}
 shot=result;
 }finally{taking=false}});
 const decide=(save:boolean)=>act(async()=>{if(!shot)return;const id=shot.id;shot=null;if(await call("recall.capture_decide",{id,save}))return "스크린샷을 저장했습니다."});
  let turn = 0;

  const search = async () => find(false);const find=async(vector:boolean)=>{
    const mine = ++turn;
    const found = await call("recall.search", { vector,project:project||null, query, kind: kind || null, days: days ? Number(days) : null, limit: 60 });
    if (mine === turn) items = found;
  };
  const load = async () => {
    try { s = await call("recall.status", {}); off = false; issue = ""; await search(); }
    catch (error) { off = true; issue = error instanceof Error ? error.message : "복사 기록을 불러오지 못했습니다."; }
  };
  onMount(() => {
    void call("projects.list",{}).then(p=>projects=p.projects,()=>{});void load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "recall.changed" || type === "modules.changed" || type === "app.paused" || (type === "slide.visibility" && (payload as { visible: boolean }).visible)) void load();
    }, () => void load());
    return () => {closed=true;if(shot)void call("recall.capture_decide",{id:shot.id,save:false}).catch(()=>{});void stop.then((f)=>f())};
  });
  const use = (i: RecallItem, open: boolean) => act(async () => { await call("recall.use", { id: i.id, open }); return open ? undefined : "복사했습니다."; });
  const when = (at: number) => { const d = new Date(at * 1000); return d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" }) : d.toLocaleDateString("ko-KR", { month: "long", day: "numeric" }); };
</script>

<svelte:window onkeydown={e=>{if(s&&!off&&e.isTrusted&&!e.repeat&&e.metaKey&&e.shiftKey&&e.code==="KeyS"){e.preventDefault();void capture()}}}/>
{#if off}
  {#if issue}<p class="dim">{issue}</p>{/if}
  <Blank pic="recall" name="복사 기록" hue="dusk" note="복사한 내용을 이 컴퓨터에만 저장합니다" label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "recall", enabled: true }); await load(); })} />
{:else if s}
  <input type="text" bind:value={query} oninput={() => void act(search)} placeholder="검색" aria-label="복사 기록 검색" spellcheck="false" />
  <div class="line tools">
    {#if projects.length}<select class="btn" bind:value={project} onchange={()=>void act(search)} aria-label="프로젝트"><option value="">모든 프로젝트</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}
<select class="btn" bind:value={kind} onchange={() => void act(search)} aria-label="종류"><option value="">모든 종류</option><option value="text">텍스트</option><option value="link">링크</option><option value="file">파일</option></select>
    <select class="btn" bind:value={days} onchange={() => void act(search)} aria-label="기간"><option value="">전체 기간</option><option value="1">최근 1일</option><option value="7">최근 7일</option><option value="30">최근 30일</option></select>
    {#if query.trim()}<button class="btn" type="button" onclick={()=>act(()=>find(true))}>비슷한 내용도 찾기</button>{/if}
    <button class="btn" type="button" disabled={taking||!!shot} aria-keyshortcuts="Meta+Shift+S" onclick={capture}>스크린샷</button>
    <button class="btn" type="button" aria-label="복사 기록 설정" title="설정" onclick={onset}><Pix name="settings" size={13} /></button>
  </div>
 {#if shot}<section class="group pad"><img src={shot.image} alt="저장하기 전 스크린샷" width="100%"/><div class="line"><button class="btn" type="button" data-esc onclick={()=>decide(false)}>삭제</button><button class="btn strong" type="button" onclick={()=>decide(true)}>저장</button></div></section>{/if}
  {#if items.length}
    <section class="group list">
      {#each items as i (i.id)}
        <div class="item">
          <button class="main" type="button" data-item title="누르면 복사합니다" onclick={() => use(i, false)}>{#if i.source}<AppIcon id={i.source} name="" size={20} />{:else}<span class="kind" aria-hidden="true">{i.kind === "file" ? "▤" : "·"}</span>{/if}<span class="grow">{i.text}<small>{when(i.at)} {i.reason??""}{i.kind === "file" ? (i.missing ? " · 파일을 찾을 수 없음" : " · 파일") : i.kind === "link" ? " · 링크" : i.length > 140 ? ` · ${i.length}자` : ""}</small></span></button>
          {#if projects.length}<select class="btn of" aria-label="프로젝트 지정" value={i.project??""} onchange={e=>{const project=e.currentTarget.value||null;void act(async()=>{await call("recall.project",{id:i.id,project});await search()})}}><option value="">프로젝트 없음</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}
{#if i.kind !== "text"}<button class="x" type="button" disabled={i.missing} aria-label={i.kind === "file" ? "폴더에서 보기" : "링크 열기"} onclick={() => use(i, true)}><Pix name="out" size={11} /></button>{/if}
          <button class="x" type="button" aria-label="이 기록 삭제" onclick={() => act(async () => { await call("recall.delete", { id: i.id }); })}><Pix name="close" size={9} /></button>
        </div>
      {/each}
    </section>
  {:else}<Blank pic="recall" name={query ? "검색 결과가 없습니다" : s.prefs.clipboard ? "아직 복사한 내용이 없습니다" : "저장이 꺼져 있습니다"} hue="dusk" why="비밀번호처럼 보이는 내용은 저장하지 않습니다." {...!query && !s.prefs.clipboard ? { label: "설정", onclick: onset } : {}} />{/if}
{/if}

<style>
  /* Which project it belongs to shows on the line that is pointed at. */
  .of { max-width: 110px; } .item:not(:hover, :focus-within) .of { position: absolute; opacity: 0; pointer-events: none; }
  .pad { display: grid; gap: 10px; margin: 8px 0; padding: 12px; }
  .line { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  input[type="text"] { width: 100%; height: 40px; margin-bottom: 8px; padding: 0 16px; border-radius: 20px; }
  .tools { flex-wrap: wrap; gap: 6px; margin-bottom: 10px; } .list { margin-top: 8px; overflow: hidden; }
  .item { position: relative; display: flex; align-items: center; padding-right: 6px; }
  .item + .item { border-top: 1px solid var(--line); }
  .main { display: flex; flex: 1; align-items: center; gap: 10px; min-width: 0; padding: 7px 4px 7px 12px; border: 0; background: none; text-align: left; }
  .main:hover { background: var(--hover); }
  .main .grow { overflow: hidden; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 4; line-clamp: 4; }
  .kind { width: 20px; color: var(--dim); text-align: center; }
  small { display: block; color: var(--dim); font-size: 12px; }
</style>
