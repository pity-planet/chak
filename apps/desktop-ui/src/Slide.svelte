<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    call, CommandError, DEFAULT_SETTINGS, subscribe,
    type AppInfo, type ItemReport, type Layout, type OverState, type PlaceReport, type Preset, type Settings, type SlidePrefs, type Slot, type WindowInfo,
  } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import { filterBy } from "./lib/search";
  import Today from "./Today.svelte";
  import Gate from "./today/Gate.svelte";
  import Lazy from "./lib/Lazy.svelte";
  import State from "./lib/State.svelte";
  import Twice from "./lib/Twice.svelte";
  import Bar from "./look/Bar.svelte";
  import { liquid } from "./look/liquid";
  import Ground from "./look/Ground.svelte";
  import { pageHue } from "./look/hues";
  import { back } from "./look/alive";
  import { entry, flow, light, setEntry } from "./look/light.svelte";
  import { paint } from "./look/paint";
  import Menu from "./look/Menu.svelte";
  import Pill from "./look/Pill.svelte";
  import Pix from "./look/Pix.svelte";

  const PAGES = [["today", "오늘"], ["windows", "창"], ["dock", "앱"], ["layouts", "프로젝트"], ["progress", "타이머와 AI"], ["recall", "복사 기록"], ["pomodoro", "뽀모도로"]] as const;
  /** What the menu shows. The settings are a window of their own. */
  const MENU = [...PAGES.map(([id, name]) => ({ id, name, pic: id, hue: pageHue(id) })), { id: "settings", name: "설정", pic: "settings", hue: "steel" }] as const;
  /** Pages with a shape of their own, shown without the tab bar. */
  const SPECIAL = ["now", "palette", "ring", "shot", "dial", "slider", "drop", "challenge", "confirm", "tile-memo", "tile-calc", "tile-clock", "tile-calendar", "tile-weather", "tile-files", "tile-shots", "tile-projects", "tile-runs", "tile-media"] as const;
  type Page = (typeof PAGES)[number][0] | (typeof SPECIAL)[number];
  const isSpecial = (v: unknown): v is (typeof SPECIAL)[number] => SPECIAL.some((id) => id === v);
  const isPage = (v: unknown): v is Page => isSpecial(v) || PAGES.some(([id]) => id === v);

  /** Preset, spoken name and its box as percentages: left, top, width, height. */
  const PRESETS: [Preset, string, number, number, number, number][] = [
    ["left_half", "왼쪽 절반", 0, 0, 50, 100],
    ["right_half", "오른쪽 절반", 50, 0, 50, 100],
    ["top_half", "위쪽 절반", 0, 0, 100, 50],
    ["bottom_half", "아래쪽 절반", 0, 50, 100, 50],
    ["maximize", "가득 채우기", 0, 0, 100, 100],
    ["top_left", "왼쪽 위", 0, 0, 50, 50],
    ["top_right", "오른쪽 위", 50, 0, 50, 50],
    ["bottom_left", "왼쪽 아래", 0, 50, 50, 50],
    ["bottom_right", "오른쪽 아래", 50, 50, 50, 50],
    ["center", "가운데", 20, 18, 60, 64],
    ["left_third", "왼쪽 1/3", 0, 0, 33.4, 100],
    ["center_third", "가운데 1/3", 33.3, 0, 33.4, 100],
    ["right_third", "오른쪽 1/3", 66.6, 0, 33.4, 100],
    ["left_two_thirds", "왼쪽 2/3", 0, 0, 66.6, 100],
    ["right_two_thirds", "오른쪽 2/3", 33.4, 0, 66.6, 100],
  ];

  const first = location.hash.split("/")[1];
  let page = $state<Page>(isPage(first) ? first : "windows");
  let query = $state("");
  let front = $state<WindowInfo | null>(null);
  let windows = $state<WindowInfo[]>([]);
  let slots = $state<Slot[]>([]);
  let pending = $state(0);
  /** Null where this system cannot float other apps. */
  let beside = $state<OverState["items"] | null>(null);
  /** Windows only: how the phone can be brought here. Nothing where it is among them already, or cannot be. */
  let phone = $state<"ready" | "new" | null>(null);
  const seePhone = (o: OverState) => { if (mac) return; if (o.phone) phone = "ready"; else void call("near.get", {}).then((n) => (phone = n.paired ? null : "new"), () => (phone = null)); };
  let apps = $state<AppInfo[]>([]);
  let dock = $state<string[]>([]);
  let layouts = $state<Layout[]>([]);
  let report = $state<ItemReport[]>([]);
  let layoutName = $state("");
  let prefs = $state<SlidePrefs>({ edge: "right", width: 384, mode: "docked", pinned: false, edgeTrigger: false, overFullscreen: true, desktopKeys: false, cornerDial: false, edgeOpensSlider: false, readSelection: false, monitor: "pointer", allDisplays: false, dialHolds: [], edgeCalls: "push", overWide: false, overLeaves: true, dragSnap: false, dialStep: 0.02, dialReverse: false, dialLook: "light", keyDisplay: true, darkest: 0, floating: null });
  let settings = $state<Settings>(DEFAULT_SETTINGS);
  let denied = $state(false);
  let notice = $state("");
  let search = $state<HTMLInputElement>();

  /** Hangs on the edge of the screen, with room above and below for the hollows it flows out of (flow.rs). */
  const mac = navigator.userAgent.includes("Mac");
  const sheet = $derived(!isSpecial(page) && prefs.mode === "docked");
  $effect(() => { const d = document.documentElement.dataset; if (sheet) d["sheet"] = prefs.edge; else if ((page === "now" || page === "palette" || page === "shot" || page === "confirm" || page === "challenge")) d["sheet"] = "top"; else delete d["sheet"]; });
  $effect(() => paint(settings));
  // What went wrong stays until the next thing is done.
  let bad = $state(false);
  $effect(() => {
    if (!notice || bad) return;
    const timer = setTimeout(() => (notice = ""), 4000);
    return () => clearTimeout(timer);
  });

  async function act(work: () => Promise<string | void>) {
    notice = "";
    bad = false;
    try {
      notice = (await work()) ?? "";
    } catch (e) {
      if (e instanceof CommandError && e.code === "PermissionDenied") denied = true;
      bad = true;
      notice = e instanceof Error ? e.message : "처리하지 못했습니다.";
    }
  }

  async function load() {
    if (page === "windows" || page === "dock") beside = await call("over.list", {}).then((o) => { seePhone(o); return o.items; }, () => null);
    if (page === "windows") {
      try {
        [front, windows] = await Promise.all([call("window.foreground", {}), call("window.list", {})]);
        denied = false;
        ({ displayId: here, screens } = await call("window.here", {}));
      } catch (e) {
        if (!(e instanceof CommandError && e.code === "PermissionDenied")) throw e;
        denied = true;
        front = null;
        windows = [];
      }
      ({ slots, pendingRecovery: pending } = await call("window.slots", {}));
    } else if (page === "dock") {
      [apps, dock] = await Promise.all([call("apps.list", {}), call("dock.get", {})]);
    } else if (page === "layouts") {
      layouts = await call("layout.list", {});
    }
  }
  const refresh = () => act(load);

  /** A window whose close button was pressed once; closing asks for a second press. */
  let closing = $state<string | null>(null);
  let menu = $state(false);
  const openMenu = () => (menu = !menu);
  /** The keyboard goes back to the button of the menu when nothing was chosen. */
  const closeMenu = () => { menu = false; void tick().then(() => document.querySelector<HTMLElement>(".foot [aria-expanded]")?.focus()); };
  const pick = (id: string) => { if (id === "settings") void openSettings(); else if (isPage(id)) go(id); };
  /** The settings are a window of their own; the panel makes room for it. */
  const openSettings = (at?: string) => act(async () => { menu = false; await call("surface.show", at ? { page: at } : {}); await leave(); });
  $effect(() => setEntry(prefs.edge));
  function go(next: Page, fromHost = false) {
    if (mac && !fromHost && !isSpecial(next)) void act(async () => { await call("slide.drag", { page: next }); });
    page = next;
    setTimeout(() => flow(entry(), 0), 30);
    menu = false;
    query = "";
    report = [];
    notice = "";
    void refresh();
    queueMicrotask(() => search?.focus());
  }

  let perf = false;
  let hiddenFrames = 0;
  let shown = $state(true);
  const painted = () => requestAnimationFrame(() => requestAnimationFrame(() => void call("diag.painted", { framesWhileHidden: hiddenFrames })));
  onMount(() => {
    const init = async () => {
      [settings, prefs] = await Promise.all([call("settings.get", {}), call("slide.get", {})]);
      perf = (await call("app.status", {})).perf;
      if (perf) {
        const native = window.requestAnimationFrame.bind(window);
        window.requestAnimationFrame = (cb) => native((t) => { if (!shown) hiddenFrames++; cb(t); });
        painted();
      }
    };
    void act(init).then(refresh);
    search?.focus();
    const stop = subscribe(({ type, payload }) => {
      const p = (payload ?? {}) as Record<string, unknown>;
      if (type === "slide.navigate" && isPage(p["page"])) go(p["page"], true);
      else if (type === "slide.changed") prefs = payload as SlidePrefs;
      else if (type === "over.changed") { beside = (payload as OverState).items; seePhone(payload as OverState); }
      else if (type === "settings.changed") settings = payload as Settings;
      else if (type === "slide.visibility" && !p["visible"]) {
        shown = false;
        hiddenFrames = 0;
      } else if (type === "slide.visibility") {
        requestAnimationFrame(() => flow(entry(), 0));
        shown = true;
        menu = false;
        query = "";
        notice = "";
        void refresh();
        search?.focus();
        if (perf) painted();
      }
    }, () => void refresh());
    // On the Mac the window server lets the panel flow.
    const still = mac ? null : liquid(() => call("slide.flow", {}), "slide.flow");
    return () => {
      still?.();
      void stop.then((f) => f());
    };
  });

  /** With several screens, the windows on the one in front of the user come first. */
  let here = $state<string | null>(null);
  let screens = $state(1);
  let everywhere = $state(false);
  const spread = $derived(new Set(windows.map((w) => w.displayId)).size > 1);
  const shownWindows = $derived(filterBy(spread && !everywhere && !query ? windows.filter((w) => w.displayId === here) : windows, query, (w) => `${w.appName} ${w.title ?? ""}`));
  const byId = $derived(new Map(apps.map((a) => [a.id, a])));
  const favorites = $derived(dock.map((id) => byId.get(id)).filter((a): a is AppInfo => !!a));
  const shownApps = $derived(filterBy(apps, query, (a) => a.name));

  function placed(r: PlaceReport): string | void {
    if (r.status === "partial") return "이 앱이 허용하는 크기까지만 바꿨습니다.";
    if (r.status === "refused") return "이 앱은 창의 위치를 바꿀 수 없습니다.";
  }
  const snap = (preset: Preset) => act(async () => {
    const message = placed(await call("window.snap", { id: front?.id ?? null, preset }));
    front = await call("window.foreground", {});
    return message;
  });
  /** Outline of where the window would go. Purely visual, so a failure is not worth a message. */
  let previewTimer = 0;
  function preview(preset: Preset | null) {
    clearTimeout(previewTimer);
    previewTimer = window.setTimeout(() => void call("window.preview", { id: front?.id ?? null, preset }).catch(() => {}), preset ? 60 : 0);
  }
  const slotAct = (work: () => Promise<PlaceReport | null>) => act(async () => {
    const r = await work();
    await load();
    return r ? placed(r) : undefined;
  });
  const leave = async () => { if (!prefs.pinned) await call("slide.hide", {}); };
  const openWindow = (w: WindowInfo) => act(async () => { await call("window.activate", { id: w.id }); await leave(); });
  /** Where the list was opened to put an app into Slide Over, that is where it goes. */
  const openApp = (a: AppInfo) => act(async () => { if (!mac && (await call("over.list", {}).catch(() => null))?.adding) { await call("over.open_app", { id: a.id }); return; } const r = await call("apps.launch", { id: a.id }); if (!r?.asked) await leave(); });
  /** Another place or another window for a slot: the old one is let go first, which puts its window back. */
  const again = (s: Slot, to: { edge?: Slot["edge"]; fold?: Slot["fold"]; id?: string | null }) => slotAct(async () => {
    await call("window.release_slot", { slot: s.id });
    const next = await call("window.register_edge_slot", { id: to.id ?? s.windowId, edge: to.edge ?? s.edge, width: 384, fold: to.fold ?? s.fold });
    return s.state === "shown" || to.id ? call("window.recall_slot", { slot: next.id }) : null;
  });
  const floatWindow = (id: string | null) => act(async () => { await call("over.attach", { id }); });
  const floatApp = (id: string) => act(async () => { await call("over.open_app", { id }); });
  const saveDock = (ids: string[]) => act(async () => { dock = await call("dock.set", { ids }); });
  const setPrefs = (change: Partial<Omit<SlidePrefs, "floating">>) => act(async () => { prefs = await call("slide.set", change); });

  function move(id: string, step: number) {
    const from = dock.indexOf(id);
    const to = from + step;
    if (from < 0 || to < 0 || to >= dock.length) return;
    const next = [...dock];
    next.splice(to, 0, ...next.splice(from, 1));
    void saveDock(next).then(() => document.getElementById(`fav-${id}`)?.focus());
  }

  let dragging = $state<string | null>(null);
  let over = $state<string | null>(null);
  function dragStart(e: PointerEvent, id: string) {
    if (e.button !== 0) return;
    const from = { x: e.clientX, y: e.clientY };
    const onMove = (m: PointerEvent) => {
      if (!dragging && Math.hypot(m.clientX - from.x, m.clientY - from.y) > 5) dragging = id;
      if (dragging) over = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>("[data-fav]")?.dataset["fav"] ?? null;
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      if (dragging && over && over !== dragging) move(dragging, dock.indexOf(over) - dock.indexOf(dragging));
      // The click that follows a drag must not also launch the app.
      setTimeout(() => { dragging = null; over = null; });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp, { once: true });
  }

  /** Up and down walk the visible list from the search field; Enter opens the first hit. */
  function onListKey(e: KeyboardEvent) {
    if (e.isComposing) return;
    const items = [...document.querySelectorAll<HTMLElement>("[data-item]")];
    const at = items.indexOf(document.activeElement as HTMLElement);
    // Fields, lists and sliders need their arrow keys for themselves.
    if (!items.length || (at < 0 && !(e.target as Element).matches('input[type="text"]'))) return;
    // Apps lie side by side, so down is the one below and not the next.
    const top = items[0]?.getBoundingClientRect().top, wide = items.filter((i) => i.getBoundingClientRect().top === top).length;
    const by = { ArrowDown: at < 0 ? 1 : wide, ArrowUp: -wide, ArrowRight: wide > 1 && at >= 0 ? 1 : 0, ArrowLeft: wide > 1 && at >= 0 ? -1 : 0 }[e.key];
    if (by) {
      e.preventDefault();
      const next = at + by;
      if (next < 0) (search ?? document.querySelector<HTMLElement>('main input[type="text"]'))?.focus();
      else items[Math.min(next, items.length - 1)]?.focus();
    } else if (e.key === "Enter" && e.target === search) {
      e.preventDefault();
      items[0]?.click();
    }
  }
  function onWindowKey(e: KeyboardEvent) {
    if (isSpecial(page) || e.isComposing) return;
    const nth = MENU[Number(e.key) - 1];
    if ((e.metaKey || e.ctrlKey) && nth) { e.preventDefault(); pick(nth.id); return; }
    if (e.key !== "Escape") return;
    e.preventDefault();
    if (menu) closeMenu();
    else if (query) query = "";
    else if (back()) return;
    else void act(async () => { await call("slide.hide", {}); });
  }

  const outcomeText = { done: "완료", partial: "일부만 맞춤", refused: "이 앱은 옮길 수 없음", app_not_running: "앱이 열려 있지 않음", window_missing: "창이 없음", failed: "실패" } as const;
  const slotText = { folded: "접혀 있음", shown: "펼쳐져 있음", stale: "창이 닫혔음" } as const;
  function resize(e: PointerEvent) {
    if (e.button !== 0) return;
    const grip = e.currentTarget as HTMLButtonElement;
    grip.setPointerCapture(e.pointerId);
    const start = window.innerWidth;
    const side = sheet && prefs.edge === "right" ? -1 : 1;
    const current = page;
    let shifted = false;
    let last = e;
    const change = (p: PointerEvent, save: boolean) => {
      const width = start + side * (p.screenX - e.screenX);
      if (!save && Math.abs(width - start) < 2 && !shifted) return;
      if (Math.abs(p.screenX - e.screenX) >= 2 || shifted) {
        shifted = true;
        void call("slide.drag", { page: current, width: Math.max(1, width), save });
      }
    };
    grip.onpointermove = p => { last = p; change(p, false); };
    grip.onlostpointercapture = () => {
      grip.onpointermove = null;
      change(last, true);
    };
  }
