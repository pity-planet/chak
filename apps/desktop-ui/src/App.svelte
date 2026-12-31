<script lang="ts">
  /** The settings window: every setting of the app, one page for each thing by its name, and a search over all of them. */
  import { onMount, tick, type Component } from "svelte";
  import { call, DEFAULT_SETTINGS, subscribe, type Module, type Settings, type Status } from "./lib/api";
  import Lazy from "./lib/Lazy.svelte";
  import { josa } from "./lib/josa";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";
  import { back } from "./look/alive";
  import Ground from "./look/Ground.svelte";
  import { pageHue } from "./look/hues";
  import { flow, light, placeOf } from "./look/light.svelte";
  import { paint } from "./look/paint";
  import Pix from "./look/Pix.svelte";
  import Gate from "./today/Gate.svelte";
  import Today from "./Today.svelte";
  import { along, find, GROUPS, isPage, pageOf, PAGES, SETTINGS, type Act, type Hit, type PageId } from "./settings/index";
  import Frame from "./look/Frame.svelte";
  import { mac } from "./settings/prefs.svelte";

  type Body = () => Promise<{ default: Component<{ act: Act }> }>;
  const BODIES: Partial<Record<PageId, Body>> = {
    permissions: () => import("./settings/Permissions.svelte"), taskbar: () => import("./settings/Taskbar.svelte"), iphone: () => import("./settings/Iphone.svelte"), dock: () => import("./DockLook.svelte"), menubar: () => import("./MenuBar.svelte"), panel: () => import("./settings/Panel.svelte"), windows: () => import("./settings/Windows.svelte"), music: () => import("./Music.svelte"), songs: () => import("./settings/Songs.svelte"),
    pad: () => import("./settings/Pad.svelte"), edges: () => import("./settings/Edges.svelte"), dial: () => import("./settings/Dial.svelte"), ring: () => import("./settings/Ring.svelte"), hotkeys: () => import("./settings/Hotkeys.svelte"), keys: () => import("./settings/Keys.svelte"),
    today: () => import("./settings/Today.svelte"), search: () => import("./settings/Search.svelte"), files: () => import("./settings/Files.svelte"), storage: () => import("./settings/Storage.svelte"), recall: () => import("./settings/Recall.svelte"), atlas: () => import("./Atlas.svelte"), projects: () => import("./settings/Projects.svelte"), bureau: () => import("./Bureau.svelte"), flow: () => import("./Flow.svelte"), operator: () => import("./Operator.svelte"), pomodoro: () => import("./Pomodoro.svelte"),
    usage: () => import("./settings/Plans.svelte"), ai: () => import("./Ai.svelte"), share: () => import("./settings/Share.svelte"), remote: () => import("./Remote.svelte"), look: () => import("./settings/Look.svelte"), activity: () => import("./settings/Activity.svelte"), general: () => import("./settings/General.svelte"),
  };
  /** What a page can open at once. The others are the thing itself. */
  const OPENS: Partial<Record<PageId, () => Promise<unknown>>> = {
    panel: () => call("slide.toggle", {}), windows: () => call("slide.toggle", { page: "windows" }), dial: () => call("quick.toggle", { page: "dial" }), today: () => call("slide.toggle", { page: "today" }), search: () => call("palette.toggle", {}), files: () => call("drop.toggle", {}), shot: () => call("shot.start", { mode: "area" }),
    recall: () => call("slide.toggle", { page: "recall" }), projects: () => call("slide.toggle", { page: "layouts" }), pomodoro: () => call("slide.toggle", { page: "pomodoro" }), usage: () => call("slide.toggle", { page: "progress" }),
  };

  const first = location.hash.slice(1);
  let page = $state<PageId>(isPage(first, mac) ? first : "overview");
  let status = $state<Status>();
  import Welcome from "./Welcome.svelte";
  const lessons = [
    ["edges", "가장자리를 한 번 더 밀어 보세요"],
    ["windows", "검색에서 Alt+Enter로 Slide Over를 열어 보세요"],
    ["iphone", "아이폰 화면을 이 PC에서 열어 보세요"],
    ["search", "검색 창에서 앱을 찾아보세요"],
    ["shot", "스크린샷으로 창 하나를 찍어 보세요"],
    ["share", "기기 함께 쓰기로 파일을 보내 보세요"],
  ] as const;
  let step = $state(-1);
  let used = $state<string[]>([]);
  let explore = $state(false);
  let started = "";
  const unseen = $derived(lessons.filter(([id]) => !used.includes(id) && listed.some(p => p.id === id && (!p.module || modules.some(m => m.id === p.module && m.built)))));
  function dismiss() {
    explore = false;
    localStorage.setItem("tour.closed", "yes");
  }
  function welcome() { step = 0; }
  function tried(id: string) {
    if (id === "edges" && step === 1) step = 2;
    if (mac || used.includes(id)) return;
    used.push(id);
    localStorage.setItem("tour." + id, "yes");
  }
  function begin() {
    if (mac || !status || status.demo || status.perf) return;
    if (!started) {
      started = status.tourStart || "old";
      used = lessons.map(([id]) => id).filter(id => localStorage.getItem("tour." + id));
      if (status.tourStart && localStorage.getItem("tour.welcome") !== started) {
        localStorage.setItem("tour.welcome", started);
        welcome();
      }
    }
    explore = !!status.tourStart && Date.now() / 86400000 < Number(started) + 14 && !localStorage.getItem("tour.closed");
  }
  let modules = $state<Module[]>([]);
  let settings = $state<Settings>(DEFAULT_SETTINGS);
  let notice = $state("");
  let failed = $state("");
  let query = $state("");
  const here = $derived(pageOf(page));
  const on = $derived(!here.module || modules.some((m) => m.id === here.module && m.enabled));
  const others = $derived(along(here, mac));
  const hits = $derived(find(query, mac));
  /** The settings of this page by their names. */
  const names = $derived([...new Set(SETTINGS.filter(([p]) => p === page).map(([, name]) => name))]);
  const listed = PAGES.filter((p) => (mac ? !p.windows : !p.mac));

  $effect(() => paint(settings));

  // What went well is said for a few seconds. What went wrong stays until the next thing is done.
  let bad = $state(false);
  $effect(() => {
    if (!notice || bad) return;
    const timer = setTimeout(() => (notice = ""), 4000);
    return () => clearTimeout(timer);
  });

  /** Runs a user action and shows the host's own reason when it is refused. */
  let autoShot = $state(true);
  $effect(() => {
    if (page === "shot") void act(async () => { autoShot = await call("shot.auto", {}); });
  });
  const act: Act = async (work, done = "") => {
    notice = "";
    bad = false;
    try {
      const said = await work();
      notice = typeof said === "string" ? said : done;
    } catch (e) {
      bad = true;
      notice = e instanceof Error ? e.message : "처리하지 못했습니다.";
    }
  };

  async function reload() {
    try {
      [status, settings, modules] = await Promise.all([call("app.status", {}), call("settings.get", {}), call("modules.list", {})]);
      begin();
      failed = "";
    } catch (e) {
      failed = e instanceof Error ? e.message : "상태를 읽지 못했습니다.";
    }
  }

  function go(next: PageId) {
    if (!isPage(next, mac)) return;
    const place = (p: PageId) => PAGES.findIndex(({ id }) => id === p), down = place(next) >= place(page);
    page = next;
    setTimeout(() => flow(0, down ? 1 : -1), 30);
    notice = "";
  }

  /** The light stays with the chosen page in the list, and goes for a moment to a setting that was looked for. */
  let spot = $state({ x: 0.1, y: 0.16 });
  const home = () => requestAnimationFrame(() => { spot = placeOf(document.getElementById(`nav-${page}`)) ?? spot; });
  $effect(() => { const id = page; if (query) return; document.getElementById(`nav-${id}`)?.scrollIntoView({ block: "nearest" }); home(); });
  let content = $state<HTMLElement>();
  const nameOf = (row: Element) => row.querySelector(".grow")?.textContent?.trim() ?? row.textContent?.trim() ?? "";
  function rowOf(name: string): HTMLElement | undefined {
    const rows = [...(content?.querySelectorAll<HTMLElement>(".row") ?? [])];
    return rows.find((r) => nameOf(r).startsWith(name)) ?? rows.find((r) => [...r.querySelectorAll("[aria-label]")].some((e) => e.getAttribute("aria-label") === name)) ?? [...(content?.querySelectorAll<HTMLElement>("h2") ?? [])].find((h) => h.textContent?.trim() === name);
  }
  let looking = 0;
  async function pick(hit: Hit) {
    const mine = ++looking;
    query = "";
    go(hit.page);
    await tick();
    if (!hit.of) return document.getElementById(`nav-${hit.page}`)?.focus();
    // The code of a page and what it shows come a moment later.
    for (let i = 0; i < 40 && mine === looking; i++) {
      const row = rowOf(hit.name);
      if (row) {
        row.scrollIntoView({ block: "center" });
        row.classList.add("found");
        spot = placeOf(row) ?? spot;
        row.querySelector<HTMLElement>("button, input, select")?.focus({ preventScroll: true });
        setTimeout(() => { row.classList.remove("found"); if (mine === looking) home(); }, 1800);
        return;
      }
      await new Promise((r) => setTimeout(r, 50));
    }
  }

  let frames = 0;
  let framesAtHide = 0;
  const painted = () =>
    requestAnimationFrame(() => requestAnimationFrame(() => void call("diag.painted", { framesWhileHidden: framesAtHide })));

  onMount(() => {
    window.addEventListener("tour", welcome);
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    const stop = subscribe(
      ({ type, payload }) => {
        const p = (payload ?? {}) as Record<string, unknown>;
        if (type === "tour.edge") tried("edges");
        if (type === "shot.changed" && p["id"]) tried("shot");
        if (type === "slide.flow" && p["way"] === "come" && p["page"] === "palette") tried("search");
        if (type === "iphone.changed" && p["seen"]) tried("iphone");
        if (type === "share.ended" && p["state"] === "done") tried("share");
        if (type === "over.changed" && (p["items"] as {shown:boolean}[])?.some(i => i.shown)) tried("windows");
        if (type === "surface.navigate" && isPage(p["page"], mac)) { query = ""; go(p["page"]); }
        else if (type === "app.paused" && status) status.paused = p["paused"] === true;
        else if (type === "settings.changed") settings = payload as Settings;
        else if (type === "modules.changed") void reload();
        else if (type === "surface.visibility" && status?.perf) {
          if (p["visible"]) {
            framesAtHide = frames;
            painted();
          } else frames = 0;
        }
      },
      () => void reload(),
    );
    void reload().then(() => {
      if (!status?.perf) return;
      const native = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = (cb) => native((t) => { if (document.hidden) frames++; cb(t); });
      painted();
    });
    return () => {
      window.removeEventListener("tour", welcome);
      window.removeEventListener("focus", onFocus);
      void stop.then((f) => f());
    };
  });

  function onWindowKey(e: KeyboardEvent) {
    if (e.isComposing || step >= 0) return;
    if ((e.metaKey || e.ctrlKey) && e.code === "KeyF") { e.preventDefault(); document.getElementById("find")?.focus(); return; }
    if (e.key !== "Escape") return;
    e.preventDefault();
    if (query) query = "";
    else if (!back()) void act(() => call("surface.hide", {}));
  }

  function onNavKey(e: KeyboardEvent, index: number) {
    const step = { ArrowDown: 1, ArrowUp: -1, Home: -index, End: listed.length - 1 - index }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    const next = listed[(index + step + listed.length) % listed.length];
    if (!next) return;
    go(next.id);
    document.getElementById(`nav-${next.id}`)?.focus();
  }
  /** From the field down into what was found, and up again. */
  function onFindKey(e: KeyboardEvent) {
    const all = [...document.querySelectorAll<HTMLElement>(".hit")], at = all.indexOf(document.activeElement as HTMLElement);
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (e.isComposing || !hits.length) return;
    if (by) { e.preventDefault(); if (at + by < 0) document.getElementById("find")?.focus(); else all[Math.min(at + by, all.length - 1)]?.focus(); }
    else if (e.key === "Enter" && at < 0 && hits[0]) { e.preventDefault(); void pick(hits[0]); }
  }
  const setModule = (id: string, enabled: boolean) => act(async () => { await call("modules.set", { id, enabled }); await reload(); });
