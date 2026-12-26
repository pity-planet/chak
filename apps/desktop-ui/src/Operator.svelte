<script lang="ts">
  /** Repeated work: what starts it, what it does, and what has happened. The words for all three come from the host. */
  import { onMount } from "svelte";
  import { call, subscribe } from "./lib/api";
  import { josa } from "./lib/josa";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";
  import Twice from "./lib/Twice.svelte";
  import Blank from "./look/Blank.svelte";
  import Pix from "./look/Pix.svelte";
  import Editor from "./operator/Editor.svelte";
  import { ALL, clock, STARTS, type Draft, type Page, type Plan, type Run } from "./operator/shape";
  import Sign from "./operator/Sign.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let s = $state<Page | null>(null);
  let off = $state(false);
  let edit = $state<Draft | null>(null);
  let plan = $state<Plan | null>(null);
  let script = $state<{ path: string; name: string; sha256: string; text: string | null; executable: boolean; args: string; folder: { path: string; name: string } | null; network: boolean; seconds: number } | null>(null);

  const load = async () => { try { s = (await call("workflow.list", {})) as Page; off = false; } catch { off = true; } };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type.startsWith("workflow.") || type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  const fresh = (): Draft => ({ id: null, name: "", trigger: { kind: "manual" }, steps: [] });
  function change(w: Page["workflows"][number], at?: number) {
    const { id, name, trigger, nodes } = $state.snapshot(w.workflow) as typeof w.workflow;
    edit = { id, name, trigger: at === undefined ? trigger : { kind: "daily", hour: Math.floor(at / 60), minute: at % 60, weekdays: [...ALL] }, steps: nodes.map((n) => n.work) };
  }
  const show = async (id: string) => { plan = { id, ...(await call("workflow.preview", { id })) } as Plan; };
  const look = (id: string) => act(async () => { if (plan?.id === id) plan = null; else await show(id); });
  const save = (d: Draft) => act(async () => {
    // One after the other: a step that fails or does not apply holds back everything after it.
    const nodes = d.steps.map((work, i) => ({ id: `s${i}`, work, after: i ? [`s${i - 1}`] : [] }));
    const id = await call("workflow.save", { id: d.id, name: d.name, trigger: d.trigger, nodes });
    edit = null;
    await load();
    await show(id);
  });
  const run = (id: string, again?: number) => act(async () => {
    const ticket = plan?.id === id ? plan.ticket : undefined;
    plan = null;
    const done = (again === undefined ? await call("workflow.run", ticket === undefined ? { id } : { id, ticket }) : await call("workflow.retry", { run: again })) as Run;
    const bad = done.steps.find((x) => x.outcome === "failed");
    if (bad) throw new Error(`${bad.words}: ${bad.said}`);
    if (done.steps.some((x) => x.outcome === "cancelled")) throw new Error("중지했습니다.");
  }, "실행을 마쳤습니다.");
  const MARKS = { done: ["ok", "완료"], failed: ["close", "실패"], skipped: ["minus", "건너뜀"], not_now: ["minus", "조건이 맞지 않음"], cancelled: ["pause", "중지됨"] } as const;
</script>

