<script lang="ts">
  /** What unfolds out of a tile of the Dock: a memo, a calculator, the clock with timer and alarms, or music. */
  import Forecast from "./shelf/Forecast.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type TimerPlan, type TimerView } from "./lib/api";
  import { tick } from "./lib/tick";
  import { filled, hueOf } from "./shelf/level";
  import Level from "./shelf/Level.svelte";
  import ListCard from "./shelf/ListCard.svelte";
  import MediaCard from "./shelf/MediaCard.svelte";
  import { lists, type ListTile } from "./shelf/tiles";
  import Ground from "./look/Ground.svelte";
  import type { Name } from "./look/light";
  import { flow, push } from "./look/light.svelte";
  import { back } from "./look/alive";
  import Pix from "./look/Pix.svelte";
  import { run } from "./look/cards";
  import { KEYS, press, spoken, START, type Sum } from "./shelf/sum";
  import Alarms from "./today/Alarms.svelte";
  import Gate from "./today/Gate.svelte";
  import { live, today } from "./today/items";
  import NoteList from "./today/NoteList.svelte";
  import { isNewNoteKey, isNoteEmpty, newNoteShortcutLabel, noteBody, noteTitle } from "./today/noteModel";
  import type { NoteItem } from "./lib/api";

  let { tile, act }: { tile: ListTile | "calendar" | "weather" | "memo" | "calc" | "clock" | "media"; act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let box = $state({ w: 290, h: 330 });
  const close = () => void call("slide.hide", {}).catch(() => {});
  let area = $state<HTMLTextAreaElement>();

  // ---- memo: saved as it is written, with list view, pin, search and Recently Deleted
  const MAC = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
  const shortcut = newNoteShortcutLabel(MAC);
  let notes = $state<NoteItem[]>([]);
  let deletedNotes = $state<NoteItem[]>([]);
  let listOpen = $state(false);
  let memoTrash = $state(false);
  let memoQuery = $state("");
  let previewDeleted = $state(false);
  let id = $state<string | null>(localStorage.getItem("tile.memo") || null);
  let text = $state("");
  let pinned = $state(false);
  let dirty = false, timer = 0;
  let saving: Promise<void> = Promise.resolve();
  // svelte-ignore state_referenced_locally
  if (tile === "memo") live("note", (l) => {
    if (!memoQuery.trim()) notes = l;
    if (!dirty && !previewDeleted) {
      const current = id ? l.find((n) => n.id === id) : undefined;
      if (current) show(current, false);
      else if (id && !memoQuery.trim()) show(null, false);
    }
  });
  async function loadMemoLists() {
    if (tile !== "memo") return;
    try {
      const [liveList, delList] = await Promise.all([
        call("items.list", { kind: "note", today: today(), query: !memoTrash && memoQuery.trim() ? memoQuery.trim() : null }),
        call("items.list", { kind: "note", today: today(), query: memoTrash && memoQuery.trim() ? memoQuery.trim() : null, deleted: true }),
      ]);
      notes = liveList as NoteItem[];
      deletedNotes = delList as NoteItem[];
    } catch { /* Off or closing. */ }
  }
  function keepTileCache(noteId: string | null, noteText: string) {
    localStorage.setItem("tile.memo", noteId ?? "");
    localStorage.setItem("tile.memo.text", noteText.trim() ? noteTitle(noteText) : "");
  }
  function show(n: NoteItem | null, deleted = false) {
    id = n?.id ?? null;
    previewDeleted = deleted;
    text = n?.text ?? "";
    pinned = Boolean(n?.pinned);
    dirty = false;
    if (!deleted) keepTileCache(id, text);
  }
  function wrote() {
    if (previewDeleted) return;
    dirty = true;
    push(null, 0, -90);
    clearTimeout(timer);
    timer = window.setTimeout(() => void save(false), 350);
  }
  const save = (discardEmpty = false) => (saving = saving.then(() => storeMemo(discardEmpty)));
  async function storeMemo(discardEmpty: boolean) {
    clearTimeout(timer);
    timer = 0;
    if (previewDeleted) return;
    const now = text;
    const currentId = id;
    if (isNoteEmpty(now)) {
      dirty = false;
      if (discardEmpty && currentId) {
        await call("items.erase", { id: currentId, onlyEmpty: true }).catch(() => {});
        if (id === currentId) show(null, false);
      }
      return;
    }
    if (!dirty && currentId) return;
    await act(async () => {
      const saved = await call("items.put", {
        kind: "note",
        id: currentId,
        body: noteBody(now, { project: notes.find((n) => n.id === currentId)?.project, pinned }),
      });
      id = saved;
      if (text === now) dirty = false;
      keepTileCache(saved, now);
    });
  }
  async function toggleList() {
    if (!listOpen) {
      await save(true);
      memoTrash = false;
      memoQuery = "";
      listOpen = true;
      await loadMemoLists();
    } else {
      listOpen = false;
      memoTrash = false;
      area?.focus();
    }
  }
  const place = $derived(notes.findIndex((note) => note.id === id));
  function other(index: number) {
    const note = notes[index];
    if (note) void openNote(note, false);
  }
  async function openNote(n: NoteItem, deleted: boolean) {
    await save(true);
    show(n, deleted);
    listOpen = false;
    push(null, 0, -600);
    if (!deleted) setTimeout(() => area?.focus(), 40);
  }
  async function fresh() {
    await save(true);
    listOpen = false;
    memoTrash = false;
    show(null, false);
    push(null, 0, 900);
    setTimeout(() => area?.focus(), 40);
  }
  async function togglePin() {
    if (previewDeleted || isNoteEmpty(text)) return;
    pinned = !pinned;
    dirty = true;
    await save(false);
    await loadMemoLists();
  }
  const togglePinRow = (n: NoteItem) => act(async () => {
    await call("items.put", { kind: "note", id: n.id, body: noteBody(n.text, { project: n.project, pinned: !n.pinned }) });
    if (id === n.id) pinned = !n.pinned;
    await loadMemoLists();
  });
  const deleteNote = (n: NoteItem) => act(async () => {
    if (id === n.id) { clearTimeout(timer); timer = 0; dirty = false; show(null, false); }
    await call("items.delete", { id: n.id });
    await loadMemoLists();
  });
  const restoreNote = (n: NoteItem) => act(async () => {
    await call("items.restore", { id: n.id });
    if (previewDeleted && id === n.id) { show(n, false); listOpen = false; }
    await loadMemoLists();
  });
  const eraseNote = (n: NoteItem) => act(async () => {
    await call("items.erase", { id: n.id, onlyDeleted: true });
    if (previewDeleted && id === n.id) { show(null, false); listOpen = true; }
    await loadMemoLists();
  });
  const clearTrash = () => act(async () => {
    await call("notes.clear_deleted", {});
    memoTrash = false;
    await loadMemoLists();
  });
  $effect(() => {
    if (tile !== "memo") return;
    void memoQuery;
    void memoTrash;
    if (!listOpen) return;
    const wait = window.setTimeout(() => void loadMemoLists(), 80);
    return () => clearTimeout(wait);
  });

  // ---- calculator
  let sum = $state<Sum>(((s) => { try { return { ...START, ...JSON.parse(s ?? "{}") } as Sum; } catch { return START; } })(localStorage.getItem("tile.calc")));
  let hit = $state("");
  function touch(k: string) {
    sum = press(sum, k);
    localStorage.setItem("tile.calc", JSON.stringify(sum));
    hit = k; setTimeout(() => { if (hit === k) hit = ""; }, 130);
    // The light goes from the key up to the figure, and rushes when the result comes.
    const at = KEYS.findIndex((x) => x[0] === k), col = at % 4;
    push(null, (1.5 - col) * 60, k === "=" ? -1100 : -260);
  }
  function typed(e: KeyboardEvent) {
    if (tile === "memo" && isNewNoteKey(e)) {
      e.preventDefault();
      e.stopPropagation();
      void fresh();
      return;
    }
    if (tile !== "calc" || e.metaKey || e.ctrlKey) return;
    const k = { Enter: "=", "*": "×", "/": "÷", "-": "−", Backspace: "⌫", Delete: "AC", c: "AC", C: "AC", ",": "." }[e.key] ?? e.key;
    if (k !== "⌫" && !KEYS.some((x) => x[0] === k)) return;
    e.preventDefault(); touch(k);
  }

  // ---- clock
  let side = $state<"timer" | "alarm">(localStorage.getItem("tile.clock") === "alarm" ? "alarm" : "timer");
  const turnTo = (to: typeof side) => { push(null, to === "alarm" ? 900 : -900, 0); side = to; localStorage.setItem("tile.clock", to); };
  let view = $state<TimerView | null>(null);
  let seen = $state(!document.hidden);
  let heard = 0, ran = $state(0), minutes = $state(10);
  const take = (v: TimerView) => { view = v; heard = performance.now(); ran = 0; };
  const goes = $derived(!!view && view.phase !== "idle" && view.phase !== "complete");
  const total = $derived.by(() => { const p = view?.plan; return !p || p.kind === "stopwatch" ? 0 : p.seconds; });
  const left = $derived(!goes || !view ? minutes * 60 : view.remaining === null ? view.elapsed + ran : Math.max(0, view.remaining - ran));
  /** How far the light has risen in the face: the minutes that are chosen, then the time that has passed. */
  const share = $derived(goes ? filled(view, ran) : minutes / 60);
  // The light runs out of the face, down to the tile on the Dock.
  const start = (plan: TimerPlan) => act(async () => { take(await call("timer.start", { plan })); push(null, 0, 1500); });
  const choose = (m: number) => { if (m === minutes) return; push(null, 0, (minutes - m) * 30); minutes = m; tick(); };
  const go = (name: "timer.pause" | "timer.resume" | "timer.reset") => act(async () => { take(await call(name, {})); });
  onMount(() => {
    if (tile !== "clock") return;
    const load = () => void call("timer.view", {}).then(take, () => {});
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "timer.changed") take(payload as TimerView); }, load);
    return () => { void stop.then((f) => f()); };
  });
  // Only while there is something to count and somebody can see it.
  $effect(() => {
    if (tile !== "clock" || !seen || view?.phase !== "running") return;
    const count = () => { ran = (performance.now() - heard) / 1000; };
    count();
    const beat = setInterval(count, 200);
    return () => clearInterval(beat);
  });
  onMount(() => {
    if (tile === "memo") void loadMemoLists();
    const stop = subscribe(({ type, payload }) => {
      if (type === "items.changed" && tile === "memo" && (payload as { kind?: string } | null)?.kind === "note") void loadMemoLists();
      else if (type === "slide.visibility") {
        if ((payload as { visible: boolean }).visible) { arrive(); if (tile === "memo") void loadMemoLists(); }
        else void save(true);
      }
    }, () => { if (tile === "memo") void loadMemoLists(); });
    arrive();
    return () => { void save(true); void stop.then((f) => f()); };
  });
  function arrive() { flow(0, -1); if (!listOpen && !previewDeleted) setTimeout(() => area?.focus(), 60); }
  /** Turned with the finger, five minutes to a mark. */
  function dial(e: PointerEvent) {
    if (e.button !== 0 || goes) return;
    const el = e.currentTarget as HTMLElement, r = el.getBoundingClientRect();
    const set = (p: PointerEvent) => {
      const a = (Math.atan2(p.clientX - r.left - r.width / 2, r.top + r.height / 2 - p.clientY) / (2 * Math.PI) + 1) % 1;
      const m = Math.max(1, Math.round(a * 60) || 60);
      // Not over the top by accident: from the end it stays at the end.
      if (Math.abs(m - minutes) < 40) choose(m);
    };
    el.setPointerCapture(e.pointerId); set(e);
    el.addEventListener("pointermove", set);
    const end = () => el.removeEventListener("pointermove", set);
    el.addEventListener("pointerup", end, { once: true }); el.addEventListener("pointercancel", end, { once: true });
  }
  function dialKey(e: KeyboardEvent) { const by = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 5, PageDown: -5 }[e.key]; if (!by || goes) return; e.preventDefault(); choose(Math.min(60, Math.max(1, minutes + by))); }
  const home = $derived.by((): readonly [number, number] => (tile === "clock" && side === "timer" ? [box.w / 2, 146] : tile === "calc" ? [box.w * 0.72, 92] : [box.w * 0.5, tile === "memo" ? box.h * 0.5 : box.h * 0.2]));
  const hue = $derived<Name>(tile === "calendar" ? "rose" : tile === "weather" ? "sky" : tile === "memo" ? "sun" : tile === "calc" ? "sky" : tile === "media" ? "rose" : side === "alarm" ? "coral" : (goes && hueOf(view) === "lime") ? "lime" : "ember");
  const NAMES = { calendar: "달력", weather: "날씨", files: lists.files[0], shots: lists.shots[0], projects: lists.projects[0], runs: lists.runs[0], memo: "메모", calc: "계산기", clock: "시계", media: "음악" } as const;