</script>

<svelte:window onkeydown={onWindowKey} />

{#if page === "now"}
  <Lazy load={() => import("./Now.svelte")} props={{}} />
{:else if page === "palette"}
  <Lazy load={() => import("./Palette.svelte")} props={{}} />
{:else if page === "ring"}
  <Lazy load={() => import("./Under.svelte")} props={{}} />
{:else if page === "shot"}
  <Lazy load={() => import("./Shot.svelte")} props={{}} />
{:else if page === "drop"}
  <Lazy load={() => import("./Drop.svelte")} props={{}} />
{:else if page === "challenge"}
  <Lazy load={() => import("./Challenge.svelte")} props={{}} />
{:else if page === "confirm"}
  <Lazy load={() => import("./Confirm.svelte")} props={{}} />
{:else if page === "dial" || page === "slider"}
  {#key page}<Lazy load={() => import("./Quick.svelte")} props={{ shape: page }} />{/key}
{:else if page === "tile-files" || page === "tile-shots" || page === "tile-projects" || page === "tile-runs"}
  {#if shown}{#key page}<Lazy load={() => import("./Tile.svelte")} props={{ tile: page.slice(5) as import("./shelf/tiles").ListTile, act }} />{/key}{/if}
{:else if page === "tile-media"}
  {#if shown}<Lazy load={() => import("./Tile.svelte")} props={{ tile: "media", act }} />{/if}
{:else if page === "tile-memo" || page === "tile-calc" || page === "tile-clock" || page === "tile-calendar" || page === "tile-weather"}
  {#key page}<Lazy load={() => import("./Tile.svelte")} props={{ tile: page === "tile-calendar" ? "calendar" : page === "tile-weather" ? "weather" : page === "tile-memo" ? "memo" : page === "tile-calc" ? "calc" : "clock", act }} />{/key}
{:else}
<Ground hue={pageHue(page)} x={0.22} y={0.03} root={sheet ? [prefs.edge] : []} />
<!-- The pointer handler only moves the panel; every function inside has its own control. -->
<header onpointerdown={(e) => { if (e.button === 0 && !(e.target as Element).closest("button")) void call("slide.drag", {}); }} role="toolbar" aria-label="옆 패널" tabindex="-1">
  <h1>{PAGES.find(([id]) => id === page)?.[1]}</h1>
  <button class="tool" type="button" aria-pressed={prefs.pinned} aria-label="고정" title="고정" onclick={() => setPrefs({ pinned: !prefs.pinned })}>
    <Pix name="pin" size={14} />
  </button>
  <button class="tool" type="button" aria-pressed={prefs.mode === "floating"} aria-label="별도 창으로 분리" title="별도 창으로 분리" onclick={() => setPrefs({ mode: prefs.mode === "docked" ? "floating" : "docked" })}>
    <Pix name="out" size={14} />
  </button>
  <button class="tool" type="button" aria-label="닫기" title="닫기" onclick={() => act(async () => { await call("slide.hide", {}); })}>
    <Pix name="close" size={14} />
  </button>
</header>

{#if menu}<Menu pages={MENU} now={page} onpick={pick} onclose={closeMenu} />{/if}
{#if page === "today"}
  <Gate id="focus" pic="today" name="오늘" {act}>
    {#snippet foot()}<Bar left={{ pic: "search", label: "찾기", act: () => void call("palette.toggle", {}) }}><Pill label="메뉴" open={menu} onclick={openMenu} /></Bar>{/snippet}
    <Today {act} {menu} onmenu={openMenu} onset={() => void openSettings("today")} />
  </Gate>
{:else}
<!-- Arrow keys are a shortcut on top of ordinary Tab order. -->
<main onkeydown={onListKey} role="presentation">
  {#if page === "windows" || page === "dock"}
    <input bind:this={search} bind:value={query} type="text" placeholder="검색" aria-label={page === "dock" ? "앱 검색" : "창 검색"} spellcheck="false" autocomplete="off" />
  {/if}

  {#if page === "windows"}
    {#if denied}
      <section class="group empty">
        <Pix name="guard" size={30} />
        <p>창을 보고 옮기려면 시스템 설정의 손쉬운 사용에서 Operating Layer를 켜야 합니다.</p>
        <div class="line">
          <button class="btn" type="button" onclick={() => act(async () => { await call("permissions.open", { id: "accessibility" }); })}>시스템 설정 열기</button>
          <button class="btn" type="button" onclick={refresh}>다시 확인</button>
        </div>
      </section>
    {:else}
      {#if pending}
        <section class="group empty">
          <b>창 {pending}개가 원래 위치로 돌아가지 못했습니다</b>
          <button class="btn" type="button" onclick={() => act(async () => { report = await call("window.recover", {}); await load(); })}>되돌리기</button>
        </section>
      {/if}
      {#if !query}
        <section class="front" aria-label="현재 창" {@attach light("ink")}>
          {#if front}
            <div class="line"><span class="grow big"><b>{front.appName}</b><small>{front.title ?? "현재 창"}</small></span><AppIcon id={front.appId} name={front.appName} size={44} /></div>
            <div class="presets" role="group" aria-label="창 배치">
              {#each PRESETS as [preset, label, x, y, w, h] (preset)}
                <button type="button" aria-label={label} title={label} disabled={!front.movable || front.fullscreen} onpointerenter={() => preview(preset)} onfocus={() => preview(preset)} onpointerleave={() => preview(null)} onblur={() => preview(null)} onclick={() => { preview(null); void snap(preset); }}>
                  <i style:left={`${x}%`} style:top={`${y}%`} style:width={`${w}%`} style:height={`${h}%`}></i>
                </button>
              {/each}
            </div>
            {#if front.fullscreen || !front.movable}<p class="dim">{front.fullscreen ? "전체 화면에서는 창을 옮길 수 없습니다" : "이 앱의 창은 옮길 수 없습니다"}</p>{/if}
            <div class="line" style:flex-wrap="wrap">
              <button class="btn" type="button" onclick={() => act(async () => placed(await call("window.restore", { id: front?.id ?? null })))}>원래 위치로</button>
              {#if screens > 1}<button class="btn" type="button" onclick={() => act(async () => placed(await call("window.next_display", { id: front?.id ?? null })))}>다음 화면으로</button>{/if}
{#if beside}
                <button class="btn" type="button" disabled={front.fullscreen} onclick={() => floatWindow(front?.id ?? null)}>Slide Over로</button>
              {:else}
                <button class="btn" type="button" disabled={slots.some((s) => s.windowId === front?.id)} onclick={() => slotAct(async () => { const s = await call("window.register_edge_slot", { id: front?.id ?? null, edge: prefs.edge === "right" ? "left" : "right", width: 384, fold: "minimize" }); return call("window.recall_slot", { slot: s.id }); })}>옆에 붙이기</button>
              {/if}
            </div>
          {:else}
            <p class="dim">현재 열려 있는 창이 없습니다</p>
          {/if}
        </section>
        {#if beside}
          {#if beside.length || phone}
            <h2>Slide Over 앱</h2>
            <section class="group">
              {#each beside as o (o.slot)}
                <div class="row">
                  <AppIcon id={o.appId} name={o.appName} />
                  <span class="grow"><b>{o.appName}</b></span>
                  <button class="btn" type="button" onclick={() => act(async () => { await call("over.show", { slot: o.slot }); })}>열기</button>
                  <button class="btn" type="button" onclick={() => act(async () => { beside = (await call("over.remove", { slot: o.slot })).items; })}>제거</button>
                </div>
              {/each}
              {#if phone}
                <div class="row">
                  <Pix name="phone" size={20} />
                  <span class="grow"><b>아이폰</b><small>{phone === "ready" ? "화면을 옆에 띄우고 조작합니다" : "처음 한 번 페어링하면 여기서 바로 엽니다"}</small></span>
                  <button class="btn strong" type="button" onclick={() => (phone === "ready" ? act(async () => { await call("over.tool", { what: "phone" }); await leave(); }) : openSettings("iphone"))}>{phone === "ready" ? "연결" : "페어링"}</button>
                </div>
              {/if}
            </section>
          {/if}
        {:else if slots.length}
          <h2>옆에 붙인 창</h2>
          <section class="group">
            {#each slots as s (s.id)}
              <div class="row" style:flex-wrap="wrap">
                <AppIcon id={s.appId} name={s.appName} />
                <span class="grow"><b>{s.appName}</b><small>{slotText[s.state]}</small></span>
                <select class="btn" aria-label={`${s.appName} 위치`} value={s.edge} onchange={(e) => again(s, { edge: e.currentTarget.value as Slot["edge"] })}><option value="left">왼쪽</option><option value="right">오른쪽</option></select>
                <select class="btn" aria-label={`${s.appName} 접는 방법`} value={s.fold} onchange={(e) => again(s, { fold: e.currentTarget.value as Slot["fold"] })}><option value="minimize">접을 때 최소화</option><option value="return">접을 때 원래 위치로</option></select>
                {#if s.state !== "stale"}
                  <button class="btn" type="button" onclick={() => slotAct(async () => s.state === "shown" ? call("window.fold_slot", { slot: s.id }) : call("window.recall_slot", { slot: s.id }))}>{s.state === "shown" ? "접기" : "펼치기"}</button>
                {/if}
                <button class="btn" type="button" onclick={() => slotAct(() => call("window.release_slot", { slot: s.id }))}>{s.state === "stale" ? "삭제" : "해제"}</button>
                {#if s.state === "stale" && front}<button class="btn" type="button" title="닫힌 창 대신 현재 창을 이 위치에 붙입니다" onclick={() => again(s, { id: front?.id ?? null })}>현재 창으로 바꾸기</button>{/if}
              </div>
            {/each}
          </section>
        {/if}
        <h2>열린 창</h2>
        {#if spread}<div class="seg" role="radiogroup" aria-label="창을 표시할 화면"><button type="button" role="radio" aria-checked={!everywhere} onclick={() => (everywhere = false)}>이 화면</button><button type="button" role="radio" aria-checked={everywhere} onclick={() => (everywhere = true)}>모든 화면</button></div>{/if}
      {/if}
      {#if shownWindows.length}
        <section class="group list">
          {#each shownWindows as w (w.id)}
            <div class="pair">
              <button class="item" type="button" data-item onclick={() => openWindow(w)}>
                <AppIcon id={w.appId} name={w.appName} />
                <span class="grow"><b>{w.appName}</b>{#if w.title}<small>{w.title}</small>{/if}</span>
                {#if w.minimized}<State tone="off" text="최소화" />{:else if w.fullscreen}<State tone="off" text="전체 화면" />{/if}
              </button>
              {#if beside && !w.fullscreen}<button class="star" type="button" aria-label={`${w.appName} Slide Over로 열기`} title="Slide Over로 열기" onclick={() => floatWindow(w.id)}><Pix name="beside" size={13} /></button>{/if}
              {#if !w.minimized}<button class="star" type="button" aria-label={`${w.appName} 최소화`} title="최소화" onclick={() => act(async () => { await call("window.minimize", { id: w.id, minimized: true }); await load(); })}><Pix name="minus" size={13} /></button>{/if}
              <button class="star" type="button" aria-label={closing === w.id ? `${w.appName} 창을 정말 닫을까요?` : `${w.appName} 창 닫기`} title={closing === w.id ? "닫기 확인" : "닫기"} onblur={() => (closing = null)} onpointerleave={() => (closing = null)} onclick={() => { if (closing !== w.id) { closing = w.id; return; } closing = null; void act(async () => { await call("window.close", { id: w.id }); await load(); }); }}>{#if closing === w.id}<b class="sure">닫기</b>{:else}<Pix name="close" size={12} />{/if}</button>
            </div>
          {/each}
        </section>
      {:else}
        <p class="dim pad">창이 없습니다</p>
      {/if}
    {/if}
  {:else if page === "dock"}
    {#if !query}
            {#if favorites.length}
        <section class="favs" aria-label="즐겨찾기" {@attach light("violet")}>
          {#each favorites as a (a.id)}
            <button id={`fav-${a.id}`} type="button" data-fav={a.id} class={{ over: over === a.id && dragging !== a.id, lifted: dragging === a.id }} aria-label={`${a.name} 열기`} aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight" title={a.name}
              onpointerdown={(e) => dragStart(e, a.id)}
              onclick={() => { if (!dragging) void openApp(a); }}
              onkeydown={(e) => { const step = e.altKey ? { ArrowLeft: -1, ArrowRight: 1 }[e.key] : undefined; if (step) { e.preventDefault(); e.stopPropagation(); move(a.id, step); } }}>
              <AppIcon id={a.id} name={a.name} size={40} />
              {#if a.running}<i aria-hidden="true"></i>{/if}
            </button>
          {/each}
        </section>
      {/if}
      <h2>모든 앱</h2>
    {/if}
    {#if shownApps.length}
      <section class="apps">
        {#each shownApps as a (a.id)}
          <div class="app">
            <button class="icon" type="button" data-item title={a.name} aria-label={`${a.name}${a.running ? ", 실행 중" : ""}`} onclick={() => openApp(a)}><AppIcon id={a.id} name={a.name} size={52} /><span>{a.name}</span>{#if a.running}<i aria-hidden="true"></i>{/if}</button>
            <button class="corner" type="button" aria-pressed={dock.includes(a.id)} aria-label={`${a.name} 즐겨찾기`} title="즐겨찾기" onclick={() => saveDock(dock.includes(a.id) ? dock.filter((i) => i !== a.id) : [...dock, a.id])}><Pix name="star" size={13} /></button>
            {#if beside}<button class="corner left" type="button" aria-label={`${a.name} Slide Over로 열기`} title="Slide Over로 열기" onclick={() => floatApp(a.id)}><Pix name="beside" size={13} /></button>{/if}
          </div>
        {/each}
      </section>
    {:else}
      <p class="dim pad">{query ? "검색 결과가 없습니다" : ""}</p>
    {/if}
  {:else if page === "pomodoro"}
    <Gate id="focus" pic="timer" name="뽀모도로" hue="lime" {act}><Lazy load={() => import("./Pomodoro.svelte")} props={{ act }} /></Gate>
  {:else if page === "recall"}
    <Lazy load={() => import("./Recall.svelte")} props={{ act, onset: () => void openSettings("recall") }} />
  {:else if page === "progress"}
    <Lazy load={() => import("./Progress.svelte")} props={{ act, onset: () => void openSettings("usage") }} />
  {:else if page === "layouts"}
    <Lazy load={() => import("./Projects.svelte")} props={{ act }} />
    <h2>창 배치</h2>
    <form class="line" onsubmit={(e) => { e.preventDefault(); void act(async () => { await call("layout.save", { name: layoutName }); layoutName = ""; await load(); }); }}>
      <input bind:value={layoutName} type="text" maxlength="60" placeholder="현재 배치의 이름" aria-label="배치 이름" />
      <button class="btn" type="submit" disabled={!layoutName.trim()}>저장</button>
    </form>
    {#if layouts.length}
      <section class="group">
        {#each layouts as l (l.id)}
          <div class="row">
            <span class="grow"><b>{l.name}</b><small>창 {l.windows.length}개 · {new Date(l.createdAt).toLocaleDateString("ko-KR")}</small></span>
            <button class="btn" type="button" onclick={() => act(async () => { report = await call("layout.restore", { id: l.id, launch: true }); })}>열기</button>
            <Twice label="삭제" ask="정말 삭제할까요?" name={l.name} onclick={() => act(async () => { await call("layout.delete", { id: l.id }); await load(); })} />
          </div>
        {/each}
      </section>
    {/if}
  {/if}

  {#if report.length}
    <h2>결과</h2>
    <section class="group">
      {#each report as r, i (i)}
        <div class="row"><span class="grow">{r.appName}</span><State tone={r.outcome === "done" ? "good" : r.outcome === "partial" ? "wait" : "bad"} text={outcomeText[r.outcome]} /></div>
      {/each}
    </section>
  {/if}
</main>
{#if !isSpecial(page) && (mac || navigator.userAgent.includes("Windows"))}
  <button type="button" class="resize" aria-label="기본 너비로 되돌리기" style:left={sheet && prefs.edge === "right" ? "0" : "auto"} style:right={sheet && prefs.edge === "right" ? "auto" : "0"} onpointerdown={resize} ondblclick={() => call("slide.drag", { page, width: 0, save: true })}></button>
{/if}
<Bar left={{ pic: "search", label: "검색", act: () => void act(async () => { await call("palette.toggle", {}); }) }} right={page === "dock" ? { pic: "ring", label: "원형으로 보기", act: () => { localStorage.setItem("palette.look", "ring"); void act(async () => { await call("palette.toggle", {}); }); } } : { pic: "today", label: "오늘", act: () => go("today") }}><Pill label="메뉴" open={menu} onclick={openMenu} /></Bar>
{/if}
<div class="notice" role="status" aria-live="polite">{notice}</div>
{/if}

<style>
  .resize:hover { background:color-mix(in srgb,currentColor 9%,transparent); border-radius:4px }
  .resize { position:fixed; right:0; top:12%; bottom:12%; width:8px; padding:0; background:transparent; border:none; cursor:ew-resize; touch-action:none; z-index:20 }
  :global(#app) { display: flex; flex-direction: column; } :global(:root:is([data-sheet="left"], [data-sheet="right"])) :global(#app) { padding-block: var(--end); }
  header { position: relative; z-index: 6; display: flex; align-items: center; gap: 2px; padding: 16px 12px 10px 20px; flex: none; }
  h1 { flex: 1; margin: 0; }
  .tool { width: 32px; height: 32px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 50%; background: none; }
  .tool:hover { background: var(--hover); }
  .tool[aria-pressed="true"] { background: var(--selected); color: var(--on-selected); }
  main { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 12px 14px; }
  input[type="text"] { width: 100%; height: 40px; padding: 0 16px; border: 0; border-radius: 20px; background: var(--surface); user-select: text; -webkit-user-select: text; }
  h2 { margin: 16px 2px 6px; }
  small { display: block; overflow: hidden; color: var(--dim); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
  b { font-weight: 550; }
  .grow { flex: 1; min-width: 0; }
  .line { display: flex; align-items: center; gap: 8px; }
  .pad { margin: 8px 2px; }
  .empty { display: grid; gap: 10px; justify-items: start; margin-top: 12px; padding: 14px; }
  .front { display: grid; gap: 16px; margin-top: 10px; padding: 18px 18px 16px; }
  .big b { font-size: 21px; font-weight: 700; } .big small { font-size: 14px; }
  .presets { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
  .presets button { position: relative; height: 38px; padding: 0; overflow: hidden; border: 0; border-radius: 10px; background: var(--surface); transition: background-color 90ms; }
  .presets i { position: absolute; background: color-mix(in srgb, var(--text), transparent 55%); transition: background-color 90ms; }
  .presets button:hover:not(:disabled) i, .presets button:focus-visible i { background: var(--lit); }
  .presets button:disabled { opacity: 0.45; }
  .row { padding: 8px 12px; }
  .list { overflow: hidden; }
  .item { display: flex; align-items: center; gap: 10px; flex: 1; width: 100%; min-width: 0; min-height: 42px; padding: 5px 12px; border: 0; background: none; text-align: left; }
  .item:hover { background: var(--hover); }
  .item:focus-visible, .star:focus-visible { outline-offset: -2px; }
  .pair { display: flex; }
  .star { width: 40px; border: 0; background: none; color: var(--dim); font-size: 15px; }
  .star:hover { color: var(--text); }
  .star :global(svg) { display: block; margin: auto; }
  .sure { padding: 3px 6px; border-radius: 10px; background: var(--mark); color: var(--on-mark); font-size: 11.5px; }
  .apps { display: grid; grid-template-columns: repeat(auto-fill, minmax(80px, 1fr)); gap: 4px; }
  .app { position: relative; }
  .icon { position: relative; display: grid; justify-items: center; gap: 6px; width: 100%; padding: 12px 4px 10px; border: 0; border-radius: 18px; background: none; transition: transform var(--press); } .icon:hover { background: var(--surface); } .icon:active { transform: scale(0.95); }
  .icon span { max-width: 100%; overflow: hidden; font-size: 11.5px; text-overflow: ellipsis; white-space: nowrap; } .icon i { position: absolute; bottom: 4px; width: 4px; height: 4px; border-radius: 50%; background: var(--text); }
  .corner { position: absolute; top: 2px; right: 2px; width: 26px; height: 26px; padding: 0; border: 0; border-radius: 13px; background: var(--shell); opacity: 0; transition: opacity 120ms; } .corner.left { right: auto; left: 2px; } .corner :global(svg) { display: block; margin: auto; }
  .app:hover .corner, .corner:focus-visible { opacity: 1; } .corner[aria-pressed="true"] { opacity: 1; color: var(--wait); }
  .favs { display: grid; grid-template-columns: repeat(auto-fill, minmax(62px, 1fr)); gap: 4px; margin-top: 10px; padding: 14px 10px; }
  .favs button { position: relative; display: grid; place-items: center; height: 58px; border: 0; border-radius: 14px; background: none; }
  .favs button:hover, .favs .over { background: var(--hover); }
  .favs .over { box-shadow: inset 0 0 0 2px var(--focus); }
  .favs .lifted { opacity: 0.4; }
  .favs i { position: absolute; bottom: 3px; width: 4px; height: 4px; border-radius: 50%; background: var(--dim); }
  .notice { position: fixed; z-index: 7; left: 16px; right: 16px; bottom: 88px; padding: 9px 16px; border-radius: 18px; background: var(--selected); color: var(--on-selected); }
  .notice:empty { opacity: 0; pointer-events: none; }
</style>
