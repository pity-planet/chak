<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { call, subscribe, type NoteItem, type Project } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import { projects as belongs } from "./belongs";
  import { today } from "./items";
  import NoteList from "./NoteList.svelte";
  import { isNewNoteKey, isNoteEmpty, newNoteShortcutLabel, noteBody, noteTitle } from "./noteModel";
  import Undo from "./Undo.svelte";

  let { act, fresh = $bindable(false) }: { act: (work: () => Promise<string | void>) => Promise<void>; fresh?: boolean } = $props();
  const MAC = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
  const shortcut = newNoteShortcutLabel(MAC);

  let notes = $state<NoteItem[]>([]);
  let deletedNotes = $state<NoteItem[]>([]);
  let query = $state("");
  let trash = $state(false);
  let open = $state<string | null>(null);
  let previewDeleted = $state(false);
  let text = $state("");
  let pinned = $state(false);
  let project = $state("");
  let gone = $state<string[]>([]);
  let projects = $state<Project[]>([]);
  let only = $state("");
  let area = $state<HTMLTextAreaElement>();
  let timer = 0;
  let dirty = false;
  let looked = false;
  let saving: Promise<void> = Promise.resolve();

  const shownNotes = $derived(only ? notes.filter((n) => n.project === only) : notes);

  function syncTileCache(noteId: string | null, noteText: string) {
    if (localStorage.getItem("tile.memo") === noteId) {
      localStorage.setItem("tile.memo.text", noteText.trim() ? noteTitle(noteText) : "");
    }
  }

  function clearTileCacheIfMatches(noteId: string) {
    if (localStorage.getItem("tile.memo") === noteId) {
      localStorage.setItem("tile.memo", "");
      localStorage.setItem("tile.memo.text", "");
    }
  }

  async function loadLists() {
    try {
      const [liveList, delList] = await Promise.all([
        call("items.list", { kind: "note", today: today(), query: !trash && query.trim() ? query.trim() : null }),
        call("items.list", { kind: "note", today: today(), query: trash && query.trim() ? query.trim() : null, deleted: true }),
      ]);
      notes = liveList as NoteItem[];
      deletedNotes = delList as NoteItem[];
      if (!looked) {
        looked = true;
        const wishedId = localStorage.getItem("notes.open");
        if (wishedId) {
          localStorage.removeItem("notes.open");
          const target = notes.find((n) => n.id === wishedId);
          if (target) {
            setEditor(target, false);
            return;
          }
        }
        if (!notes.length && !query && open === null && !trash) {
          setNew();
        }
      } else if (open && open !== "new" && !previewDeleted && !dirty) {
        const latest = notes.find((n) => n.id === open);
        if (!latest) {
          open = null;
          text = "";
          pinned = false;
        }
      }
    } catch {
      /* Module off or closing. */
    }
  }

  function setNew() {
    open = "new";
    previewDeleted = false;
    text = "";
    pinned = false;
    project = only;
    dirty = false;
    void tick().then(() => area?.focus());
  }

  function setEditor(n: NoteItem, deleted: boolean) {
    open = n.id;
    previewDeleted = deleted;
    text = n.text;
    pinned = Boolean(n.pinned);
    project = n.project ?? "";
    dirty = false;
    void tick().then(() => { if (!deleted) area?.focus(); });
  }

  function changed() {
    if (previewDeleted) return;
    dirty = true;
    clearTimeout(timer);
    timer = window.setTimeout(() => void save(), 500);
  }

  const save = (discardEmpty = false) => (saving = saving.then(() => store(discardEmpty)));

  async function store(discardEmpty: boolean) {
    clearTimeout(timer);
    timer = 0;
    if (open === null || previewDeleted) return;
    const currentId = open === "new" ? null : open;
    const currentText = text;
    if (isNoteEmpty(currentText)) {
      dirty = false;
      if (discardEmpty && currentId) {
        await call("items.erase", { id: currentId, onlyEmpty: true }).catch(() => {});
        clearTileCacheIfMatches(currentId);
      }
      return;
    }
    if (!dirty && currentId) return;
    await act(async () => {
      const saved = await call("items.put", {
        kind: "note",
        id: currentId,
        body: noteBody(currentText, { project, pinned }),
      });
      if (open === "new") open = saved;
      if (text === currentText) dirty = false;
      syncTileCache(saved, currentText);
    });
  }

  async function leave() {
    await save(true);
    open = null;
    previewDeleted = false;
    text = "";
    pinned = false;
    await loadLists();
  }

  async function startNew() {
    await save(true);
    trash = false;
    setNew();
  }

  async function openNote(n: NoteItem, deleted: boolean) {
    await save(true);
    setEditor(n, deleted);
  }

  async function togglePin() {
    if (previewDeleted || open === null) return;
    if (isNoteEmpty(text)) return;
    pinned = !pinned;
    dirty = true;
    await save(false);
    await loadLists();
  }

  const togglePinRow = (n: NoteItem) =>
    act(async () => {
      await call("items.put", {
        kind: "note",
        id: n.id,
        body: noteBody(n.text, { project: n.project, pinned: !n.pinned }),
      });
      await loadLists();
    });

  const deleteRow = (n: NoteItem) =>
    act(async () => {
      if (open === n.id) {
        clearTimeout(timer);
        timer = 0;
        dirty = false;
        open = null;
        text = "";
      }
      await call("items.delete", { id: n.id });
      clearTileCacheIfMatches(n.id);
      gone = [n.id];
      await loadLists();
    });

  const restoreRow = (n: NoteItem) =>
    act(async () => {
      await call("items.restore", { id: n.id });
      if (previewDeleted && open === n.id) {
        open = null;
        previewDeleted = false;
      }
      await loadLists();
      return "메모를 복구했습니다.";
    });

  const eraseRow = (n: NoteItem) =>
    act(async () => {
      await call("items.erase", { id: n.id, onlyDeleted: true });
      if (previewDeleted && open === n.id) {
        open = null;
        previewDeleted = false;
      }
      await loadLists();
    });

  const clearTrash = () =>
    act(async () => {
      const r = await call("notes.clear_deleted", {});
      if (r.removed > 0) {
        trash = false;
        await loadLists();
        return `삭제한 메모 ${r.removed}개를 비웠습니다.`;
      }
    });

  const remove = () => {
    if (open && open !== "new") {
      const target = notes.find((n) => n.id === open) ?? { id: open, text, updatedAt: new Date().toISOString() };
      void deleteRow(target);
    } else {
      clearTimeout(timer);
      dirty = false;
      open = null;
      text = "";
    }
  };

  function onShortcut(e: KeyboardEvent) {
    if (!isNewNoteKey(e)) return;
    e.preventDefault();
    e.stopPropagation();
    void startNew();
  }

  $effect(() => {
    void query;
    void trash;
    if (!looked) return;
    const wait = window.setTimeout(() => void loadLists(), 80);
    return () => clearTimeout(wait);
  });

  $effect(() => {
    if (fresh) {
      fresh = false;
      void startNew();
    }
  });

  onMount(() => {
    void belongs().then((l) => (projects = l));
    void loadLists();
    const stop = subscribe(
      ({ type, payload }) => {
        const p = payload as { kind?: string; visible?: boolean } | null;
        if (type === "items.changed" && p?.kind === "note") void loadLists();
        else if (type === "slide.visibility") {
          if (p?.visible) {
            if (localStorage.getItem("notes.open")) looked = false;
            void loadLists();
          } else {
            void save(true);
          }
        }
      },
      () => void loadLists(),
    );
    return () => void stop.then((f) => f());
  });

  onDestroy(() => {
    void save(true);
  });