{#if off}
  <Blank pic="ring" name="자동 실행" hue="coral" why="여러 작업을 한 번에, 또는 정해 둔 시간에 차례로 실행합니다." label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "operator", enabled: true }); await load(); })} />
{:else if s && edit}
  <Editor page={s} draft={edit} {act} onsave={save} oncancel={() => (edit = null)} />
{:else if s}
  {#if s.workflows.length}
    <div class="group">
      {#each s.workflows as w (w.workflow.id)}{const { id, name, trigger, nodes } = $derived(w.workflow)}
        <div class="row">
          <button class="open" type="button" data-esc={plan?.id === id || undefined} aria-expanded={plan?.id === id} aria-label={`${name}, ${w.when} 보기`} onclick={() => look(id)}><Pix name={STARTS[trigger.kind]} size={18} /><span class="grow">{name}<span class="note">{w.when}</span></span>
            <span class="signs" aria-hidden="true">{#each nodes.slice(0, 5) as n (n.id)}<Sign work={n.work} size={15} />{/each}{#if nodes.length > 5}<small>+{nodes.length - 5}</small>{/if}</span></button><span class="why">{w.steps.join(" → ")}</span>
          {#if w.running}<State tone="good" text="실행 중" /><button class="btn" type="button" aria-label={`${name} 중지`} onclick={() => act(() => call("workflow.stop", { id }))}>중지</button>
          {:else}<button class="btn go" type="button" aria-label={`${name} 실행`} onclick={() => run(id)}><Pix name="play" size={12} /></button>{/if}
          {#if trigger.kind !== "manual"}<Switch checked={w.workflow.on} label={`${name} 자동으로 실행`} onchange={(on) => act(async () => { try { await call("workflow.enable", { id, on }); } finally { await load(); } })} />{/if}</div>
        {#if plan?.id === id}
          <div class="plan" {@attach (n) => n.scrollIntoView({ block: "nearest" })}>
            <ol role="list">{#each plan.steps as p (p.id)}{const work = $derived(nodes.find((n) => n.id === p.id)?.work)}
              <li>{#if work}<Sign {work} />{/if}<span class="grow">{p.label}{#if p.lines.length}<span class="note lines">{#each p.lines as l, i (i)}<span>{l}</span>{/each}</span>{/if}</span>{#if p.holdsNow !== null}<State tone={p.holdsNow ? "good" : "off"} text={p.holdsNow ? "지금 조건에 맞음" : "지금 조건에 맞지 않음"} />{/if}</li>
            {/each}</ol>
            <div class="line">{#if !w.running}<button class="btn strong" type="button" onclick={() => run(id)}>지금 실행</button>{/if}<button class="btn" type="button" onclick={() => { plan = null; change(w); }}>편집</button><span class="grow"></span><Twice label="삭제" ask="정말 삭제할까요?" {name} onclick={() => act(async () => { plan = null; await call("workflow.delete", { id }); await load(); })} /></div>
          </div>
        {/if}
        {#if w.usualMinute !== null}{const at = $derived(w.usualMinute)}<div class="row"><Pix name="clock" size={18} /><span class="grow">매일 {clock(at)}에 자동으로 실행할까요?</span><button class="btn" type="button" onclick={() => act(async () => { await call("workflow.refuse_habit", { id }); await load(); })}>아니요</button><button class="btn strong" type="button" onclick={() => change(w, at)}>설정</button></div>{/if}
      {/each}
      <div class="row"><button class="btn" type="button" onclick={() => (edit = fresh())}><Pix name="plus" size={11} />자동 실행 추가</button></div>
    </div>
  {:else}<Blank pic="ring" name="자동 실행" hue="coral" why="여러 작업을 한 번에, 또는 정해 둔 시간에 차례로 실행합니다." label="만들기" onclick={() => (edit = fresh())} />{/if}
  {#each s.patterns as [first, then, count] (`${first}-${then}`)}<div class="group hint"><div class="row"><Pix name="habits" size={18} /><span class="grow">{first} → {then}<span class="note">이 순서로 {count}번 사용했습니다</span></span><button class="btn" type="button" onclick={() => (edit = { ...fresh(), name: `${first}, ${then}` })}>만들기</button></div></div>{/each}
  {#if s.runs.length}
    <h2>최근 실행</h2>
    <div class="group">{#each s.runs.slice(0, 8) as r (r.run)}
      <div class="row"><span class="grow">{r.name} <span class="dim">{new Date(r.at).toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" })}</span>
          <span class="did">{#each r.steps as x (x.id)}{const [mark, word] = $derived(MARKS[x.outcome])}<span class={{ bad: x.outcome === "failed" }}><Pix name={mark} size={8} /><span>{x.words}{#if x.outcome === "done"}<span class="spoken">{word}</span>{:else}{" · "}{word}{/if}{#if x.said}: {x.said}{/if}</span></span>{/each}</span></span>
        {#if r.failed}<Twice label="다시 시도" ask="처음부터 다시 실행" name={r.name} onclick={() => run(r.workflow, r.run)} />{/if}{#if r.undo}<button class="btn" type="button" aria-label={`${r.name} 되돌리기`} onclick={() => act(async () => { await call("workflow.undo", { run: r.run }); await load(); }, "되돌릴 수 있는 작업을 모두 되돌렸습니다.")}>되돌리기</button>{/if}</div>
    {/each}</div>
  {/if}
  <h2>허용한 프로그램</h2>
  <div class="group">
    {#each s.scripts as p (p.id)}<div class="row"><Pix name="chip" size={18} /><span class="grow">{p.name}<span class="note">{p.bounds}</span></span>{#if !p.valid}<State tone="bad" text="파일이 바뀌어 차단됨" />{/if}<button class="btn" type="button" aria-label={`${p.name} 허용 취소`} onclick={() => act(async () => { await call("script.forbid", { id: p.id }); await load(); })}>허용 취소</button></div>{/each}
    {#if script}
      <div class="plan ask">
        <b>{josa(script.name, "을")} 허용할까요?</b>
        {#if script.text}<!-- svelte-ignore a11y_no_noninteractive_tabindex --><pre tabindex="0" aria-label="프로그램의 내용">{script.text}</pre>{:else}<p class="bad">내용을 확인할 수 없는 프로그램입니다. 만든 사람을 믿을 수 있을 때만 허용하세요.</p>{/if}
        {#if !script.executable}<p class="bad">실행할 수 없는 파일입니다.</p>{/if}
        <details><summary>실행 옵션</summary><input type="text" bind:value={script.args} placeholder="띄어쓰기로 구분" aria-label="실행 옵션" /></details>
        <div class="line"><span class="what">접근할 수 있는 폴더</span><button class="btn" type="button" onclick={() => act(async () => { const f = await call("flow.pick_folder", {}); if (f && script) script.folder = f; })}>{script.folder?.name ?? "없음"}</button></div>
        <div class="line"><span class="what">인터넷 사용</span><Switch checked={script.network} label="인터넷 사용" onchange={(on) => { if (script) script.network = on; }} /></div>
        <div class="line"><span class="grow"></span><button class="btn" type="button" data-esc onclick={() => (script = null)}>취소</button><button class="btn strong" type="button" disabled={!script.executable} onclick={() => act(async () => { if (!script) return; await call("script.allow", { name: script.name, path: script.path, sha256: script.sha256, args: script.args.split(/\s+/).filter(Boolean), folder: script.folder?.path ?? null, network: script.network, seconds: script.seconds }); script = null; await load(); })}>허용</button></div>
      </div>
    {:else}<div class="row"><button class="btn" type="button" onclick={() => act(async () => { const p = await call("script.pick", {}); script = p ? { ...p, args: "", folder: null, network: false, seconds: 60 } : null; })}><Pix name="plus" size={11} />프로그램 추가</button></div>{/if}
  </div>
{/if}

<style>
  .hint { margin-top: 10px; }
  .grow { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  /* The whole line opens it, up to its edge. */
  .open { display: flex; flex: 1; align-items: center; gap: 12px; min-width: 0; margin: -8px 0 -8px -14px; padding: 8px 0 8px 14px; border: 0; border-radius: 16px; background: none; text-align: left; }
  .signs { display: flex; flex: none; align-items: center; gap: 8px; color: var(--dim); }
  .go { display: grid; place-items: center; width: 34px; height: 34px; padding: 0; }
  .plan { display: grid; gap: 12px; padding: 4px 14px 14px; } .plan + .row { border-top: 1px solid var(--line); } .ask { padding-top: 14px; }
  ol { display: grid; gap: 4px; margin: 0; padding: 0; list-style: none; } li { display: flex; align-items: center; gap: 12px; min-height: 34px; }
  .lines { max-height: 190px; overflow: auto; user-select: text; -webkit-user-select: text; } .lines span { display: block; }
  .did { display: flex; flex-wrap: wrap; gap: 2px 14px; margin-top: 2px; font-size: 12px; } .did > span { display: flex; align-items: center; gap: 6px; } .did > span:not(.bad) { color: var(--dim); }
  .what { min-width: 96px; }
  input[type="text"] { flex: 1; min-width: 120px; }
  pre { max-height: 180px; margin: 0; padding: 10px 12px; overflow: auto; border-radius: 14px; background: var(--entry); font-size: 12px; user-select: text; -webkit-user-select: text; }
  .bad { color: var(--bad); }
</style>