</script>

<svelte:window onkeydown={onWindowKey} />

<Ground hue={pageHue(page)} x={spot.x * 1.4} y={spot.y} rx={0.86} ry={0.72} rest={0.44} />
{#if !mac}<Frame />{/if}
{#if step >= 0}
  <Welcome bind:step {go} {unseen} {dismiss} />
{/if}
<div class="shell">
  <nav aria-label="설정" class={{ mac }}>
    <div class="top">
      <div class="drag" data-tauri-drag-region></div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="find" onkeydown={onFindKey}><Pix name="search" size={13} /><input id="find" type="text" bind:value={query} placeholder="설정 검색" aria-label="설정 검색" spellcheck="false" autocomplete="off" /></div>
    </div>
    <div class="list">
      {#if !mac && ((explore && unseen.length && !query.trim()) || (unseen.length && query.trim() && "둘러보기 처음 안내 다시 보기".includes(query.trim())))}
        <button class="plate" type="button" onclick={() => step = 5}>둘러보기</button>
      {/if}
      {#if query.trim()}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="hits" onkeydown={onFindKey}>
          {#each hits as h (`${h.page}-${h.name}`)}<button class="hit" type="button" onclick={() => pick(h)}><Pix name={pageOf(h.page).pic} size={16} /><span>{h.name}{#if h.of}<small>{h.of}</small>{/if}</span></button>
          {:else}<p class="dim" role="status">찾지 못했습니다</p>{/each}
        </div>
      {:else}
        {#each GROUPS as [title, pages] (title)}
          <div role="group" aria-label={title || "처음"}>
            {#if title}<p class="title" aria-hidden="true">{title}</p>{/if}
            {#each listed.filter((p) => pages.some((x) => x.id === p.id)) as p (p.id)}
              <button id={`nav-${p.id}`} type="button" class="plate" aria-current={page === p.id ? "page" : undefined} tabindex={page === p.id ? 0 : -1} onclick={() => go(p.id)} onkeydown={(e) => onNavKey(e, listed.indexOf(p))}><Pix name={p.pic} size={16} />{p.name}</button>
            {/each}
          </div>
        {/each}
      {/if}
    </div>
    {#if status?.demo}<div class="foot"><strong class="demo">DEMO</strong></div>{/if}
  </nav>

  <main aria-labelledby="title">
    <div class="drag" data-tauri-drag-region><h1 id="title" data-tauri-drag-region>{here.name}</h1></div>
    <div class="content" bind:this={content}>
      {#key page}
        <section class={{ fill: page === "overview", wide: page === "storage" }}>
          {#if failed}
            <div class="group"><div class="row"><State tone="bad" text="오류" /><span class="grow">{failed}</span><button class="btn" type="button" onclick={reload}>다시 시도</button></div></div>
          {:else if status}
            {#if status.paused}<div class="group paused"><div class="row"><Pix name="pause" size={16} /><span class="grow">모든 기능이 일시 정지되어 있습니다</span><button class="btn strong" type="button" onclick={() => act(() => call("app.pause", { paused: false }))}>계속</button></div></div>{/if}
            {#if here.line && !(here.own && on)}
              <div class="head" {@attach light(() => ({ hue: pageHue(page), x: on ? 0.86 : 0.1, y: 0.5, rx: 0.8, ry: 1.5, rest: on ? 0.46 : 0.2 }))}>
                <Pix name={here.pic} size={26} />
                <p class="grow" id="head-line">{here.line}{#if others.length}<span class="note">{others.length > 2 ? `${others.slice(0, 2).join(", ")} 등과` : josa(others.join(", "), "과")} 함께 켜지고 꺼집니다</span>{/if}</p>
                {#if OPENS[page]}<button class="btn" type="button" disabled={!on || status.paused} onclick={() => act(OPENS[page] ?? (async () => {}))}>열기</button>{/if}
                {#if here.module}{const id = $derived(here.module)}<Switch checked={on} label={here.name} describedby="head-line" onchange={(enabled) => setModule(id, enabled)} />{/if}
              </div>
            {/if}
            {#if page === "overview"}<Gate id="focus" pic="today" name="오늘" {act}><Today {act} wide onset={() => go("today")} /></Gate>
            {:else if page === "features"}<Lazy load={() => import("./settings/Home.svelte")} props={{ act, modules, go }} />
            {:else if here.module && (!on || status.paused)}
              <p class="dim off">{on ? "계속을 누르면" : "켜면"} 바꿀 수 있습니다</p>
              {#if names.length}<div class="group faint" aria-hidden="true">{#each names as name (name)}<div class="row"><span class="grow">{name}</span></div>{/each}</div>{/if}
            {:else}
              {const load = $derived(BODIES[page])}
              {#if load}<Lazy {load} props={{ act }} />{/if}
              {#if page === "shot"}
                <div class="group"><div class="row"><span class="grow">찍으면 바로 저장</span>
                  <Switch checked={autoShot} label="찍으면 바로 저장" onchange={(enabled) => act(async () => { autoShot = await call("shot.auto", { enabled }); })} />
                </div></div>
              {/if}
              {#if here.keys}<h2>단축키</h2><Lazy load={() => import("./settings/Hotkeys.svelte")} props={{ act, only: here.keys }} />{/if}
            {/if}
          {/if}
        </section>
      {/key}
    </div>
    <div class="notice" role="status" aria-live="polite">{notice}</div>
  </main>
</div>

<style>
  .shell { display: grid; grid-template-columns: 200px 1fr; height: 100%; }
  nav { display: flex; flex-direction: column; min-height: 0; }
  .drag { height: 16px; flex: none; } nav.mac .drag { height: 40px; }
  .find { position: relative; padding: 0 12px 8px; } .find :global(svg) { position: absolute; left: 25px; top: 9px; opacity: 0.7; } .find input { width: 100%; min-height: 31px; padding-left: 36px; }
  .list { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 12px 16px; mask: linear-gradient(transparent, #000 8px calc(100% - 18px), transparent); -webkit-mask: linear-gradient(transparent, #000 8px calc(100% - 18px), transparent); }
  .title { margin: 14px 12px 4px; color: var(--dim); font-size: 11px; font-weight: 600; }
  .list button { display: flex; align-items: center; gap: 11px; width: 100%; min-height: 31px; scroll-margin: 30px; padding: 0 12px; border: 0; border-radius: 17px; background: none; text-align: left; transition: background-color var(--press), color 160ms; }
  .list button:hover:not([aria-current]) { background: var(--hover); }
  .hit { padding-block: 6px !important; } .hit span { min-width: 0; line-height: 1.25; } .hit small { display: block; color: var(--dim); font-size: 11px; } .hits p { padding: 8px 12px; }
  .grow { flex: 1; min-width: 0; }
  .foot { padding: 8px 22px 12px; } .demo { padding: 1px 6px; border-radius: 6px; background: #e7af73; color: #17181b; font-size: 11px; }
  main { position: relative; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  main .drag { display: flex; align-items: center; height: 52px; padding: 0 28px; } h1 { margin: 0; font-size: 15px; }
  .content { flex: 1; overflow-y: auto; padding: 0 28px 44px; }
  section { max-width: 640px; animation: enter 180ms cubic-bezier(0.2, 0.78, 0.2, 1); }
  @keyframes enter { from { opacity: 0; transform: translateY(4px); } }
  /* The first page has the whole window and scrolls by itself. */
  .fill { display: flex; flex-direction: column; max-width: 880px; height: calc(100% + 30px); margin: 0 -12px; } .content:has(.fill) { overflow: hidden; }
  .wide { max-width: 880px; }
  .paused { margin-bottom: 10px; }
  .head { display: flex; align-items: center; gap: 16px; min-height: 84px; margin-bottom: 14px; padding: 16px 18px 16px 20px; } .head p { font-size: 15px; font-weight: 600; line-height: 1.35; } .head .note { margin-top: 3px; font-weight: 400; }
  .off { margin: 0 4px 10px; } .faint { opacity: 0.42; }
  .content :global(.row), .content :global(h2) { transition: background-color 260ms; } .content :global(.found) { border-radius: 16px; background-color: color-mix(in srgb, var(--lit), transparent 68%); }
  .notice { position: absolute; left: 28px; bottom: 16px; padding: 9px 16px; border-radius: 18px; background: var(--selected); color: var(--on-selected); }
  .notice:empty { opacity: 0; pointer-events: none; }
</style>