</script>

<svelte:document onvisibilitychange={() => { seen = !document.hidden; }} />

<svelte:window onkeydown={typed} onkeydowncapture={(e) => { if (e.key === "Escape" && !e.isComposing) { e.preventDefault(); e.stopImmediatePropagation(); if (!back()) close(); } }} />

<Ground {hue} x={(home[0] + 31) / (box.w + 62)} y={home[1] / box.h} rx={tile === "clock" ? 0.8 : 1.1} ry={tile === "memo" ? 0.7 : 0.55} rest={tile === "clock" && side === "timer" ? 0.36 : 0.46} full={1} />
<div class="root" aria-hidden="true"></div>
<div class={["tile", tile]} bind:clientWidth={box.w} bind:clientHeight={box.h}>
  <header class={{ memo: tile === "memo" }}>
    {#if tile === "memo"}
      {#if listOpen && memoTrash}
        <button type="button" data-esc aria-label="메모 목록" title="메모 목록" onclick={() => { memoQuery = ""; memoTrash = false; }}><Pix name="left" size={11} /></button>
      {:else}
        <button type="button" aria-label={listOpen ? "메모 편집으로" : "메모 목록"} aria-pressed={listOpen} title="메모 목록" onclick={() => void toggleList()}><Pix name="list" size={11} /></button>
      {/if}
      <b>{listOpen && memoTrash ? "최근 삭제" : previewDeleted ? "최근 삭제" : "메모"}</b><span></span>
      {#if !listOpen && !previewDeleted}
        <button type="button" aria-label="?? ??" disabled={!notes.length || place === 0} onclick={() => other(place < 0 ? 0 : place - 1)}><Pix name="left" size={11} /></button>
        <button type="button" aria-label="?? ??" disabled={place < 0 || place >= notes.length - 1} onclick={() => other(place + 1)}><Pix name="right" size={11} /></button>
        <button type="button" aria-pressed={pinned} aria-label={pinned ? "고정 해제" : "위에 고정"} title={pinned ? "고정 해제" : "위에 고정"} disabled={isNoteEmpty(text)} onclick={() => void togglePin()}><Pix name="pin" size={10} /></button>
        {#if id}<button type="button" class="danger" aria-label="삭제" title="삭제" onclick={() => { if (!id) return; const cur = notes.find((n) => n.id === id) ?? { id, text, updatedAt: new Date().toISOString() }; void deleteNote(cur); }}><Pix name="close" size={10} /></button>{/if}
      {/if}
      {#if !(listOpen && memoTrash)}
        <button type="button" aria-label="새 메모" title={`새 메모 (${shortcut})`} onclick={() => void fresh()}><Pix name="plus" size={11} /></button>
      {/if}
    {:else}
      <Pix name={tile === "calendar" ? "schedule" : tile === "weather" ? "weather" : tile === "clock" || tile === "calc" ? tile : tile === "media" ? "music" : lists[tile][1]} size={13} /><b>{NAMES[tile]}</b><span></span>
      {#if tile === "clock"}<div class="seg" role="radiogroup" aria-label="시계">{#each [["timer", "타이머"], ["alarm", "알람"]] as const as [k, name] (k)}<button type="button" role="radio" aria-checked={side === k} onclick={() => turnTo(k)}>{name}</button>{/each}</div>{/if}
    {/if}
    {#if tile === "shots" || tile === "files"}
      <button type="button" aria-label="폴더 열기" title="폴더 열기" onclick={() => act(async () => {
        await call("tray.act", { shots:tile === "shots", path:"", what:"reveal" });
      })}><Pix name="folder" size={13} /></button>
    {/if}
    <button type="button" aria-label="접기" title="접기" onclick={close}><Pix name="down" size={11} /></button>
  </header>

  {#if tile === "calendar" || tile === "weather"}
    <Forecast {tile} />
  {:else if tile === "memo"}
    <Gate id="focus" pic="notes" name="메모" hue="sun" {act}>
      {#if listOpen}
        <NoteList
          compact
          {notes}
          {deletedNotes}
          activeId={id}
          bind:query={memoQuery}
          bind:trash={memoTrash}
          onopen={(n, d) => void openNote(n, d)}
          onpin={(n) => void togglePinRow(n)}
          ondelete={(n) => void deleteNote(n)}
          onrestore={(n) => void restoreNote(n)}
          onerase={(n) => void eraseNote(n)}
          oncleartrash={() => void clearTrash()}
        />
      {:else}
        <textarea bind:this={area} bind:value={text} oninput={wrote} onblur={() => void save(false)} readonly={previewDeleted} aria-label={previewDeleted ? "삭제된 메모" : "메모"} placeholder="메모" spellcheck="false"></textarea>
        {#if previewDeleted && id}
          {const current = $derived(deletedNotes.find((n) => n.id === id))}
          {#if current}
            <div class="line">
              <button class="btn" type="button" onclick={() => void restoreNote(current)}>복구</button>
              <button class="btn danger" type="button" onclick={() => void eraseNote(current)}>영구 삭제</button>
            </div>
          {/if}
        {/if}
      {/if}
    </Gate>
  {:else if tile === "calc"}
    <div class="out"><small>{sum.said}</small><small>{sum.line}</small><output aria-live={hit === "=" ? "polite" : "off"} aria-label={spoken(sum)} style:font-size={`${Math.min(46, 330 / Math.max(7, sum.shown.length))}px`}>{sum.shown}</output></div>
    <div class="keys">{#each KEYS as [k, name, kind] (k)}<button type="button" class={[kind, { hit: hit === k }]} aria-label={name} onclick={() => touch(k)}>{k}</button>{/each}</div>
  {:else if tile === "media"}
    <MediaCard onmove={(x, y) => push(null, x, y)} />
  {:else if tile !== "clock"}
    <ListCard {tile} />
  {:else if side === "timer"}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="face" role={goes ? "timer" : "slider"} tabindex={goes ? -1 : 0} aria-label={goes ? `${run(Math.ceil(left))} ${total ? "남음" : "지남"}` : "타이머"} aria-valuemin={goes ? undefined : 1} aria-valuemax={goes ? undefined : 60} aria-valuenow={goes ? undefined : minutes} aria-valuetext={goes ? undefined : `${minutes}분`} onpointerdown={dial} onkeydown={dialKey}>
      <div class="fill"><Level hue={hue} phase={view?.phase ?? "idle"} live={seen} /></div>
      <svg viewBox="0 0 188 188" aria-hidden="true">{#each { length: 60 } as _, i (i)}<line x1="94" x2="94" y1={i % 5 ? 8 : 5} y2={i % 5 ? 14 : 17} class={{ on: i / 60 < share - 1e-6 }} transform={`rotate(${i * 6} 94 94)`} />{/each}<circle cx={94 + Math.sin(share * 2 * Math.PI) * 66} cy={94 - Math.cos(share * 2 * Math.PI) * 66} r="5.5" /></svg>
      <strong aria-hidden="true">{run(Math.ceil(left))}</strong><small>{goes ? (view?.phase === "paused" ? "일시 정지" : view?.resting ? "쉬는 시간" : view?.plan?.kind === "stopwatch" ? "스톱워치" : "집중") : "타이머"}</small></div>
    {#if goes}
      <div class="line"><button class="btn" type="button" onclick={() => go("timer.reset")}>종료</button><button class="btn strong" type="button" onclick={() => go(view?.phase === "paused" ? "timer.resume" : "timer.pause")}>{view?.phase === "paused" ? "계속" : "일시 정지"}</button></div>
    {:else}
      <div class="chips">{#each [5, 10, 15, 25, 50] as m (m)}<button type="button" aria-label={`${m}분`} aria-pressed={minutes === m} onclick={() => choose(m)}>{m}</button>{/each}</div>
      <button class="btn strong" type="button" onclick={() => start({kind:"countdown",seconds:minutes*60})}>시작</button>
    {/if}
  {:else}<div class="scroll"><Gate id="focus" pic="alarm" name="알람" hue="coral" {act}><Alarms {act} onmove={(by) => push(null, 0, by * -260)} /></Gate></div>{/if}
</div>

<style>
  /* Where it stands on the Dock it is as black as the Dock, so that nobody sees where one ends. */
  .root { position: fixed; inset: auto 0 0; z-index: -1; height: 104px; background: linear-gradient(to top, #000 14px, #0000); pointer-events: none; }
  /* The hollows at both sides belong to the form, not to the page. */
  .tile { position: fixed; inset: 0 var(--end); display: flex; flex-direction: column; gap: 10px; padding: 12px 14px 8px; color: #fff; --text: #fff; --dim: #ffffffd6; --line: #ffffff24; --hover: #ffffff1f; --entry: #ffffff1a; --selected: #fff; --on-selected: #0a0c11; --focus: #fff; --surface: #ffffff1f; color-scheme: dark; }
  header { display: flex; align-items: center; gap: 7px; height: 26px; font-size: 12.5px; } header.memo { gap: 5px; } header span { flex: 1; } header > button { display: grid; place-items: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: 50%; background: #ffffff14; } header > button:hover:not(:disabled) { background: #ffffff2e; } header > button[aria-pressed="true"] { background: #fff; color: #0a0c11; } header > button.danger:hover:not(:disabled) { background: #ff453a40; color: #ff6961; } header > button:disabled { opacity: 0.35; }
  .line .btn.danger { color: #ff6961; }
  .seg button { min-height: 24px; padding: 0 11px; font-size: 12px; } .line .seg { border-radius: 19px; } .line .seg button { min-height: 32px; border-radius: 16px; }
  textarea { flex: 1; min-height: 0; padding: 13px 14px; border: 0; border-radius: 17px; background: #ffffff12; color: inherit; font: inherit; font-size: 15px; line-height: 1.5; resize: none; user-select: text; -webkit-user-select: text; } textarea:focus-visible { outline: none; background: #ffffff1a; }
  .out { display: grid; align-content: end; justify-items: end; flex: 1; min-height: 0; padding: 0 6px; font-variant-numeric: tabular-nums; } .out small { min-height: 17px; font-size: 12px; color: var(--dim); } output { font-weight: 300; line-height: 1.15; user-select: text; -webkit-user-select: text; }
  .keys { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; } .keys button { height: 50px; border: 0; border-radius: 25px; background: #ffffff1c; font-size: 20px; transition: transform var(--press), background-color var(--press); } .keys button:hover { background: #ffffff2b; } .keys button:is(:active, .hit) { background: #ffffff57; transform: scale(0.94); } .keys .soft { background: #ffffff3b; font-size: 16px; } .keys .do { background: var(--l4, #ffffff4d); font-weight: 700; } .keys .do:last-child { background: #fff; color: #0a0c11; } .keys .do:is(:active, .hit) { background: #fff; color: #0a0c11; } .keys .wide { grid-column: span 2; }
  .face { position: relative; width: 188px; height: 188px; margin: 6px auto 0; border-radius: 50%; touch-action: none; } .face > svg { position: absolute; inset: 0; } .fill { position: absolute; inset: 0; overflow: hidden; border-radius: 50%; background: #0006; } line { stroke: #fff; stroke-width: 1.8; opacity: 0.28; } line.on { opacity: 1; } circle { fill: #fff; } strong { position: absolute; inset: 0; display: grid; place-content: center; font-size: 38px; font-weight: 300; font-variant-numeric: tabular-nums; } .face small { position: absolute; left: 0; right: 0; top: 122px; font-size: 11.5px; text-align: center; color: var(--dim); }
  .line { display: flex; gap: 8px; margin-top: auto; } .line .btn { flex: 1; min-height: 38px; border-radius: 19px; }
  .chips { display: flex; gap: 6px; } .chips button { flex: 1; height: 34px; border: 0; border-radius: 17px; background: #ffffff1a; } .chips [aria-pressed="true"] { background: #ffffff4d; font-weight: 650; }
  .scroll { display: grid; gap: 10px; align-content: start; flex: 1; min-height: 0; margin: 0 -6px; padding: 0 6px; overflow-y: auto; }
</style>
