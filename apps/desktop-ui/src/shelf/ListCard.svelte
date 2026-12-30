<script lang="ts">
  import { onMount, tick } from "svelte";
  import { call, subscribe, type Project, type WorkflowRow } from "../lib/api";
  import { manual, availableSteps, type ListTile } from "./tiles";
  let { tile }: { tile: ListTile } = $props();
  let files = $state<{path:string; image:string|null}[]>([]);
  let projects = $state<Project[]>([]), workflows = $state<WorkflowRow[]>([]);
  let limited = false, busy = $state(false), message = $state("불러오는 중");
  let list: HTMLDivElement;
  const shots = $derived(tile === "shots");

  async function perform(work: () => Promise<string>) {
    if (busy) return;
    busy = true;
    message = "";
    try { message = await work(); }
    catch (e) { message = e instanceof Error ? e.message : "다시 시도해 주세요."; }
    finally { busy = false; }
  }
  async function loadFiles() {
    files = await call("tray.list", { shots });
    return files.length ? "" : shots ? "스크린샷 없음" : "파일 타일에 놓으세요";
  }
  onMount(() => {
    void perform(async () => {
      if (tile === "projects") {
        const state = await call("projects.list", {});
        limited = !!state.snapshotReason;
        projects = state.projects.filter(p => !p.archived);
        return projects.length ? "" : "프로젝트 없음";
      }
      if (tile === "runs") {
        workflows = (await call("workflow.list", {})).workflows.filter(manual);
        return workflows.length ? "" : "수동 실행 없음";
      }
      return loadFiles();
    }).then(() => tick()).then(() => list?.querySelector("button")?.focus());
    if (tile === "runs") {
      const off = subscribe(e => {
        if (e.type !== "workflow.changed" && e.type !== "workflow.ran") return;
        const change = e.payload as {id:string; running?:boolean};
        const row = workflows.find(w => w.workflow.id === change.id);
        if (row && e.type === "workflow.ran") row.running = false;
        else if (row && typeof change.running === "boolean") row.running = change.running;
      }, () => {});
      return () => void off.then(f => f());
    }
    if (tile !== "files") return;
    const off = subscribe(e => { if (e.type === "tray.changed") void perform(loadFiles); }, () => void perform(loadFiles));
    return () => void off.then(f => f());
  });
  function openProject(p: Project) {
    return perform(async () => {
      const plan = await call("projects.plan", { id:p.id });
      const chosen = availableSteps(plan.steps, p.refs, limited);
      if (!chosen.length) return "열 수 있는 항목 없음";
      const report = await call("projects.restore", { id:p.id, chosen, windows: !limited && plan.windows > 0 });
      return report.refs.some(r => r.outcome === "failed") ? "일부 열기 실패" : "열었습니다";
    });
  }
  function file(path:string, what:"open"|"reveal"|"drag"|"copy"|"convert"|"remove") {
    return perform(async () => {
      const index = files.findIndex(f => f.path === path);
      await call("tray.act", { shots, path, what });
      if (what === "remove") {
        const empty = await loadFiles();
        await tick();
        list.querySelectorAll<HTMLButtonElement>("button.remove")[Math.min(files.length-1,index)]?.focus();
        return empty || "목록에서 뺐습니다";
      }
      return what === "copy" ? "복사했습니다" : "";
    });
  }
  let start: [number,number] | undefined;
  function drag(e:PointerEvent,path:string) {
    if (!start || !(e.buttons & 1) || Math.hypot(e.clientX-start[0],e.clientY-start[1]) < 5) return;
    start = undefined;
    void file(path,"drag");
  }
</script>

<div class={["rows", { shots }]} bind:this={list} aria-busy={busy}>
  {#each projects as p (p.id)}
    <button type="button" onclick={() => openProject(p)}>{p.name}</button>
  {/each}
  {#each workflows as w (w.workflow.id)}
    <button type="button" disabled={w.running} onclick={() => perform(async () => {
      const result = await call("workflow.run", {id:w.workflow.id});
      const stopped = result.steps.find(s => s.outcome === "failed" || s.outcome === "cancelled");
      return stopped ? stopped.said || "중단했습니다" : "끝냈습니다";
    })}>{w.workflow.name}{w.running ? " · 실행 중" : ""}</button>
  {/each}
  {#each files as f (f.path)}
    {const name = $derived(f.path.split(/[\\/]/).at(-1))}
    <div class="item">
      <button class="open" type="button" title={(f.path.includes("\\") ? name : f.path)+" · 폴더에서 보기 (Alt+클릭)"} aria-label={(f.path.includes("\\") ? name : f.path)+" 열기, Alt+클릭으로 폴더에서 보기"}
        onpointerdown={e => { if (e.button !== 0) return; start = [e.clientX,e.clientY]; e.currentTarget.setPointerCapture(e.pointerId); }}
        onpointermove={e => drag(e,f.path)}
        oncontextmenu={e => { e.preventDefault(); start = undefined; void file(f.path,"reveal"); }}
        onclick={e => { if (!e.detail || start) void file(f.path,e.altKey ? "reveal" : "open"); start = undefined; }}>
        {#if f.image}<img src={f.image} alt="" draggable="false"/>{:else}{name}{/if}
      </button>
      <button type="button" aria-label={name+" 복사"} onclick={() => file(f.path,"copy")}>복사</button>
      {#if !shots}
        <button type="button" aria-label={name+" 변환"} onclick={() => file(f.path,"convert")}>변환</button>
        <button class="remove" type="button" aria-label={name+" 목록에서 빼기"} onclick={() => file(f.path,"remove")}>빼기</button>
      {/if}
    </div>
  {/each}
</div>
<span role="status">{message}</span>

<style>
  .rows { display:grid; gap:6px; overflow-y:auto; align-content:start; min-height:0; padding:3px; }
  .item { display:flex; gap:4px; min-width:0; }
  button { padding:9px; color:inherit; background:var(--entry); border:0; border-radius:10px; text-align:left; }
  button:hover { background:#ffffff30; }
  button:focus-visible { outline:2px solid white; }
  .open { flex:1; min-width:0; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; cursor:grab; }
  .shots { grid-template-columns:repeat(2,minmax(0,1fr)); }
  .shots .item { position:relative; height:96px; }
  .shots .open { padding:0; }
  .shots button + button { position:absolute; right:4px; bottom:4px; padding:4px 8px; background:#15151ccc; }
  img { display:block; width:100%; height:100%; object-fit:contain; }
  span { font-size:12px; text-align:center; }
</style>
