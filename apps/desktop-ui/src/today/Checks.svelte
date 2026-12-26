<script lang="ts">
  import Pix from "../look/Pix.svelte";
  import { call, type CheckItem, type Project, type Reminder, type TodayState } from "../lib/api";
  import { onMount } from "svelte";
  import { projects as belongs } from "./belongs";
  import { dayName, live, onDay, today } from "./items";
  import { understand } from "./understand";
  import Undo from "./Undo.svelte";
  let { act, agenda, reminders }: { act: (work: () => Promise<string | void>) => Promise<void>; agenda: TodayState["agenda"]; reminders: Reminder[] } = $props();
  let items = $state<CheckItem[]>([]);
  let title = $state("");
  let projects = $state<Project[]>([]);
  let project = $state("");
  let gone = $state<string[]>([]);
  let ticked = $state<Reminder | null>(null);
  let day = $state(today());
  onDay(() => (day = today()));
  onMount(() => void belongs().then((l) => (projects = l)));
  const nameOf = (id?: string) => projects.find((p) => p.id === id)?.name;
  const mac = $derived(agenda.reminders === "on");
  live("check", (l) => (items = l));
  type Body = { title: string; done: boolean; project?: string; due?: string };
  const body = (c: CheckItem, change: Partial<Body> = {}): Body => ({ title: c.title, done: c.done, ...(c.project ? { project: c.project } : {}), ...(c.due ? { due: c.due } : {}), ...change });
  const put = (id: string | null, body: Body) => act(async () => { await call("items.put", { kind: "check", id, body }); });
  function add() {
    const t = title.trim();
    if (!t) return;
    // "내일까지 보고서" is due tomorrow, here as in the line on the first screen.
    const m = understand(t, new Date()), found = m?.kind === "check" ? m : { title: t, due: null };
    title = "";
    if (mac) void act(async () => { await call("reminders.add", { title: found.title, day: found.due, time: null }); });
    else void put(null, { title: found.title, done: false, ...(project ? { project } : {}), ...(found.due ? { due: found.due } : {}) });
  }
  function move(i: number, by: number) {
    const ids = items.map((x) => x.id);
    const to = i + by;
    if (to < 0 || to >= ids.length) return;
    ids.splice(to, 0, ...ids.splice(i, 1));
    const id = items[i]?.id;
    void act(async () => { await call("items.order", { kind: "check", ids }); }).then(() => setTimeout(() => document.getElementById(`check-${id}`)?.focus(), 60));
  }
  const ended = $derived(items.filter((i) => i.done));
  // ---- changing one
  let editing = $state<CheckItem | null>(null);
  let name = $state(""), due = $state("");
  function edit(c: CheckItem) { editing = c; name = c.title; due = c.due ?? ""; setTimeout(() => document.querySelector<HTMLInputElement>(".change input")?.focus()); }
  const save = () => act(async () => { if (!editing) return; const { due: _, ...rest } = body(editing, { title: name.trim() }); await call("items.put", { kind: "check", id: editing.id, body: { ...rest, ...(due ? { due } : {}) } }); editing = null; });
  const when = (d: string) => (d < day ? `${dayName(d)}, 지남` : `${dayName(d)}까지`);
</script>

<form class="line" onsubmit={(e) => { e.preventDefault(); add(); }}><input type="text" data-first bind:value={title} maxlength="200" placeholder={mac ? "미리 알림에 추가" : "새 할 일"} aria-label="새 할 일" /><button class="btn" type="submit" disabled={!title.trim()}>추가</button></form>
{#if projects.length && title.trim() && !mac}<select class="btn" bind:value={project} aria-label="새 할 일의 프로젝트"><option value="">프로젝트 없음</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}
{#if mac && reminders.length && items.length}<h3>미리 알림</h3>{/if}
{#each reminders as r (r.id)}
  <div class="line"><label><input type="checkbox" checked={false} onchange={() => act(async () => { await call("reminders.tick", { id: r.id, done: true }); ticked = r; })} /><span>{r.title}{#if r.day}<small class={{ late: r.day < day }}>{r.day < day ? when(r.day) : dayName(r.day)}{r.time ? ` ${r.time}` : ""}</small>{/if}</span></label></div>
{/each}
{#if ticked}<div class="line"><span class="grow done">{ticked.title}</span><button class="btn" type="button" onclick={() => { const r = ticked; ticked = null; if (r) void act(async () => { await call("reminders.tick", { id: r.id, done: false }); }); }}>실행 취소</button></div>{/if}
{#if mac && reminders.length && items.length}<h3>이 앱에만 있는 항목</h3>{/if}
{#each items as c, i (c.id)}
  {#if editing?.id === c.id}
    <form class="change" onsubmit={(e) => { e.preventDefault(); void save(); }}>
      <input type="text" bind:value={name} maxlength="200" aria-label="할 일" />
      <div class="line"><input type="date" bind:value={due} aria-label="마감일" />{#if due}<button class="btn" type="button" onclick={() => (due = "")}>날짜 제거</button>{/if}</div>
      <div class="line two"><button class="btn" type="button" data-esc onclick={() => (editing = null)}>취소</button><button class="btn strong" type="submit" disabled={!name.trim()}>저장</button></div>
    </form>
  {:else}
  <div class="line">
    <label><input id={`check-${c.id}`} type="checkbox" checked={c.done} aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown" onchange={(e) => put(c.id, body(c, { done: e.currentTarget.checked }))}
      onkeydown={(e) => { const by = e.altKey ? { ArrowUp: -1, ArrowDown: 1 }[e.key] : undefined; if (by) { e.preventDefault(); e.stopPropagation(); move(i, by); } }} /><span><span class={{ done: c.done }}>{c.title}</span>{#if nameOf(c.project) || (c.due && !c.done)}<small class={{ late: !!c.due && !c.done && c.due < day }}>{[c.due && !c.done ? when(c.due) : "", nameOf(c.project)].filter(Boolean).join(" · ")}</small>{/if}</span></label>
    <button class="x" type="button" aria-label={`${c.title} 위로`} title="위로" disabled={i === 0} onclick={() => move(i, -1)}><Pix name="up" size={10} /></button>
    <button class="x" type="button" aria-label={`${c.title} 편집`} title="편집" onclick={() => edit(c)}><Pix name="pen" size={12} /></button>
    <button class="x" type="button" aria-label={`${c.title} 삭제`} title="삭제" onclick={() => act(async () => { await call("items.delete", { id: c.id }); gone = [c.id]; })}><Pix name="close" size={9} /></button>
  </div>
  {/if}
{/each}
{#if ended.length || gone.length}<div class="line">{#if ended.length}<button class="btn" type="button" onclick={() => act(async () => { const ids = ended.map((c) => c.id); for (const id of ids) await call("items.delete", { id }); gone = ids; })}>완료한 항목 삭제</button>{/if}<Undo bind:ids={gone} {act} /></div>{/if}

<style>
  label { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 0; min-height: 34px; } .grow { flex: 1; min-width: 0; }
  small { display: block; } .done { color: var(--dim); text-decoration: line-through; } .late { color: var(--wait); }
  .change { display: grid; gap: 8px; } .change input[type="date"] { flex: 1; } .two > .btn { flex: 1; min-height: 34px; }
</style>
