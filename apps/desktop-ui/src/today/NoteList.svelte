<script lang="ts">
  /** Shared Apple-style memo list used in both the Dock memo card and Today's memo card. */
  import { onMount, tick } from "svelte";
  import type { NoteItem } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import { deletedDateLabel, formatNoteDate, notePreview, noteTitle, sortNotes } from "./noteModel";

  let {
    notes,
    deletedNotes = [],
    query = $bindable(""),
    trash = $bindable(false),
    activeId = null,
    compact = false,
    onopen,
    onpin,
    ondelete,
    onrestore,
    onerase,
    oncleartrash,
  }: {
    notes: NoteItem[];
    deletedNotes?: NoteItem[];
    query?: string;
    trash?: boolean;
    activeId?: string | null;
    compact?: boolean;
    onopen: (note: NoteItem, deleted: boolean) => void;
    onpin: (note: NoteItem) => void;
    ondelete: (note: NoteItem) => void;
    onrestore: (note: NoteItem) => void;
    onerase: (note: NoteItem) => void;
    oncleartrash: () => void;
  } = $props();

  const liveSorted = $derived(sortNotes(notes));
  const pinnedNotes = $derived(trash ? [] : liveSorted.filter((n) => n.pinned));
  const regularNotes = $derived(trash ? [] : liveSorted.filter((n) => !n.pinned));
  const rows = $derived(trash ? deletedNotes : liveSorted);
  const openWidth = $derived(compact ? (trash ? 116 : 68) : trash ? 128 : 74);

  let swipedId = $state<string | null>(null);
  let swipedX = $state(0);
  let draggingId = $state<string | null>(null);
  let confirmClear = $state(false);
  let menu = $state<{ note: NoteItem; deleted: boolean; x: number; y: number } | null>(null);
  let menuEl = $state<HTMLElement>();
  let drag: {
    id: string;
    pointerId: number;
    startX: number;
    startY: number;
    base: number;
    lock: "x" | "y" | null;
    moved: boolean;
    note: NoteItem;
    el: HTMLElement;
  } | null = null;
  let suppressClick = false;

  function closeSwipe() {
    swipedId = null;
    swipedX = 0;
  }

  function closeMenu() {
    menu = null;
  }

  $effect(() => {
    void trash;
    closeSwipe();
    closeMenu();
    confirmClear = false;
  });

  function rowOffset(id: string): number {
    return swipedId === id ? swipedX : 0;
  }

  function onPointerDown(e: PointerEvent, note: NoteItem) {
    if (e.button !== 0) return;
    if ((e.target as Element | null)?.closest(".actions")) return;
    closeMenu();
    const base = swipedId === note.id ? swipedX : 0;
    if (swipedId && swipedId !== note.id) closeSwipe();
    drag = {
      id: note.id,
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      base,
      lock: null,
      moved: false,
      note,
      el: e.currentTarget as HTMLElement,
    };
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag || drag.pointerId !== e.pointerId) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.lock) {
      if (Math.hypot(dx, dy) < 7) return;
      drag.lock = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
      if (drag.lock === "y") {
        drag = null;
        return;
      }
      drag.moved = true;
      draggingId = drag.id;
      swipedId = drag.id;
      drag.el.setPointerCapture(e.pointerId);
    }
    const maxPull = openWidth + 44;
    swipedX = Math.max(-maxPull, Math.min(0, drag.base + dx));
  }

  function onPointerEnd(e: PointerEvent) {
    if (!drag || drag.pointerId !== e.pointerId) return;
    const current = drag;
    drag = null;
    draggingId = null;
    if (!current.moved) return;
    suppressClick = true;
    window.setTimeout(() => (suppressClick = false), 80);
    if (current.lock !== "x") return;
    if (!trash && swipedX <= -(openWidth + 36)) {
      closeSwipe();
      ondelete(current.note);
      return;
    }
    if (swipedX <= -openWidth * 0.48) {
      swipedId = current.id;
      swipedX = -openWidth;
    } else {
      closeSwipe();
    }
  }

  function handleClick(note: NoteItem) {
    if (suppressClick) return;
    if (swipedId === note.id && swipedX < -10) {
      closeSwipe();
      return;
    }
    closeSwipe();
    closeMenu();
    onopen(note, trash);
  }

  async function openMenu(e: MouseEvent, note: NoteItem) {
    e.preventDefault();
    e.stopPropagation();
    closeSwipe();
    const width = 148;
    const height = trash ? 84 : 88;
    const x = Math.max(8, Math.min(window.innerWidth - width - 8, e.clientX));
    const y = Math.max(8, Math.min(window.innerHeight - height - 8, e.clientY));
    menu = { note, deleted: trash, x, y };
    await tick();
    menuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus({ preventScroll: true });
  }

  function onMenuCapture(e: KeyboardEvent) {
    if (!menu || e.key !== "Escape" || e.isComposing) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    closeMenu();
  }

  function onMenuKey(e: KeyboardEvent) {
    if (!menu) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      const items = [...(menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];
      if (!items.length) return;
      e.preventDefault();
      const idx = items.indexOf(document.activeElement as HTMLButtonElement);
      const step = e.key === "ArrowDown" ? 1 : -1;
      items[(idx + step + items.length) % items.length]?.focus({ preventScroll: true });
    }
  }

  function onWindowPointerDown(e: PointerEvent) {
    const target = e.target as Element | null;
    if (menu && !target?.closest(".ctx")) closeMenu();
    if (swipedId && !target?.closest(`[data-note-row="${swipedId}"]`)) closeSwipe();
  }

  function chooseMenu(work: () => void) {
    closeMenu();
    work();
  }

  function clearTrash() {
    if (!confirmClear) {
      confirmClear = true;
      return;
    }
    confirmClear = false;
    oncleartrash();
  }

  onMount(() => {
    const closeOnScroll = () => { if (menu) closeMenu(); };
    window.addEventListener("scroll", closeOnScroll, { capture: true, passive: true });
    return () => window.removeEventListener("scroll", closeOnScroll, true);
  });
