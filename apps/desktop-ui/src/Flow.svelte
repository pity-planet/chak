<script lang="ts">
  /** Rules for files: write, look at what would happen, do it, take it back. */
  import Blank from "./look/Blank.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type FlowAction, type FlowBatch, type FlowCondition, type FlowRule, type FlowStep } from "./lib/api";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";
  import Twice from "./lib/Twice.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  type Folder = { path: string; name: string };
  let schedule=$state("");let at=$state("09:00");let rules = $state<FlowRule[]>([]);
  let history = $state<FlowBatch[]>([]);
  let off = $state(false);
  let busy=$state(false);let edit = $state<{ id: string | null; name: string; folder: Folder | null; mime:string;ocr:string;min?:number;max?:number;exts: string; contains: string; kind: string; days: string; wrong: boolean; tag:string;what: "archive"|"tag"|"move" | "copy" | "rename" | "convert"; format: "jpeg" | "png" | "webp"; target: Folder | null; template: string } | null>(null);
  let preview = $state<{ id: string; name: string; steps: FlowStep[]; files: string[] } | null>(null);
  let similar=$state<string[][]|null>(null);let groups = $state<{ size: number; files: (Folder & { folder: string })[] }[] | null>(null);
  let trash = $state<string[]>([]);
  let names = $state<{ from: string; name: string; to: string | null }[]>([]);

  const load = async () => {
    try { [rules, history] = await Promise.all([call("flow.rules", {}), call("flow.history", {})]); off = false; } catch { off = true; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "flow.changed" || type === "flow.ran" || type === "modules.changed") void load(); }, () => void load());
    const timer=setInterval(()=>{if(rules.some(r=>r.rule.on)&&!document.hidden)void load()},20000);return () => {clearInterval(timer);void stop.then((f) => f());};
  });
  const KIND: Record<string, string> = { image: "사진", pdf: "PDF", media: "영상·오디오", text: "텍스트" };
  const say = (c: FlowCondition): string => {
    if (typeof c === "string") return "확장자가 실제 형식과 다름";
    if("mime" in c)return `형식 ${c.mime.split("/").at(-1)}`;if("ocr_contains" in c)return `사진 속 글자에 “${c.ocr_contains}” 포함`;if ("extension" in c) return `확장자 ${c.extension.join(", ")}`;
    if ("name_contains" in c) return `이름에 “${c.name_contains}” 포함`;
    if ("kind" in c) return `종류 ${KIND[c.kind] ?? c.kind}`;
    if ("older_than_days" in c) return `${c.older_than_days}일 넘게 수정하지 않음`;
    return "larger_than" in c ? `${size(c.larger_than)}보다 큼` : `${size(c.smaller_than)}보다 작음`;
  };
  const does = (r: FlowRule): string => r.rule.action==="archive"?"TAR 파일로 보관하기":"tag" in r.rule.action?`“${r.rule.action.tag.label}” 태그 붙이기`:"move_to" in r.rule.action ? `“${r.targetName}” 폴더로 옮기기` : "copy_to" in r.rule.action ? `“${r.targetName}” 폴더로 복사하기` : "convert_to" in r.rule.action ? `${r.rule.action.convert_to.format.toUpperCase()} 사본 만들기` : "이름 바꾸기";
  const fresh = () => { edit = { id: null, name: "", folder: null, mime:"",ocr:"",exts: "", contains: "", kind: "", days: "", wrong: false, tag:"",what: "move", target: null, template: "{date} {name}.{ext}", format: "jpeg" }; };
  function change(r:FlowRule){
 const {id,name,folder,conditions,action:a}=r.rule;
 const kinds=conditions.map(c=>typeof c==="string"?c:Object.keys(c)[0]);
 if(new Set(kinds).size!==conditions.length)throw new Error("같은 종류의 조건이 여러 개라 여기서는 편집할 수 없습니다.");
 fresh();if(!edit)return;
 Object.assign(edit,{id,name,folder:{name:r.folderName,path:folder}});
 for(const c of conditions){
 if(typeof c==="string")edit.wrong=true;
 else if("mime" in c)edit.mime=c.mime;
 else if("ocr_contains" in c)edit.ocr=c.ocr_contains;
 else if("kind" in c)edit.kind=c.kind;
 else if("extension" in c)edit.exts=c.extension.join(", ");
 else if("name_contains" in c)edit.contains=c.name_contains;
 else if("older_than_days" in c)edit.days=String(c.older_than_days);
 else if("larger_than" in c)edit.min=c.larger_than;
 else edit.max=c.smaller_than;
 }
 if(a==="archive")edit.what="archive";else if("tag" in a){edit.what="tag";edit.tag=a.tag.label}else if("rename" in a){edit.what="rename";edit.template=a.rename.template}
 else if("convert_to" in a){edit.what="convert";edit.format=a.convert_to.format}
 else {edit.what="move_to" in a?"move":"copy";edit.target={name:r.targetName??"",path:"move_to" in a?a.move_to.folder:a.copy_to.folder}}
 preview=null;
 }
 const pick = (into: "folder" | "target") => act(async () => { const f = await call("flow.pick_folder", {}); if (f && edit) edit[into] = f; });
  const save = () => act(async () => {
    if (!edit?.folder) throw new Error("정리할 폴더를 선택하세요.");
    const conditions: FlowCondition[] = [];
    const exts = edit.exts.split(/[\s,]+/).filter(Boolean);
    if (exts.length) conditions.push({ extension: exts });
    if (edit.contains.trim()) conditions.push({ name_contains: edit.contains.trim() });
    if(edit.min!=null)conditions.push({larger_than:edit.min});
 if(edit.max!=null)conditions.push({smaller_than:edit.max});
 if(edit.mime.trim())conditions.push({mime:edit.mime.trim()});
 if(edit.ocr.trim())conditions.push({ocr_contains:edit.ocr.trim()});
 if (edit.kind) conditions.push({ kind: edit.kind });
    if (Number(edit.days) > 0) conditions.push({ older_than_days: Number(edit.days) });
    if (edit.wrong) conditions.push("wrong_extension");
    if ((edit.what === "move" || edit.what === "copy") && !edit.target) throw new Error("파일을 옮기거나 복사할 폴더를 선택하세요.");
    const to = edit.target?.path ?? "";
    const action: FlowAction = edit.what==="archive"?"archive":edit.what==="tag"?{tag:{label:edit.tag}}: edit.what === "convert" ? { convert_to: { format: edit.format } } : edit.what === "rename" ? { rename: { template: edit.template } } : edit.what === "move" ? { move_to: { folder: to } } : { copy_to: { folder: to } };
    const id = await call("flow.save", { id: edit.id, name: edit.name, folder: edit.folder.path, conditions, action });
    const name = edit.name;
    edit = null;
    await load();
    await look(id, name);
  });
  async function look(id: string, name: string) {
    const steps = await call("flow.preview", { id });
    preview = { id, name, steps, files: steps.filter((s) => !s.problem).map((s) => s.from) };
  }
  const result = (r: { done: number; failed: [string, string][] }) => { if (r.failed.length) throw new Error(`${r.done}개를 정리했습니다. ${r.failed.length}개는 정리하지 못했습니다: ${r.failed.slice(0, 2).map(([n, w]) => `${n}(${w})`).join(", ")}`); };
  const size = (b: number) => (b < 1_000_000 ? `${Math.max(1, Math.round(b / 1000))}KB` : `${(b / 1_000_000).toFixed(1)}MB`);
