<script lang="ts">
  import { onMount } from "svelte";
  import { call, canDrive, CommandError, subscribe, type AirDrop, type AppInfo, type Found, type Iphone, type Link, type Preset, type SelectionContext, type ShareState, type SharePeer, type WindowInfo } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import { picOf, way, when } from "./lib/places";
  import Give from "./Give.svelte";
  import { airActions, airScore, airSwitch } from "./lib/airdrop";
  import { score } from "./lib/search";
  import Ground from "./look/Ground.svelte";
  import { placeOf } from "./look/light.svelte";
  import Pix, { type Pic } from "./look/Pix.svelte";
  import Ring, { type Slice } from "./look/Ring.svelte";
  import { bytes } from "./shelf/tiles";
  import { today } from "./today/dates";
  import { formatNoteDate, notePreview, noteTitle } from "./today/noteModel";

  const PICS: Record<string, Pic> = { 창: "windows", 시스템: "settings", 타이머: "timer", "선택한 항목": "checks", 바로가기: "out", "복사 기록": "recall", 메모: "notes" };

  type Hit = { turn: number; at: number };
  let giving = $state<Hit | undefined>();
  interface Item {
    hit?: Hit;
    id: string;
    group: string;
    label: string;
    detail?: string;
    appId?: string;
    /** Returns a message to stay open and show it; nothing to close. */
    run: () => Promise<string | void>;
    /** Option+Enter: open it in Slide Over instead. */
    beside?: () => Promise<string | void>;
    /** Command+Enter: show where it lies. */
    reveal?: () => Promise<void>;
    pic?: Pic;
    /** Of a file: how large, and when it last changed. */
    facts?: [string, string];
  }

  const MAC = navigator.userAgent.includes("Mac");
  let query = $state("");
  let at = $state(0);
  let notice = $state("");
  let selection = $state<SelectionContext>({ kind: "nothing" });
  let apps = $state<AppInfo[]>([]);
  let recent = $state<string[]>([]);
  let windows = $state<WindowInfo[]>([]);
  let links = $state<Link[]>([]);
  let windowModule = $state(false);
  let canFloat = $state(false);
  let shotModule = $state(false);
  let fileModule = $state(false);
  let mediaModule = $state(false);
  let focusModule = $state(false);
  /** How it opens: a list, favourites and recent apps as orbs, or every app. Typing always goes to the list. */
  type Look = "list" | "ring" | "grid" | "files" | "phone";
  /** The iPhone beside this computer. Windows only; the Mac has all of this in the system. */
  let air = $state.raw<AirDrop | null>(null);
  let pendingAir = $state<boolean | null>(null);
  const toggle = $derived(airSwitch(air?.air, pendingAir));

  async function toggleAir(on: boolean) {
    input?.focus();
    if (toggle.busy) return;
    pendingAir = on;
    notice = "";
    try {
      const state = air ??= await call("airdrop.get", {});
      if (!state.ready) {
        notice = "아이폰 설정에서 에어드롭을 먼저 준비하세요.";
        await call("surface.show", { page: "iphone" });
      } else if (state.air !== "starting" && state.air !== "ending") {
        air = await call("airdrop.air", { on });
      }
    } catch (e) {
      notice = e instanceof CommandError || e instanceof Error ? e.message : "에어드롭을 전환하지 못했습니다.";
    } finally {
      pendingAir = null;
    }
  }

  let phone = $state.raw<Iphone | null>(null);
  const LOOKS = $derived<[Look, string, Pic][]>([["list", "목록", "list"], ["ring", "원형", "ring"], ["grid", "모든 앱", "grid"], ["files", "파일", "notes"], ...(phone ? [["phone", "아이폰", "phone"] as [Look, string, Pic]] : [])]);
  const KEPT: readonly string[] = ["list", "ring", "grid", "files", "phone"];
  const saved = (): Look => { const l = localStorage.getItem("palette.look"); return KEPT.includes(l ?? "") ? (l as Look) : "list"; };
  let look = $state<Look>(saved());
  let favourites = $state<string[]>([]);
  let peers = $state<SharePeer[]>([]);
  let driving = $state<string|null>(null);
  let choosing = $state(false);
  let busyDrive = $state(false);
  let sharing = $state(false);
  let recentDevice = $state("");
  let pad=$state(false);
  let allowed=$state<string[]>([]);
  const targets = $derived([...peers.filter(p=>allowed.includes(p.id)),...(pad?[{id:"tablet",name:"iPad"}]:[])].sort((a,b)=>Number(b.id===recentDevice)-Number(a.id===recentDevice)));
  function updateShare(s:ShareState|null){
    pad=!!s?.board?.["tablet"];
    peers = s?.peers.filter(p => p.linked) ?? [];
    allowed = s ? peers.filter(p => canDrive(s, p)).map(p => p.id) : [];
    driving=s?.driving??null;
    if(driving)recentDevice=driving;
    if(!driving && !sharing)choosing=false;
  }
  async function control(id?:string){
    if(busyDrive)return;
    notice="";
    busyDrive=true;
    try{
      if(driving){await call("share.let_go",{});return}
      if(!id && targets.length!==1){choosing=!choosing;return}
      const chosen=id??targets[0]!.id;
      choosing=false;
      await call("share.drive",{id:chosen});
      recentDevice=chosen;
    }catch(e){notice=e instanceof Error?e.message:"상대 기기에서 조작 허용을 확인하세요."}
    finally{busyDrive=false}
  }
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();

  async function load() {
    at = 0;
    notice = "";
    look = saved();
    input?.focus();
    const quiet = <T,>(p: Promise<T>, fallback: T) => p.catch(() => fallback);
    const modules = await quiet(call("modules.list", {}), []);
    windowModule = modules.some((m) => m.id === "window" && m.enabled);
    shotModule = navigator.userAgent.includes("Windows") && modules.some(m => m.id === "shot" && m.enabled);
    fileModule = modules.some((m) => m.id === "file" && m.enabled);
    mediaModule = modules.some((m) => m.id === "media" && m.enabled);
    focusModule = modules.some((m) => m.id === "focus" && m.enabled);
    [selection, recent, links] = await Promise.all([
      quiet(call("selection.context", {}), { kind: "nothing" } as SelectionContext),
      quiet(call("apps.recent", {}), []),
      quiet(call("links.list", {}), []),
    ]);
    if (!MAC) {
      const previous = air;
      void call("airdrop.get", {}).then((v) => {
        if (air === previous && pendingAir === null) air = v;
      }, () => {});
      phone = await call("iphone.get", {}).catch(() => null);
    }
    if (!phone && look === "phone") look = "list";
    sharing=modules.some(m=>m.id==="share" && m.enabled);
    updateShare(sharing?await call("share.status",{}).catch(()=>null):null);
    choosing=false;
    canFloat = windowModule && (await call("over.list", {}).then(() => true, () => false));
    if (windowModule) {
      [windows, apps, favourites] = await Promise.all([quiet(call("window.list", {}), []), quiet(call("apps.list", {}), []), quiet(call("dock.get", {}), [])]);
    }
  }
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => {
      if(type==="share.changed" && sharing) updateShare(payload as ShareState);
      if (type === "find.changed") again++;
      if (type === "airdrop.changed") air = payload as AirDrop;
      if (type === "iphone.changed") phone = payload as Iphone;
      if (type === "slide.visibility") { if ((payload as { visible: boolean }).visible) void load(); else { query = ""; giving = undefined; } }
    }, () => {});
    return () => void stop.then((f) => f());
  });

  const snap = (preset: Preset, label: string): Item => ({
    id: `snap-${preset}`, group: "창", label,
    run: async () => { const r = await call("window.snap", { id: null, preset }); if (r.status === "refused") return "이 앱은 창의 위치를 바꿀 수 없습니다."; },
  });
  const pick = (action: string, label: string): Item => ({
    id: `sel-${action}`, group: "선택한 항목", label,
    run: async () => (await call("selection.run", { action })).message,
  });
  /** Memories are looked up by the host, not filtered here. */
  let memories = $state<Item[]>([]);
  let recalled = 0;
  $effect(() => {
    const q = query.trim();
    const mine = ++recalled;
    if (q.length < 2) { memories = []; return; }
    const wait = setTimeout(() => void call("recall.search", { query: q, kind: null, days: null, limit: 6 }).then((l) => {
      if (mine === recalled) memories = l.map((m): Item => ({ id: `mem-${m.id}`, group: "복사 기록", label: m.text, detail: m.kind === "text" ? "복사" : m.kind === "link" ? "링크 열기" : "폴더에서 보기", ...(m.source ? { appId: m.source } : {}), run: async () => { await call("recall.use", { id: m.id, open: m.kind !== "text" }); } }));
    }, () => { if (mine === recalled) memories = []; }), 120);
    return () => clearTimeout(wait);
  });
  /** Notes searched by title and body on the host. */
  let noteHits = $state<Item[]>([]);
  let noteAsked = 0;
  $effect(() => {
    const q = query.trim();
    const mine = ++noteAsked;
    if (!focusModule || !q || look === "phone") { noteHits = []; return; }
    const wait = setTimeout(() => void call("items.list", { kind: "note", today: today(), query: q }).then((list) => {
      if (mine !== noteAsked) return;
      noteHits = (list as import("./lib/api").NoteItem[]).slice(0, 6).map((n): Item => {
        const detail = [notePreview(n.text), formatNoteDate(n.updatedAt)].filter(Boolean).join(" · ");
        return {
          id: `note-${n.id}`,
          group: "메모",
          label: noteTitle(n.text),
          ...(detail ? { detail } : {}),
          pic: "notes",
          run: async () => {
            localStorage.setItem("today.open", "notes");
            localStorage.setItem("notes.open", n.id);
            await call("slide.toggle", { page: "today" });
            return "";
          },
        };
      });
    }, () => { if (mine === noteAsked) noteHits = []; }), 80);
    return () => clearTimeout(wait);
  });
  /** Files by their name, from the host as well. `again` counts up when its list has been brought up to date. */
  let found = $state.raw<Found | null>(null);
  let again = $state(0);
  let asked = 0;
  $effect(() => {
    const q = query.trim(), only = look === "files";
    void again;
    const mine = ++asked;
    if (q.length < (only ? 1 : 2)) { found = null; return; }
    const wait = setTimeout(() => void call("find.search", { text: q, limit: only ? 200 : 8 }).then((f) => { if (mine === asked) found = f; }, () => { if (mine === asked) found = null; }), 40);
    return () => clearTimeout(wait);
  });
  const files = $derived.by((): Item[] => {
    const f = found;
    if (!f || !query.trim()) return [];
    // Off until the user has said yes once: the system may ask for folders the first time.
    if (!f.on) return [{ id: "files-on", group: "파일", label: "내 파일도 이름으로 찾기", detail: "켜기", run: async () => { await call("find.set", { on: true }); again++; return "파일 이름을 읽고 있습니다. 폴더 접근을 물으면 허용하세요."; } }];
    return f.hits.map((h, at): Item => {
      const open = (reveal: boolean) => call("find.open", { turn: f.turn ?? 0, at, reveal });
      return { id: `file-${at}-${h.place}/${h.name}`, ...(MAC || h.folder ? {} : { hit: { turn: f.turn ?? 0, at } }), group: "파일", label: h.name.normalize("NFC"), detail: way(h.place.normalize("NFC")), pic: picOf(h.name, h.folder), facts: [h.size === null ? "" : bytes(h.size), when(h.changed)], run: async () => { await open(false); }, reveal: async () => { await open(true); } };
    });
  });
  const kindText: Record<string, string> = { image: "이미지", pdf: "PDF", video: "동영상", audio: "오디오", document: "문서", archive: "압축 파일", folder_or_other: "폴더·기타", other: "기타" };

  const items = $derived.by((): Item[] => {
    const out: Item[] = [];
    if (selection.kind === "files") {
      const kinds = selection.kinds.map((k) => kindText[k] ?? k).join(", ");
      if (fileModule) out.push({ id: "sel-drop", group: "선택한 항목", label: "파일 변환", detail: `${kinds} ${selection.count}개`, run: async () => { await call("files.from_selection", {}); return ""; } });
      for (const p of peers) out.push({ id: `send-${p.id}`, group: "선택한 항목", label: `${p.name}에 보내기`, detail: `${kinds} ${selection.count}개`, pic: "out", run: async () => { await call("share.send", { id: p.id, what: "selected" }); } });
      out.push({ ...pick("total_size", "전체 크기 보기"), detail: `${kinds} ${selection.count}개` }, pick("copy_names", "이름 복사"), pick("copy_paths", "경로 복사"));
    } else if (selection.kind === "text") {
      out.push({ ...pick("count_text", "글자 수 세기"), detail: `${selection.characters}자 선택됨` }, pick("copy_plain_text", "줄바꿈 없이 복사"));
    }
    if (!MAC && !toggle.busy) for (const { id, label, detail } of airActions(air)) {
      out.push({ id, label, detail, group: "시스템", run: async () => {
        const state = air ?? await call("airdrop.get", {});
        if (!state.ready) {
          await call("surface.show", { page: "iphone" });
          return "아이폰 설정에서 에어드롭을 먼저 준비하세요.";
        }
        if (state.air === "ending" || state.air === "starting") return "에어드롭 전환 중입니다.";
        air = await call("airdrop.air", { on: state.air !== "on" });
      } });
    }
    const byId = new Map(apps.map((a) => [a.id, a]));
    const app = (a: AppInfo, group: string): Item => ({
      id: `${group}-${a.id}`, group, label: a.name, appId: a.id, ...(a.running ? { detail: "실행 중" } : {}),
      run: async () => ((await call("apps.launch", { id: a.id }))?.asked ? "" : undefined),
      ...(canFloat ? { beside: async () => { await call("over.open_app", { id: a.id }); return ""; } } : {}),
    });
    if (!query) out.push(...recent.map((id) => byId.get(id)).filter((a): a is AppInfo => !!a).slice(0, 5).map((a) => app(a, "최근 앱")));
    out.push(...windows.map((w): Item => ({
      id: `win-${w.id}`, group: "열린 창", label: w.title ?? w.appName, detail: w.appName, appId: w.appId,
      run: async () => { await call("window.activate", { id: w.id }); },
      ...(canFloat && !w.fullscreen ? { beside: async () => { await call("over.attach", { id: w.id }); return ""; } } : {}),
    })));
    if (windowModule) out.push(
      snap("left_half", "현재 창을 왼쪽 절반으로"), snap("right_half", "현재 창을 오른쪽 절반으로"), snap("maximize", "현재 창을 화면에 가득 채우기"), snap("center", "현재 창을 가운데로"),
      { id: "restore", group: "창", label: "현재 창을 원래 위치로", run: async () => { await call("window.restore", { id: null }); } },
      ...(canFloat ? [
        { id: "over-attach", pic: "beside" as const, group: "창", label: "현재 앱을 Slide Over로 열기", run: async () => { await call("over.attach", { id: null }); return ""; } },
        { id: "over-toggle", pic: "beside" as const, group: "창", label: "Slide Over 보기/가리기", run: async () => { await call("palette.toggle", {}); await call("over.toggle", {}); return ""; } },
      ] : []),
      { id: "slide", group: "창", label: "옆 패널 열기", run: async () => { await call("slide.toggle", { page: "windows" }); return ""; } },
      { id: "dock", group: "창", label: "모든 앱 보기", run: async () => { await call("slide.toggle", { page: "dock" }); return ""; } },
    );
    out.push(
      ...(mediaModule ? ([["play_pause", "음악 재생/일시 정지"], ["next", "다음 곡"], ["previous", "이전 곡"]] as const).map(([action, label]) => ({
        id: `media-${action}`, group: "시스템", label, run: async () => { const t = (await call("media.control", { action })).track; return t?.title ? `${t.title} · ${t.artist}` : undefined; },
      })) : []),
      ...(mediaModule ? [{ id: "ambient", group: "시스템", label: "음악 배경화면 켜기/끄기", run: async () => { await call("ambient.toggle", {}); } }] : []),
      ...(fileModule ? [{ id: "drop", group: "시스템", label: "파일 변환 열기", run: async () => { await call("drop.toggle", {}); return ""; } }] : []),
      ...([5, 10, 25, 45].map((m): Item => ({ id: `timer-${m}`, group: "타이머", label: `${m}분 타이머 시작`, run: async () => { await call("timer.start", { plan: { kind: "countdown", seconds: m * 60 } }); } }))),
      { id: "timer-stop", group: "타이머", label: "타이머 종료", run: async () => { await call("timer.reset", {}); } },
      ...(windowModule ? [{ id: "progress", group: "타이머", label: "타이머와 AI 작업 보기", run: async () => { await call("slide.toggle", { page: "progress" }); return ""; } }] : []),
      ...(windowModule ? [{ id: "recall", group: "시스템", label: "복사 기록 보기", run: async () => { await call("slide.toggle", { page: "recall" }); return ""; } }] : []),
      { id: "dial", group: "시스템", label: "다이얼", run: async () => { await call("quick.toggle", { page: "dial" }); return ""; } },
      { id: "slider", group: "시스템", label: "음량·밝기 슬라이더", run: async () => { await call("quick.toggle", { page: "slider" }); return ""; } },
      { id: "mute", group: "시스템", label: "음소거", run: async () => {
        const { audio } = await call("control.get", {});
        if (audio?.muted == null) return "이 출력 장치는 음소거를 지원하지 않습니다.";
        return (await call("control.set", { target: "mute", muted: !audio.muted })).audio?.muted ? "음소거했습니다." : "음소거를 해제했습니다.";
      } },
      ...peers.flatMap((p): Item[] => [
        ...(allowed.includes(p.id) ? [{ id: `share-drive-${p.id}`, group: "시스템", label: `${p.name} 조작 시작`, run: async () => { await call("share.drive", { id: p.id }); return ""; } } satisfies Item] : []),
        { id: `share-pick-${p.id}`, group: "시스템", label: `${p.name}에 파일 보내기`, pic: "out", run: async () => { await call("share.send", { id: p.id, what: "pick" }); } },
        { id: `share-clip-${p.id}`, group: "시스템", label: `${p.name}에 복사한 내용 보내기`, pic: "copy", run: async () => { await call("share.send", { id: p.id, what: "clipboard" }); } },
      ]),
      { id: "storage", group: "시스템", label: "저장 공간 보기", run: async () => { await call("surface.show", { page: "storage" }); } },
      { id: "pause", group: "시스템", label: "모든 기능 일시 정지", run: async () => { await call("app.pause", { paused: true }); return ""; } },
    );
    if (shotModule) {
      for (const mode of ["area", "screen"] as const) {
        out.push({
          id: "shot-" + mode, group: "시스템", label: mode === "area" ? "영역 스크린샷" : "전체 화면 스크린샷",
          detail: "화면 캡처", pic: "crop",
          run: async () => { await call("shot.start", { mode }); return ""; },
        });
      }
    }
    out.push(...links.map((l): Item => ({ id: l.id, group: "바로가기", label: l.label, detail: l.path ? "파일" : new URL(l.url).host, run: async () => { await call("links.open", { id: l.id }); } })));
    if (query) out.push(...apps.map((a) => app(a, "앱")));
    return out;
  });

  /** Whoever writes the name of the phone means the phone, and no window that has it in its title. */
  const NAMES = /^\s*(아이폰|아이패드|i-?phone|i-?pad)\s*$/i;
  /** The way to its screen, and what it has told. A press on a notice opens the phone, as at the phone itself. */
  const open = async () => { await call("iphone.open", {}); };
  const calls = $derived.by((): Item[] => {
    if (!phone) return [];
    const state = phone.seen ? "화면 보기" : phone.status === "on" ? `연결됨${phone.battery === null ? "" : `, 배터리 ${phone.battery}%`}` : phone.on ? "기다리는 중" : "꺼짐";
    return [{ id: "iphone", group: "아이폰", label: phone.seen ? "아이폰 화면 열기" : "아이폰에 연결", detail: state, pic: "phone", run: open }];
  });
  const at_ = (d: string) => (/^\d{8}T\d{4}/.test(d) ? `${d.slice(9, 11)}:${d.slice(11, 13)}` : "");
  const told = $derived((phone?.notices ?? []).map((n): Item => ({
    id: `told-${n.uid}`, group: "아이폰 알림", label: [n.title, n.text.replace(/\s+/g, " ")].filter(Boolean).join(" · ") || n.name, detail: [n.name, at_(n.date)].filter(Boolean).join(" "), pic: n.rings ? "phone" : "bell", run: open,
  })));
  const shown = $derived.by(() => {
    if (look === "files") return files;
    if (look === "phone" && !query.trim()) return [...calls, ...told];
    if (!query.trim()) return [...calls, ...told.slice(0, 3), ...items];
    return [...(look === "phone" ? [] : items), ...calls, ...told]
      .map((item, i) => ({ item, i, s: item.id === "iphone" && NAMES.test(query) ? -1e6 : item.id.startsWith("airdrop-") ? airScore(query, item.label) : score(query, `${item.label} ${item.detail ?? ""}`) }))
      .filter((x): x is { item: Item; i: number; s: number } => x.s !== null)
      .sort((a, b) => a.s - b.s || a.i - b.i)
      .slice(0, 60)
      .map((x) => x.item)
      .concat(look === "phone" ? [] : files, look === "phone" ? [] : noteHits, look === "phone" ? [] : memories);
  });
  const launch = (a: AppInfo): Item => ({
    id: `app-${a.id}`, group: "", label: a.name, appId: a.id, ...(a.running ? { detail: "실행 중" } : {}),
    run: async () => ((await call("apps.launch", { id: a.id }))?.asked ? "" : undefined),
    ...(canFloat ? { beside: async () => { await call("over.open_app", { id: a.id }); return ""; } } : {}),
  });
  const round = $derived.by((): Item[] => {
    if (look !== "ring" || query) return [];
    const wanted = [...new Set([...favourites, ...recent, ...apps.filter((a) => a.running).map((a) => a.id)])];
    return wanted.map((id) => apps.find((a) => a.id === id)).filter((a): a is AppInfo => !!a).slice(0, 8).map(launch);
  });
  const slices = $derived(round.map((r): Slice => ({ id: r.id, label: r.label, app: r.appId })));
  const COLUMNS = 7;
  const all = $derived(look === "grid" && !query ? apps.map(launch) : []);
  const active = $derived(round.length ? round : all.length ? all : shown);
  function setLook(next: Look) { look = next; at = 0; localStorage.setItem("palette.look", next); input?.focus(); }
  $effect(() => { void query; at = 0; notice = ""; });
  /** The light stays with the chosen line, tile or orb. */
  let spot = $state({ x: 0.5, y: 0.2 });
  $effect(() => {
    const i = at, n = round.length;
    void active;
    if (n) { const a = (i / n) * 2 * Math.PI - Math.PI / 2; spot = { x: 0.5 + 0.24 * Math.cos(a), y: 0.56 + 0.28 * Math.sin(a) }; return; }
    const el = list?.querySelector(`#opt-${i}`);
    el?.scrollIntoView({ block: "nearest" });
    spot = placeOf(el) ?? { x: 0.5, y: 0.14 };
  });

  async function run(item: Item | undefined, aside = false, where = false) {
    if (!item) return;
    notice = "";
    try {
      const message = await (where && item.reveal ? item.reveal() : aside && item.beside ? item.beside() : item.run());
      if (message) notice = message;
      else if (message === undefined) await call("palette.toggle", {});
    } catch (e) {
      notice = e instanceof CommandError || e instanceof Error ? e.message : "실행하지 못했습니다.";
    }
  }
  function onKey(e: KeyboardEvent) {
    // While a Korean syllable is being composed, Enter and arrows belong to the input method.
    if (e.isComposing || e.keyCode === 229) return;
    if ((e.key === "Enter" || e.key === " ") && e.target instanceof HTMLButtonElement) return;
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    const tile = { ArrowDown: COLUMNS, ArrowRight: 1, ArrowUp: -COLUMNS, ArrowLeft: -1 }[e.key];
    if (round.length && step) at = (at + step + round.length) % round.length;
    else if (all.length && tile) at = Math.min(all.length - 1, Math.max(0, at + tile));
    else if (e.key === "ArrowDown") at = Math.min(at + 1, shown.length - 1);
    else if (e.key === "ArrowUp") at = Math.max(at - 1, 0);
    else if (e.key === "Enter") void run(active[at], e.altKey, e.metaKey || e.ctrlKey);
    else if (e.key === "Escape") { if (query) query = ""; else void call("palette.toggle", {}).catch(() => {}); }
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && !e.isComposing && e.target !== input) { e.preventDefault(); void call("palette.toggle", {}).catch(() => {}); } }} />
<Ground hue="sky" x={spot.x} y={spot.y} rx={0.72} ry={0.7} rest={0.42} root={["top"]} />
<!-- The field keeps the keyboard, whatever is pressed. -->
{#if giving}
  <Give found={giving} close={() => { giving = undefined; queueMicrotask(() => input?.focus()); }} />
{/if}
{#snippet besideButton(item: Item)}
  <button type="button" class="beside" aria-label={item.label + " Slide Over로 열기"} onclick={(e) => { e.stopPropagation(); void run(item, true); }} title="Slide Over로 열기"><Pix name="beside" size={13} /></button>
{/snippet}
<div class="palette" inert={!!giving} role="presentation" onmousedown={(e) => { if (e.target !== input) e.preventDefault(); }}>
  <div class={["head", { windows: !MAC }]}><input bind:this={input} bind:value={query} onkeydown={onKey} type="text" placeholder={look === "files" ? "파일 이름" : look === "phone" ? "아이폰 알림 검색" : "검색"} spellcheck="false" autocomplete="off"
    role="combobox" aria-expanded="true" aria-controls="palette-list" aria-activedescendant={active.length ? `${round.length ? "orb" : "opt"}-${at}` : undefined} aria-label="검색" />
    <div class="seg" role="radiogroup" aria-label="보기 방식">{#each LOOKS as [id, name, pic] (id)}<button type="button" role="radio" aria-checked={look === id} aria-label={name} title={name} onclick={() => setLook(id)}><Pix name={pic} size={16} /></button>{/each}</div>
    {#if !MAC || sharing}
      <div class="seg" role="group" aria-label="기기 연결">
        <button type="button" role="switch" aria-label="다른 기기 조작" aria-checked={!!driving} aria-busy={busyDrive}
          title={driving ? MAC ? "다른 기기 조작 끝내기 (⌃⌥.)" : "다른 기기 조작 끝내기 (Ctrl+Alt+마침표)" : !sharing && !targets.length ? "기기 함께 쓰기가 꺼져 있습니다." : "다른 기기 조작"}
          disabled={busyDrive || (!driving && !sharing && !targets.length)} onclick={() => void control()}>
          <Pix name="windows" size={16} />
        </button>
        {#if !MAC}<button type="button" role="switch" aria-label="에어드롭" aria-checked={toggle.checked} aria-busy={toggle.busy}
          title={toggle.message || (air?.ready ? "에어드롭" : "에어드롭 준비하기")}
          disabled={toggle.busy} onclick={() => void toggleAir(!toggle.checked)}>
          <Pix name="air" size={16} />
        </button>{/if}
      </div>
    {/if}
    <button class="set" type="button" aria-label="설정" title="설정" onclick={() => void call("surface.show", {}).then(() => call("slide.hide", {})).catch(() => {})}><Pix name="settings" size={16} /></button></div>
  {#if choosing}
    <div class="targets" role="group" aria-label="조작할 기기">
      {#each targets as peer (peer.id)}
        <button type="button" onclick={()=>void control(peer.id)}>{peer.name}</button>
      {:else}
        <span>{!sharing?"기기 함께 쓰기가 꺼져 있습니다.":peers.length?"상대 기기에서 마우스와 키보드 조작을 허용해야 합니다.":"연결된 기기가 없습니다."}</span>
        <button type="button" onclick={()=>void call("surface.show",{page:"share"}).then(()=>call("slide.hide",{})).catch(()=>notice="설정을 열 수 없습니다.")}>기기 연결</button>
      {/each}
    </div>
  {/if}
  {#if round.length}
    <div class="ring">
      <Ring list {slices} bind:aim={at} hue="sky" name="즐겨찾기와 최근 앱" onwander={() => {}} onpick={(i, e) => run(round[i], e?.altKey)}>{#snippet core()}<div><b>{round[at]?.label ?? ""}</b>{#if round[at]?.detail}<small>{round[at]?.detail}</small>{/if}{#if round[at]?.beside}{@render besideButton(round[at]!)}{/if}</div>{/snippet}</Ring>
    </div>
  {:else if all.length}
    <div class="tiles" id="palette-list" role="listbox" aria-label="모든 앱" bind:this={list} style:--n={COLUMNS}>
      {#each all as item, i (item.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="tile plate" role="option" tabindex="-1" id={`opt-${i}`} aria-selected={i === at} title={item.label} onpointermove={() => (at = i)} onclick={(e) => run(item, e.altKey)}><AppIcon id={item.appId ?? ""} name={item.label} size={50} /><span>{item.label}</span>{#if item.beside && at === i}{@render besideButton(item)}{/if}</div>
      {/each}
    </div>
  {:else}
  <div class="list" id="palette-list" role="listbox" aria-label="결과" bind:this={list}>
    {#each shown as item, i (item.id)}
      {#if !query && (look === "list" || look === "phone") && item.group !== shown[i - 1]?.group}<div class="heading" role="presentation">{item.group}</div>{/if}
      <!-- Keyboard use goes through the search field, which keeps the focus. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="item plate" role="option" tabindex="-1" id={`opt-${i}`} aria-selected={i === at} onpointermove={() => (at = i)} onclick={(e) => run(item, e.altKey, e.metaKey || e.ctrlKey)}>
        {#if item.appId}<AppIcon id={item.appId} name={item.label} size={24} />{:else}<span class="dot"><Pix name={item.pic ?? PICS[item.group] ?? "right"} size={16} /></span>{/if}
        <span class="label">{item.label}</span>
        {#if item.detail}<small>{item.detail}</small>{/if}
        {#if item.beside && i === at}{@render besideButton(item)}{/if}
        {#if item.hit && i === at}
          <button class="give" type="button" onclick={(e) => { e.stopPropagation(); giving = item.hit; }}>에어드롭으로 보내기</button>
        {:else if item.facts && look === "files"}<small class="size">{item.facts[0]}</small><small class="date">{item.facts[1]}</small>{/if}
      </div>
    {:else}
      <p class="dim">{look === "files" && !query.trim() ? "이름의 일부나 초성을 입력하세요. 폴더 이름을 함께 쓰면 좁혀집니다." : look === "phone" ? "이 말이 들어 있는 알림이 없습니다" : found?.failed ?? (found?.reading ? "파일 이름을 읽고 있습니다" : "검색 결과가 없습니다")}</p>
    {/each}
  </div>
  {/if}
  <footer>
    <span role="status">{notice || (!MAC && toggle.message) || (look === "files" && found?.on && query.trim() && found.total ? `${found.total.toLocaleString("ko-KR")}개${found.total > found.hits.length ? ` 중 ${found.hits.length}개` : ""}` : "")}</span>{#if !notice && active[at]?.reveal}<span>{MAC ? "⌘↩" : "Ctrl+Enter"} 위치 보기</span>{/if}
    {#if !notice && active[at]?.beside}<span>{MAC ? "⌥↩" : "Alt+Enter"}: Slide Over로 열기</span>{/if}
  </footer>
</div>

<style>
  .palette { height: 100%; display: flex; flex-direction: column; } :global(:root[data-sheet="top"]) .palette { padding: 30px var(--end) 4px; }
  .head { display: flex; flex: none; align-items: center; gap: 8px; padding: 16px 16px 8px; }
  .seg { padding: 4px; gap: 8px; border-radius: 22px; }
  .seg [role="switch"] { transition: opacity 160ms, color 160ms; }
  .seg button, .set { flex: none; display: grid; place-items: center; width: 36px; height: 36px; padding: 0; border: 0; border-radius: 50%; background: none; }
  .seg button::before { border-radius: 50%; }
  .seg button[aria-checked="true"] { color: #15171b; }
  .seg button[aria-checked="true"]::before { background: white; }
  .seg [role="switch"][aria-checked="false"] { opacity: .65; }
  .seg [role="switch"]:enabled:hover { opacity: 1; }
  .seg button:disabled[aria-busy="false"] { opacity: .28; }
  .seg button[aria-busy="true"] { animation: breathe 1.4s ease-in-out infinite; }
  @keyframes breathe { 50% { opacity: .42; } }
  @media (prefers-reduced-motion: reduce) {
    .seg button[aria-busy="true"] { animation: none; opacity: .75; }
  }
  .ring { flex: 1; display: grid; place-items: center; min-height: 0; animation: open 160ms cubic-bezier(0.2, 0.78, 0.2, 1); }
  @keyframes open { from { opacity: 0; scale: 0.94; } }
  .tiles { display: grid; grid-template-columns: repeat(var(--n), 1fr); flex: 1; align-content: start; gap: 2px; min-height: 0; overflow-y: auto; padding: 4px 14px 10px; animation: open 160ms cubic-bezier(0.2, 0.78, 0.2, 1); }
  .tile { display: grid; justify-items: center; gap: 6px; min-width: 0; padding: 11px 2px 9px; border-radius: 18px; } .tile.plate::before { border-radius: 18px; background: var(--hover); } .tile.plate[aria-selected="true"] { color: inherit; }
  .tile span { max-width: 100%; overflow: hidden; font-size: 11.5px; text-overflow: ellipsis; white-space: nowrap; }
  input { height: 44px; flex: 1; min-width: 0; padding: 0 20px; border: 0; border-radius: 22px; background: var(--surface); font-size: 17px; user-select: text; -webkit-user-select: text; }
  input:focus-visible { outline: none; }
  .list { flex: 1; min-height: 0; overflow-y: auto; padding: 0 12px 8px; }
  .targets {display:flex;align-items:center;gap:8px;flex-wrap:wrap;padding:6px 14px;font-size:13px}
  .targets button {background:var(--hover);color:inherit;padding:6px 10px;border-radius:8px}
  @media (max-width: 560px) {
    .head.windows { padding-inline: 8px; }
    .windows input { padding-inline: 8px; }
  }
  .set { color: inherit; }
  .set:hover { background: color-mix(in srgb, currentColor 14%, transparent); }
  .heading { padding: 12px 14px 5px; font-size: 14px; font-weight: 700; }
  .item { display: flex; align-items: center; gap: 12px; min-height: 42px; padding: 4px 14px; border-radius: 21px; }
  .beside { position: relative; flex: none; padding: 4px 8px; color: inherit; background: #8883; border-radius: 12px; font-size: 11px; }
  .beside:hover, .beside:focus-visible { background: #8887; }
  .tile { position: relative; }
  .tile .beside { position: absolute; right: 0; top: 0; background: var(--paper, #43464d); color: white; }
  .give { flex: none; border: 0; padding: 6px 10px; border-radius: 14px; color: inherit; background: #80808033; font-size: 12px; }
  .item::before { border-radius: 21px; }
  .item[aria-selected="true"] small { color: inherit; opacity: 0.75; }
  .label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { flex: none; max-width: 45%; overflow: hidden; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; }
  .dot { width: 24px; height: 24px; flex: none; display: grid; place-items: center; }
  .size { width: 62px; max-width: none; text-align: right; } .date { width: 82px; max-width: none; text-align: right; } p { padding: 16px 12px; }
  footer { display: flex; flex: none; justify-content: space-between; min-height: 38px; padding: 6px 24px 14px; color: var(--dim); font-size: 12px; }
</style>
