<script lang="ts">
  import { call, type NoteItem, type Project } from "../lib/api";
  import { onDestroy, onMount } from "svelte";
  import { projects as belongs } from "./belongs";
  import { live } from "./items";
  import Undo from "./Undo.svelte";
  let { act, fresh = $bindable(false) }: { act: (work: () => Promise<string | void>) => Promise<void>; fresh?: boolean } = $props();
  let notes = $state<NoteItem[]>([]);
  let query = $state("");
  let open = $state<string | null>(null);
  let text = $state("");
  let gone = $state<string[]>([]);
  /** Projects a note can belong to; none while that module is off. */
  let projects = $state<Project[]>([]);
  let project = $state("");
  let only = $state("");
  let all = $state(false);
  onMount(() => void belongs().then((l) => (projects = l)));
  const shown = $derived(only ? notes.filter((n) => n.project === only) : notes);
  let timer = 0;
  /** With nothing to choose from the first note begins at once. */
  let looked = false;
  const load = live("note", (l) => { notes = l; if (!looked && !l.length && !query && open === null) open = "new"; looked = true; }, () => query);
  // Left within half a second of the last key: nothing of it is lost.
  onDestroy(() => { if (timer) void save(); });

  /** Saves shortly after the last key, and at once when the note is left. */
  function changed() {
    clearTimeout(timer);
    timer = window.setTimeout(() => void save(), 500);
  }
  /** One after the other, so that a new note is not made twice. */
  let saving: Promise<void> = Promise.resolve();
  const save = () => (saving = saving.then(store));
  async function store() {
    clearTimeout(timer);
    timer = 0;
    if (open === null) return;
    const id = open === "new" ? null : open;
    if (!text.trim() && !id) return;
    await act(async () => {
      const saved = await call("items.put", { kind: "note", id, body: { text, ...(project ? { project } : {}) } });
      if (open === "new") open = saved;
    });
  }
  /** Asked for from somewhere else: what is open is kept first. */
  $effect(() => { if (fresh) { fresh = false; void save().then(() => { open = "new"; text = ""; project = ""; }); } });
  async function leave() { await save(); open = null; text = ""; await load(); }
  const remove = () => act(async () => {
    clearTimeout(timer);
    if (open && open !== "new") { await call("items.delete", { id: open }); gone = [open]; }
    open = null;
    text = "";
  });
  const title = (n: NoteItem) => n.text.trim().split("\n")[0] || "내용 없는 메모";
</script>

{#if open !== null}
  <!-- svelte-ignore a11y_autofocus -->
  <textarea bind:value={text} oninput={changed} autofocus aria-label="메모" placeholder="메모"></textarea>
  <div class="line"><button class="btn" type="button" data-esc onclick={leave}>{notes.length ? "목록" : "닫기"}</button><button class="btn" type="button" onclick={remove}>삭제</button>{#if projects.length}<select class="btn" bind:value={project} onchange={() => void save()} aria-label="프로젝트"><option value="">프로젝트 없음</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}</div>
{:else}
  <div class="line"><input type="text" bind:value={query} oninput={() => void load()} placeholder="검색" aria-label="메모 검색" /><button class="btn" type="button" onclick={() => { open = "new"; text = ""; project = only; }}>새 메모</button></div>
  {#if projects.length && notes.length}<select class="btn" bind:value={only} aria-label="프로젝트별 보기"><option value="">모든 메모</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}
  {#each shown.slice(0, all ? undefined : 12) as n (n.id)}
    <button class="entry" type="button" onclick={() => { open = n.id; text = n.text; project = n.project ?? ""; }}><b>{title(n)}</b><small>{new Date(n.updatedAt).toLocaleDateString("ko-KR", { month: "long", day: "numeric" })}</small></button>
  {:else}{#if query}<p class="dim">검색 결과가 없습니다</p>{/if}{/each}
  {#if shown.length > 12 && !all}<button class="btn" type="button" onclick={() => (all = true)}>{shown.length - 12}개 더 보기</button>{/if}
  {#if gone.length || (notes.length && !query)}<div class="line wrap">
    <Undo bind:ids={gone} {act} />
    {#if notes.length && !query}<button class="btn" type="button" onclick={() => act(async () => { const r = await call("notes.export", {}); if (r.saved) return `메모 ${r.count}개를 저장했습니다.`; })}>모두 내보내기</button>{/if}
  </div>{/if}
{/if}

<style>
  textarea { width: 100%; height: 210px; }
  .entry { display: flex; gap: 10px; align-items: center; width: calc(100% + 16px); min-height: 34px; margin: 0 -8px; padding: 4px 8px; border: 0; border-radius: 17px; background: none; text-align: left; }
  .entry:hover { background: var(--hover); }
  .entry b { flex: 1; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
</style>