</script>

{#if off}
  <Blank pic="list" name="폴더 자동 정리" hue="lime" why="규칙에 맞는 파일을 정해 둔 폴더로 옮깁니다. 언제든지 되돌릴 수 있습니다." label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "flow", enabled: true }); await load(); })} />
{:else}
  {#if preview}
    <div class="group pad">
      <b>“{preview.name}” 규칙으로 정리할 파일</b>
      {#if preview.steps.length}
        <div class="steps">{#each preview.steps as s (s.from)}<label><input type="checkbox" disabled={!!s.problem} checked={preview.files.includes(s.from)} onchange={() => { if (preview) preview.files = preview.files.includes(s.from) ? preview.files.filter((f) => f !== s.from) : [...preview.files, s.from]; }} /><span>{s.name}</span><span class="dim">→</span><span>{s.folder}/{s.to}{#if s.problem}<br /><span class="bad">{s.problem}</span>{/if}</span></label>{/each}</div>
      {:else}<p class="dim">조건에 맞는 파일이 없습니다</p>{/if}
      <div class="line"><button class="btn strong" type="button" disabled={busy||!preview.files.length} onclick={() => act(async () => { if (!preview) return; busy=true;try{const r = await call("flow.run", { id: preview.id, files: preview.files,expected:preview.steps }); preview = null; await load(); result(r);if(r.skipped)throw new Error("중지했습니다. "+r.skipped+"개는 정리하지 않았습니다.");}finally{busy=false} })}>{preview.files.length}개 정리</button>{#if busy}<button type="button" class="btn" onclick={()=>act(()=>call("flow.cancel",{id:preview?.id??""}))}>중지</button>{/if}<button class="btn" type="button" data-esc disabled={busy} onclick={() => (preview = null)}>닫기</button></div>
    </div>
  {/if}
  {#if edit}
    <div class="group pad">
      <input type="text" bind:value={edit.name} maxlength="80" placeholder="규칙 이름 (예: 영수증 모으기)" aria-label="규칙 이름" />
      <div class="line"><span class="what">정리할 폴더</span><button class="btn" type="button" onclick={() => pick("folder")}>{edit.folder?.name ?? "선택…"}</button></div>
      <h2>조건</h2>
 <label class="line"><span class="what">사진 속 글자</span><input type="text" bind:value={edit.ocr}/></label>
 <label class="line"><span class="what">최소 크기</span><input type="number" min="0" step="0.1" value={edit.min == null ? null : edit.min / 1e6} onchange={(e) => { const n = e.currentTarget.valueAsNumber; if (edit) { if (Number.isFinite(n)) edit.min = Math.round(n * 1e6); else delete edit.min; } }} /><span class="dim">MB</span></label>
 <label class="line"><span class="what">최대 크기</span><input type="number" min="0" step="0.1" value={edit.max == null ? null : edit.max / 1e6} onchange={(e) => { const n = e.currentTarget.valueAsNumber; if (edit) { if (Number.isFinite(n)) edit.max = Math.round(n * 1e6); else delete edit.max; } }} /><span class="dim">MB</span></label>
      <label class="line"><span class="what">확장자</span><input type="text" bind:value={edit.exts} placeholder="pdf, jpg" /></label>
      <label class="line"><span class="what">이름에 포함된 글자</span><input type="text" bind:value={edit.contains} placeholder="영수증" /></label>
      <label class="line"><span class="what">종류</span><select class="btn" bind:value={edit.kind}><option value="">모든 종류</option>{#each Object.entries(KIND) as [id, n] (id)}<option value={id}>{n}</option>{/each}</select></label>
      <label class="line"><span class="what">수정하지 않은 일수</span><input type="number" min="0" max="3650" bind:value={edit.days} /></label>
      <label class="line"><input type="checkbox" bind:checked={edit.wrong} /> 확장자가 실제 형식과 다른 파일</label>
      <h2>작업</h2>
      <div class="line"><select class="btn" bind:value={edit.what} aria-label="작업"><option value="archive">TAR 파일로 보관하기</option><option value="tag">태그 붙이기</option><option value="move">옮기기</option><option value="copy">복사하기</option><option value="rename">이름 바꾸기</option><option value="convert">다른 형식의 사본 만들기</option></select>
        {#if edit.what==="tag"}<input type="text" placeholder="태그" aria-label="태그" bind:value={edit.tag}/>{:else if edit.what==="archive"}{:else if edit.what === "rename"}<input type="text" bind:value={edit.template} aria-label="새 이름" />{#each [["{date}", "날짜"], ["{name}", "이름"], ["{n}", "번호"], ["{ext}", "확장자"]] as const as [mark, word] (mark)}<button class="btn" type="button" onclick={() => { if (edit) edit.template += mark; }}>{word}</button>{/each}{:else if edit.what === "convert"}<select class="btn" bind:value={edit.format} aria-label="새 형식"><option value="jpeg">JPEG</option><option value="png">PNG</option><option value="webp">WebP</option></select>{:else}<button class="btn" type="button" onclick={() => pick("target")}>{edit.target?.name ?? "폴더 선택…"}</button>{/if}</div>
      <div class="line"><button class="btn strong" type="button" onclick={save}>미리보기</button><button class="btn" type="button" data-esc onclick={() => (edit = null)}>취소</button></div>
    </div>
  {:else}
    <div class="group">
      {#each rules as r (r.rule.id)}
        <div class="row"><span class="grow">{r.rule.name}<span class="note">{r.folderName} · {r.rule.conditions.map(say).join(", ")} → {does(r)}</span></span>
          <button class="btn" type="button" onclick={()=>act(async()=>change(r))}>편집</button>{#if !r.folderExists}<State tone="bad" text="폴더를 찾을 수 없음" />{:else if r.rule.on}<State tone={r.watching ? "good" : "wait"} text={r.watching ? "작동 중" : r.watchError??"멈춤"} />{/if}
          <button class="btn" type="button" onclick={() => act(() => look(r.rule.id, r.rule.name))}>미리보기</button>
          <Twice label="삭제" ask="정말 삭제할까요?" name={r.rule.name} onclick={() => act(async () => { await call("flow.delete", { id: r.rule.id }); await load(); })} />
<button type="button" class="btn" onclick={()=>schedule=schedule===r.rule.id?"":r.rule.id}>예약</button>
 {#if schedule===r.rule.id}<input type="time" aria-label="매일 실행할 시간" bind:value={at}/><button type="button" class="btn" disabled={!at} onclick={()=>act(async()=>{
 const id=await call("workflow.save",{id:null,name:r.rule.name,trigger:{kind:"daily",hour:Number(at.slice(0,2)),minute:Number(at.slice(3)),weekdays:Array(7).fill(true)},nodes:[{id:"s0",after:[],work:{kind:"do",action:"files.tidy",args:{rule:r.rule.id}}}]});
 await call("workflow.enable",{id,on:true});schedule="";
 },"예약했습니다. 매일 그 시간에 먼저 확인을 받고 정리합니다.")}>매일 예약 추가</button>{/if}
          <Switch checked={r.rule.on} label={`${r.rule.name} 자동 정리`} onchange={(on) => act(async () => { try { await call("flow.enable", { id: r.rule.id, on }); } finally { await load(); } }, "")} /></div>
      {/each}
      <div class="row"><button class="btn" type="button" onclick={fresh}>규칙 추가</button><button class="btn" type="button" onclick={() => act(async () => { groups = await call("flow.duplicates", {}); trash = []; })}>중복 파일 찾기</button><button class="btn" type="button" onclick={()=>act(async()=>{similar=await call("flow.similar",{})})}>비슷한 사진 찾기</button><button class="btn" type="button" onclick={() => act(async () => { names = await call("flow.names", {}); })}>파일 이름 추천</button></div>
    </div>
  {/if}
  {#if names.length}
    <h2>추천 이름</h2>
    <div class="group">{#each names as n, i (n.from)}<div class="row"><span class="what">{n.name}</span>{#if n.to !== null}<input type="text" bind:value={n.to} aria-label={`${n.name}의 새 이름`} /><button class="btn" type="button" onclick={() => act(async () => { result(await call("flow.rename", { from: n.from, to: n.to ?? "" })); names = names.filter((_, k) => k !== i); await load(); }, "이름을 바꿨습니다.")}>바꾸기</button>{:else}<span class="dim grow">내용을 읽을 수 없어 추천하지 못했습니다</span>{/if}</div>{/each}
      <div class="row"><button class="btn" type="button" data-esc onclick={() => (names = [])}>닫기</button></div></div>
  {/if}
  {#if similar}<div class="group">{#each similar as paths}<div class="row">{paths.map((p) => p.split(/[\\/]/).at(-1)).join(", ")}</div>{:else}<div class="row dim">비슷한 사진이 없습니다</div>{/each}<button class="btn" type="button" data-esc onclick={()=>similar=null}>닫기</button></div>{/if}
 {#if groups}
    <h2>중복 파일</h2>
    <div class="group">
      {#each groups as g, i (i)}<div class="row block"><span class="dim">{size(g.size)} · {g.files.length}개</span>{#each g.files as f (f.path)}<label class="line"><input type="checkbox" checked={trash.includes(f.path)} disabled={!trash.includes(f.path) && g.files.filter((x) => trash.includes(x.path)).length >= g.files.length - 1} onchange={() => (trash = trash.includes(f.path) ? trash.filter((x) => x !== f.path) : [...trash, f.path])} />{f.name} <span class="dim">{f.folder}</span></label>{/each}</div>
      {:else}<div class="row"><span class="dim">중복 파일이 없습니다</span></div>{/each}
      <div class="row"><button class="btn" type="button" disabled={!trash.length} onclick={() => act(async () => { const r = await call("flow.trash", { files: trash }); groups = null; result({ done: r.trashed, failed: r.failed }); }, "휴지통으로 옮겼습니다.")}>선택한 {trash.length}개를 휴지통으로 이동</button><button class="btn" type="button" data-esc onclick={() => (groups = null)}>닫기</button></div>
    </div>
  {/if}
  {#if history.length}
    <h2>최근 작업</h2>
    <div class="group">{#each history.slice(0, 12) as b (b.batch)}<div class="row"><span class="grow">{b.rule}<span class="note">{new Date(b.at).toLocaleString("ko-KR", { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" })} · {b.done + b.undone}개{b.undone ? ` 중 ${b.undone}개 되돌렸음` : ""}</span></span>{#if b.failure}<span class="dim">{b.failure}</span><button class="btn" type="button" onclick={()=>act(async()=>{preview=await call("flow.retry",{batch:b.batch})})}>다시 시도</button>{/if}{#if b.done}<button class="btn" type="button" onclick={() => act(async () => { const r = await call("flow.undo", { batch: b.batch }); await load(); if (r.failed.length) throw new Error(`${r.restored}개를 되돌렸습니다. ${r.failed.length}개는 파일이 바뀌었거나 같은 이름의 파일이 있어 되돌리지 못했습니다.`); }, "되돌렸습니다.")}>되돌리기</button>{/if}</div>{/each}</div>
  {/if}
{/if}

<style>
  .grow { flex: 1; }
  .pad { display: grid; gap: 10px; margin-bottom: 14px; padding: 14px; }
  .pad h2 { margin: 6px 0 0; }
  .line { display: flex; align-items: center; gap: 8px; }
  .what { min-width: 120px; }
  .block { display: grid; gap: 4px; }
  input[type="text"], input[type="number"] { flex: 1; }
  .steps { display: grid; gap: 2px; max-height: 260px; overflow-y: auto; }
  .steps label { display: grid; grid-template-columns: auto 1fr auto 1.3fr; align-items: center; gap: 8px; min-height: 28px; overflow-wrap: anywhere; }
  .bad { color: var(--bad); }
</style>