</script>

<svelte:window onpointerdown={onWindowPointerDown} onkeydowncapture={onMenuCapture} />

{#snippet noteRow(n: NoteItem)}
  {const preview = $derived(notePreview(n.text))}
  {const dateText = $derived(trash ? deletedDateLabel(n.deletedAt) : formatNoteDate(n.updatedAt))}
  {const isOpen = $derived(swipedId === n.id && swipedX < -10)}
  {const shift = $derived(rowOffset(n.id))}
  <div class={["row-wrap", { compact }]} data-note-row={n.id} style:--open={`${openWidth}px`}>
    <div class="actions" style:clip-path={`inset(0 0 0 ${Math.max(0, openWidth + shift)}px)`} aria-hidden={!isOpen} inert={!isOpen}>
      {#if trash}
        <button type="button" class="action restore" tabindex={isOpen ? 0 : -1} onclick={() => { closeSwipe(); onrestore(n); }}>복구</button>
        <button type="button" class="action delete" tabindex={isOpen ? 0 : -1} onclick={() => { closeSwipe(); onerase(n); }}>삭제</button>
      {:else}
        <button type="button" class="action delete" tabindex={isOpen ? 0 : -1} onclick={() => { closeSwipe(); ondelete(n); }}>삭제</button>
      {/if}
    </div>
    <button
      type="button"
      class={["entry", { active: !trash && activeId === n.id, dragging: draggingId === n.id }]}
      style:transform={`translateX(${shift}px)`}
      onclick={() => handleClick(n)}
      oncontextmenu={(e) => void openMenu(e, n)}
      onpointerdown={(e) => onPointerDown(e, n)}
      onpointermove={onPointerMove}
      onpointerup={onPointerEnd}
      onpointercancel={onPointerEnd}
      aria-label={`${noteTitle(n.text)}${n.pinned && !trash ? ", 고정됨" : ""}${dateText ? `, ${dateText}` : ""}`}
    >
      <span class="top">
        {#if n.pinned && !trash}<span class="pin-mark" aria-hidden="true"><Pix name="pin" size={10} /></span>{/if}
        <b>{noteTitle(n.text)}</b>
      </span>
      <span class="meta">
        {#if dateText}<time datetime={trash ? n.deletedAt : n.updatedAt}>{dateText}</time>{/if}
        {#if preview}<span class="preview">{preview}</span>{/if}
      </span>
    </button>
  </div>
{/snippet}

<div class={["memo-list", { compact }]}>
  <div class="search">
    <Pix name="search" size={12} />
    <input type="text" bind:value={query} placeholder={trash ? "삭제한 메모 검색" : "메모 검색"} aria-label={trash ? "삭제한 메모 검색" : "메모 검색"} spellcheck="false" autocomplete="off" />
    {#if query}<button type="button" class="clear-q" aria-label="검색어 지우기" onclick={() => (query = "")}><Pix name="close" size={9} /></button>{/if}
  </div>

  <div class="scroll">
    {#if trash}
      {#each rows as n (n.id)}
        {@render noteRow(n)}
      {:else}
        <p class="empty">{query.trim() ? "검색 결과가 없습니다" : "삭제한 메모가 없습니다"}</p>
      {/each}
    {:else if pinnedNotes.length}
      <div class="section-label">고정됨</div>
      {#each pinnedNotes as n (n.id)}{@render noteRow(n)}{/each}
      {#if regularNotes.length}
        <div class="section-label">메모</div>
        {#each regularNotes as n (n.id)}{@render noteRow(n)}{/each}
      {/if}
    {:else}
      {#each regularNotes as n (n.id)}
        {@render noteRow(n)}
      {:else}
        <p class="empty">{query.trim() ? "검색 결과가 없습니다" : "메모가 없습니다"}</p>
      {/each}
    {/if}
  </div>

  {#if !trash && deletedNotes.length > 0}
    <div class="foot">
      <button type="button" class="trash-link" onclick={() => { query = ""; trash = true; }}>
        <span>최근 삭제</span>
        <span class="count">{deletedNotes.length}</span>
        <Pix name="right" size={10} />
      </button>
    </div>
  {:else if trash && deletedNotes.length > 0}
    <div class="foot split">
      {#if confirmClear}
        <button type="button" class="foot-btn" data-esc onclick={() => (confirmClear = false)}>취소</button>
        <button type="button" class="foot-btn danger" onclick={clearTrash}>모두 영구 삭제</button>
      {:else}
        <button type="button" class="foot-btn danger" onclick={clearTrash}>모두 삭제</button>
      {/if}
    </div>
  {/if}
</div>

{#if menu}
  {const target = $derived(menu)}
  <div
    class="ctx"
    role="menu"
    aria-label="메모 메뉴"
    tabindex="-1"
    bind:this={menuEl}
    style:left={`${target.x}px`}
    style:top={`${target.y}px`}
    onkeydown={onMenuKey}
  >
    {#if target.deleted}
      <button type="button" role="menuitem" onclick={() => chooseMenu(() => onrestore(target.note))}>복구</button>
      <div class="rule" role="separator"></div>
      <button type="button" role="menuitem" class="danger" onclick={() => chooseMenu(() => onerase(target.note))}>영구 삭제</button>
    {:else}
      <button type="button" role="menuitem" onclick={() => chooseMenu(() => onpin(target.note))}>{target.note.pinned ? "고정 해제" : "위에 고정"}</button>
      <div class="rule" role="separator"></div>
      <button type="button" role="menuitem" class="danger" onclick={() => chooseMenu(() => ondelete(target.note))}>삭제</button>
    {/if}
  </div>
{/if}

<style>
  .memo-list { display: flex; flex-direction: column; gap: 8px; min-height: 0; flex: 1; }
  .search { position: relative; display: flex; align-items: center; flex: none; }
  .search > :global(svg) { position: absolute; left: 11px; color: var(--dim); pointer-events: none; opacity: 0.78; }
  .search input { width: 100%; min-height: 32px; height: 32px; padding: 0 30px 0 30px; border-radius: 16px; font-size: 12.5px; }
  .compact .search input { min-height: 30px; height: 30px; font-size: 12px; }
  .clear-q { position: absolute; right: 5px; display: grid; place-items: center; width: 22px; height: 22px; padding: 0; border: 0; border-radius: 50%; background: color-mix(in srgb, var(--text), transparent 84%); color: inherit; }
  .clear-q:hover { background: color-mix(in srgb, var(--text), transparent 72%); }
  .scroll { display: grid; min-width: 0; grid-template-columns: minmax(0, 1fr); grid-auto-rows: max-content; align-content: start; gap: 2px; flex: 1; min-height: 0; overflow-y: auto; margin: 0 -2px; padding: 0 2px; }
  .section-label { padding: 6px 8px 2px; font-size: 11px; font-weight: 650; color: var(--dim); }
  .row-wrap { flex-shrink: 0; min-width: 0; min-height: 44px; position: relative; overflow: hidden; border-radius: 12px; touch-action: pan-y; }
  .actions { position: absolute; inset: 0 0 0 auto; display: flex; width: var(--open); }
  .action { flex: 1; min-width: 0; padding: 0 6px; border: 0; font-size: 12px; font-weight: 600; color: #fff; background: #ff453a; }
  .action.restore { background: #0a82ff; }
  .actions { transition: clip-path 180ms var(--go); }
  .row-wrap:has(.dragging) .actions { transition: none; }
  .entry { min-height: 44px; grid-template-columns: minmax(0, 1fr); position: relative; z-index: 1; display: grid; gap: 2px; width: 100%; padding: 8px 10px; border: 0; border-radius: 12px; background: var(--shell); text-align: left; color: inherit; transition: transform 180ms var(--go), background-color 120ms; }
  .compact .entry { padding: 7px 9px; background: #1d1a14; }
  .entry.dragging { transition: none; }
  .entry:hover { background: var(--hover); }
  .compact .entry:hover { background: #2c271d; }
  .entry.active { background: var(--surface); }
  .top { display: flex; align-items: center; gap: 5px; min-width: 0; }
  .pin-mark { display: grid; place-items: center; flex: none; color: #ffd479; }
  .entry b { flex: 1; min-width: 0; overflow: hidden; font-size: 13px; font-weight: 600; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }
  .compact .entry b { font-size: 12.5px; }
  .meta { display: flex; align-items: center; gap: 7px; min-width: 0; font-size: 11.5px; line-height: 1.3; color: var(--dim); }
  .meta time { flex: none; font-variant-numeric: tabular-nums; }
  .preview { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; opacity: 0.85; }
  .empty { padding: 24px 8px; text-align: center; font-size: 12.5px; color: var(--dim); }
  .foot { flex: none; padding-top: 4px; border-top: 1px solid var(--line); }
  .foot.split { display: flex; gap: 6px; justify-content: flex-end; }
  .trash-link { display: flex; align-items: center; gap: 6px; width: 100%; min-height: 30px; padding: 4px 8px; border: 0; border-radius: 10px; background: none; color: var(--dim); font-size: 12px; }
  .trash-link:hover { background: var(--hover); color: var(--text); }
  .trash-link span:first-child { flex: 1; text-align: left; }
  .count { font-variant-numeric: tabular-nums; }
  .foot-btn { min-height: 28px; padding: 3px 10px; border: 0; border-radius: 14px; background: var(--entry); color: inherit; font-size: 12px; font-weight: 550; }
  .foot-btn:hover { background: var(--hover); }
  .foot-btn.danger { color: #ff6961; }
  .ctx { position: fixed; z-index: 120; min-width: 140px; padding: 5px; border-radius: 13px; background: #2a2a2cf7; color: #ffffffeb; box-shadow: inset 0 0 0 0.5px #ffffff2e, 0 0 0 0.5px #0000008c, 0 9px 24px #00000073; font-size: 13px; }
  :global(:root[data-theme="light"]) .ctx { background: #f6f6f7fa; color: #000000d9; box-shadow: inset 0 0 0 0.5px #ffffff99, 0 0 0 0.5px #00000033, 0 9px 24px #00000040; }
  .ctx button[role="menuitem"] { display: flex; align-items: center; width: 100%; height: 28px; padding: 0 11px; border: 0; border-radius: 8px; background: none; color: inherit; text-align: left; }
  .ctx button[role="menuitem"]:hover, .ctx button[role="menuitem"]:focus-visible { background: #0a82ff; color: #fff; outline: none; }
  .ctx button[role="menuitem"].danger { color: #ff6961; }
  .ctx button[role="menuitem"].danger:hover, .ctx button[role="menuitem"].danger:focus-visible { background: #ff453a; color: #fff; }
  .rule { height: 1px; margin: 4px 10px; background: #ffffff26; }
  :global(:root[data-theme="light"]) .entry { background: var(--surface); }
  :global(:root[data-theme="light"]) .ctx .rule { background: #0000001f; }
  :global(:root[data-contrast="high"]) .ctx { background: Canvas; color: CanvasText; box-shadow: 0 0 0 1.5px CanvasText; }
  :global(:root[data-contrast="high"]) .entry { border: 1px solid var(--line); }
</style>