</script>

<svelte:window onkeydown={onShortcut} />

{#if open !== null}
  <div class="head">
    <button class="icon-btn" type="button" data-esc aria-label="메모 목록" title="메모 목록" onclick={() => void leave()}>
      <Pix name="list" size={13} />
    </button>
    <span class="crumb">{previewDeleted ? "최근 삭제" : ""}</span>
    {#if previewDeleted}
      {const current = $derived(deletedNotes.find((n) => n.id === open))}
      {#if current}
        <button class="btn" type="button" onclick={() => void restoreRow(current)}>복구</button>
        <button class="btn danger" type="button" onclick={() => void eraseRow(current)}>영구 삭제</button>
      {/if}
    {:else}
      <button class="icon-btn" type="button" aria-pressed={pinned} aria-label={pinned ? "고정 해제" : "위에 고정"} title={pinned ? "고정 해제" : "위에 고정"} disabled={isNoteEmpty(text)} onclick={() => void togglePin()}>
        <Pix name="pin" size={12} />
      </button>
      <button class="icon-btn" type="button" aria-label="새 메모" title={`새 메모 (${shortcut})`} onclick={() => void startNew()}>
        <Pix name="plus" size={12} />
      </button>
      <button class="icon-btn danger" type="button" aria-label="삭제" title="삭제" onclick={remove}>
        <Pix name="close" size={11} />
      </button>
    {/if}
  </div>
  <!-- svelte-ignore a11y_autofocus -->
  <textarea bind:this={area} bind:value={text} oninput={changed} onblur={() => void save(false)} readonly={previewDeleted} autofocus={!previewDeleted} aria-label={previewDeleted ? "삭제된 메모" : "메모"} placeholder="메모"></textarea>
  {#if !previewDeleted && projects.length}
    <div class="line">
      <select class="btn" bind:value={project} onchange={() => { dirty = true; void save(false); }} aria-label="프로젝트">
        <option value="">프로젝트 없음</option>
        {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
    </div>
  {/if}
{:else}
  <div class="head">
    {#if trash}
      <button class="icon-btn" type="button" data-esc aria-label="메모 목록" title="메모 목록" onclick={() => { query = ""; trash = false; }}>
        <Pix name="left" size={12} />
      </button>
      <span class="crumb strong">최근 삭제</span>
    {:else}
      <span class="crumb strong">메모</span>
      {#if notes.length && !query}
        <button class="icon-btn" type="button" aria-label="모두 내보내기" title="모두 내보내기" onclick={() => act(async () => { const r = await call("notes.export", {}); if (r.saved) return `메모 ${r.count}개를 저장했습니다.`; })}>
          <Pix name="out" size={12} />
        </button>
      {/if}
      <button class="icon-btn strong" type="button" aria-label="새 메모" title={`새 메모 (${shortcut})`} onclick={() => void startNew()}>
        <Pix name="plus" size={12} />
      </button>
    {/if}
  </div>
  {#if !trash && projects.length && notes.length}
    <select class="btn" bind:value={only} aria-label="프로젝트별 보기">
      <option value="">모든 메모</option>
      {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
    </select>
  {/if}
  <div class="list-box">
    <NoteList
      notes={shownNotes}
      {deletedNotes}
      bind:query
      bind:trash
      onopen={(n, d) => void openNote(n, d)}
      onpin={(n) => void togglePinRow(n)}
      ondelete={(n) => void deleteRow(n)}
      onrestore={(n) => void restoreRow(n)}
      onerase={(n) => void eraseRow(n)}
      oncleartrash={() => void clearTrash()}
    />
  </div>
  {#if gone.length && !trash}
    <div class="line wrap"><Undo bind:ids={gone} {act} /></div>
  {/if}
{/if}

<style>
  .head { display: flex; align-items: center; gap: 6px; min-height: 30px; }
  .crumb { flex: 1; min-width: 0; font-size: 12.5px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .crumb.strong { font-size: 13.5px; font-weight: 650; color: var(--text); }
  .icon-btn { display: grid; place-items: center; width: 30px; height: 30px; flex: none; padding: 0; border: 0; border-radius: 50%; background: var(--entry); color: inherit; transition: background-color 120ms, transform var(--press); }
  .icon-btn:hover:not(:disabled) { background: var(--hover); }
  .icon-btn:active:not(:disabled) { transform: scale(0.94); }
  .icon-btn:disabled { opacity: 0.35; }
  .icon-btn[aria-pressed="true"], .icon-btn.strong { background: var(--selected); color: var(--on-selected); }
  .icon-btn.danger:hover:not(:disabled) { background: #ff453a33; color: #ff6961; }
  .btn.danger { color: #ff6961; }
  textarea { width: 100%; height: 220px; }
  .list-box { display: flex; flex-direction: column; min-height: 180px; max-height: 340px; }
</style>
