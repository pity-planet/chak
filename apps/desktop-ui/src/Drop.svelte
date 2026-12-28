<script lang="ts">
  import { onMount } from "svelte";
  import { call, subscribe, type Cue, type FileAction, type FileInput, type FileInfo, type FilePlan, type FilePreset, type FileTool, type HeldFiles, type Job, type SharePeer, type ShareState } from "./lib/api";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";
  import Ground from "./look/Ground.svelte";
  import Pix from "./look/Pix.svelte";
  import Ring from "./look/Ring.svelte";

  type Tool = FileTool;
  const TOOLS: { id: Tool; label: string; fits: (f: FileInput[]) => boolean; why: string }[] = [
    { id: "image", label: "이미지", fits: (f) => all(f, "image"), why: "이미지만 가능" },
    { id: "compress", label: "압축", fits: (f) => f.length > 0 && f.every((i) => i.group === "image" || i.group === "pdf" || i.kind === "mp4"), why: "이미지·PDF·MP4만" },
    { id: "upscale", label: "확대", fits: (f) => all(f, "image"), why: "이미지만 가능" },
    { id: "edit", label: "편집", fits: (f) => f.length === 1 && all(f, "image"), why: "이미지 1장만" },
    { id: "pdf", label: "PDF", fits: (f) => all(f, "pdf") || all(f, "image"), why: "PDF·이미지만" },
    { id: "media", label: "영상", fits: (f) => all(f, "media"), why: "영상·오디오만" },
    { id: "trim", label: "자르기", fits: (f) => f.length === 1 && all(f, "media"), why: "영상·오디오 1개만" },
    { id: "text", label: "받아쓰기", fits: (f) => all(f, "media") || all(f, "text"), why: "영상·오디오·자막만" },
    { id: "zip", label: "ZIP", fits: (f) => f.length > 0, why: "파일을 추가하세요" },
    { id: "document", label: "문서", fits: (f) => f.length > 0 && f.every((i) => i.group === "pdf" || i.group === "other" || i.group === "text"), why: "문서만 가능" },
  ];
  const all = (f: FileInput[], group: FileInput["group"]) => f.length > 0 && f.every((i) => i.group === group);

  /** Choices small enough to stay on the ring: one press picks the format and starts. The rest opens the card. */
  interface Wedge { id: string; label: string; off?: string | undefined; act: () => void }

  let inputs = $state<FileInput[]>([]);
  let problems = $state<string[]>([]);
  /** Set while a dropped folder waits for the user to agree to what was found in it. */
  let folder = $state<number | null>(null);
  let presets = $state<FilePreset[]>([]);
  let order = $state<Tool[]>([]);
  let naming = $state("");
  let jobs = $state<Job[]>([]);
  let over = $state(false);
  let tool = $state<Tool | null>(null);
  let asList = $state(false);
  /** The card is open: settings, a list or the jobs. Otherwise the panel is a plain circle. */
  let opened = $state(false);
  let outer = $state<Tool | null>(null);
  let aim = $state(-1);
  let info = $state<FileInfo | null>(null);
  let plan = $state<FilePlan | null>(null);
  let planError = $state("");
  let notice = $state("");

  // Options of the tools; kept while the panel lives, so the last choice is offered again.
  let format = $state<"webp" | "jpeg" | "png" | "heic">("webp");
  let flat = $state(false);
  let documentTo = $state<"document_text" | "document_pdf">("document_text");
  let shrink = $state<number | null>(null);
  /** Earlier states of the picture being edited, for undo. */
  let past = $state<string[]>([]);
  let cues = $state<Cue[] | null>(null);
  let page = $state(0);
  let sample = $state<{ mime: string; data: string } | null>(null);
  let compared = $state<{ before: string; after: string; sizes: string } | null>(null);
  let detail = $state<number | null>(null);
  let quality = $state(82);
  let keepMetadata = $state(false);
  let factor = $state(2);
  let turns = $state(0);
  let mirror = $state(false);
  let maxSide = $state<number | null>(null);
  let crop = $state<{ x: number; y: number; w: number; h: number } | null>(null);
  let pdfMode = $state<"images" | "split">("images");
  let ranges = $state("1");
  let target = $state<"mp4" | "mp4_small" | "m4a" | "wav" | "flac" | "mp3" | "webm">("m4a");
  let start = $state(0);
  let end = $state(10);
  let locale = $state("ko-KR");
  let textFormat = $state<"srt" | "vtt" | "txt">("srt");

  const action = $derived.by((): FileAction | null => {
    switch (tool) {
      case "image": return { action: "convert_image", format, quality, keepMetadata, ...(flat ? { options: { background: [255, 255, 255] as [number, number, number] } } : {}) };
      case "compress": return { action: "compress", quality, ...(shrink ? { maxSide: shrink } : {}) };
      case "upscale": return { action: "upscale", factor };
      case "edit": return { action: "edit_image", keepMetadata, edit: { crop, turns, mirror, maxSide } };
      case "document": return { action: documentTo };
      case "pdf":
        if (all(inputs, "image")) return { action: "images_to_pdf" };
        if (inputs.length > 1) return { action: "pdf_merge" };
        return pdfMode === "images" ? { action: "pdf_to_images", format: "png", maxSide: 2000 } : { action: "pdf_split", ranges };
      case "media": return { action: "convert_media", target };
      case "trim": return { action: "trim_media", start, end };
      case "text": return cues ? { action: "edit_subtitle", cues, format: textFormat } : all(inputs, "text") ? { action: "convert_subtitle", format: textFormat } : { action: "transcribe", locale, format: textFormat };
      case "zip": return { action: "zip" };
      default: return null;
    }
  });

  let asked = 0;
  $effect(() => {
    const wanted = action ? $state.snapshot(action) : null;
    const turn = ++asked;
    if (!wanted) { plan = null; planError = ""; return; }
    const timer = setTimeout(async () => {
      try {
        const p = await call("files.plan", { action: wanted });
        if (turn === asked) { plan = p; planError = ""; }
      } catch (e) {
        if (turn === asked) { plan = null; planError = e instanceof Error ? e.message : "확인하지 못했습니다."; }
      }
    }, 120);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    if (!notice) return;
    const t = setTimeout(() => (notice = ""), 8000);
    return () => clearTimeout(t);
  });

  async function act(work: () => Promise<unknown>) {
    try { await work(); } catch (e) { notice = e instanceof Error ? e.message : "처리하지 못했습니다."; }
  }
  function receive(s: HeldFiles) {
    inputs = s.inputs;
    folder = s.folder;
    problems = s.problems;
    if (problems[0]) notice = problems[0];
    tool = null;
    info = null;
    outer = null;
    aim = -1;
    if (s.inputs.length) unfold(false);
  }
  function unfold(open: boolean) { if (opened !== open) { opened = open; void act(() => call("drop.open", { open })); } }
  async function choose(id: Tool) {
    tool = id;
    outer = null;
    unfold(true);
    crop = null; turns = 0; mirror = false; maxSide = null; info = null; past = []; cues = null; page = 0; sample = null;
    if (id === "media") target = inputs.some((i) => i.kind === "mp4") ? "mp4_small" : "m4a";
    if (id === "edit" || id === "trim" || (id === "pdf" && inputs.length === 1)) {
      await act(async () => {
        info = await call("files.describe", { index: 0 });
        if (info.av) { start = 0; end = Math.floor(info.av.seconds * 10) / 10; }
      });
    }
  }
  const TOOLBOX = $derived(order.length ? order.map((id) => TOOLS.find((t) => t.id === id)).filter((t): t is (typeof TOOLS)[number] => !!t) : TOOLS);
  const edited = () => ({ crop, turns, mirror, maxSide });
  /** Every change of the picture can be taken back, one by one. */
  function change(work: () => void) { past = [...past, JSON.stringify(edited())]; work(); }
  function undo() { const last = past.at(-1); if (!last) return; ({ crop, turns, mirror, maxSide } = JSON.parse(last) as ReturnType<typeof edited>); past = past.slice(0, -1); sample = null; }
  const preview = () => act(async () => { if (action) sample = await call("files.preview", { index: 0, history: [$state.snapshot(action) as FileAction], step: 0 }); });
  const turnPage = (by: number) => act(async () => { page = Math.min((info?.pages ?? 1) - 1, Math.max(0, page + by)); info = { ...info, ...(await call("files.describe", { index: 0, page })) }; });
  const openCues = () => act(async () => { cues = await call("files.cues", { index: 0 }); });
  const compare = (j: Job) => act(async () => {
    const [a, b] = await Promise.all([call("files.describe", { index: 0 }), call("files.describe", { index: 0, job: j.id })]);
    if (a.picture && b.picture) compared = { before: a.picture, after: b.picture, sizes: `${a.size?.join("×")} → ${b.size?.join("×")}` };
  });
  const clockOf = (t: number) => `${Math.floor(t / 60)}:${(t % 60).toFixed(1).padStart(4, "0")}`;
  const savePreset = () => act(async () => { if (action && naming.trim()) { presets = await call("files.presets", { presets: [...presets, { label: naming.trim(), action: $state.snapshot(action) as FileAction }] }); naming = ""; notice = "내 도구에 저장했습니다"; } });
  const raise = (id: Tool) => act(async () => { const l = TOOLBOX.map((t) => t.id); const i = l.indexOf(id); if (i > 0) { l.splice(i - 1, 0, ...l.splice(i, 1)); order = await call("files.order", { tools: l }); } });
  const run = () => act(async () => {
    if (!action) return;
    await call("files.enqueue", { action: $state.snapshot(action) });
    tool = null;
    unfold(false);
  });
  const quick = (a: FileAction) => act(async () => { await call("files.enqueue", { action: a }); outer = null; });
  const only = $derived(inputs.length === 1 ? inputs[0] : undefined);
  const inner = $derived(TOOLBOX.map((t): Wedge => ({ id: t.id, label: t.label, off: t.fits(inputs) ? undefined : t.why, act: () => { if (LAYERED.includes(t.id)) { outer = t.id; aim = -1; } else void choose(t.id); } })).concat(presets.length ? [{ id: "mine", label: "내 도구", off: inputs.length ? undefined : "파일을 추가하세요", act: () => { mine = true; } }] : []));
  let mine = $state(false);
  /** Other computers of the user that are there, and whether one of them is being chosen. */
  let peers = $state<SharePeer[]>([]);
  let whom = $state(false);
  const give = (p: SharePeer) => act(async () => { await call("share.send", { id: p.id, what: "held" }); whom = false; aim = -1; });
  const LAYERED: Tool[] = ["image", "compress", "upscale", "media", "text"];
  const second = $derived.by((): Wedge[] => {
    if (whom) return peers.map((p) => ({ id: p.id, label: p.name, act: () => void give(p) }));
    if (mine) return presets.slice(0, 8).map((p) => ({ id: p.label, label: p.label, act: () => { mine = false; void quick(p.action); } }));
    const more: Wedge = { id: "more", label: "자세히", act: () => { if (outer) void choose(outer); } };
    switch (outer) {
      case "image": return [...(["png", "jpeg", "webp", "heic"] as const).map((f): Wedge => ({ id: f, label: f.toUpperCase(), off: only?.kind === f ? "현재 형식" : undefined, act: () => void quick({ action: "convert_image", format: f, quality, keepMetadata }) })), { id: "pdf", label: "PDF", act: () => void quick({ action: "images_to_pdf" }) }, more];
      case "compress": return [...([[60, "작게"], [80, "보통"], [92, "고화질"]] as const).map(([q, label]): Wedge => ({ id: label, label, act: () => void quick({ action: "compress", quality: q }) })), more];
      case "upscale": return ([2, 4] as const).map((f): Wedge => ({ id: `x${f}`, label: `${f}배`, act: () => void quick({ action: "upscale", factor: f }) }));
      case "media": return [...([["mp4", "MP4"], ["mp4_small", "작은 MP4"], ["m4a", "M4A"], ["wav", "WAV"], ["flac", "FLAC"]] as const).map(([t, label]): Wedge => ({ id: t, label, act: () => void quick({ action: "convert_media", target: t }) }))];
      case "text": return [...(["srt", "vtt", "txt"] as const).map((f): Wedge => ({ id: f, label: f.toUpperCase(), act: () => void quick(all(inputs, "text") ? { action: "convert_subtitle", format: f } : { action: "transcribe", locale, format: f }) })), more];
      default: return [];
    }
  });
  const busy = $derived(jobs.filter((j) => j.status === "running" || j.status === "queued" || j.status === "cancelling"));
  const last = $derived(jobs[0]);
  const share = $derived(busy.length ? (busy.find((j) => j.status === "running")?.progress ?? null) : null);
  const wedges = $derived(second.length ? [...second, { id: "back", label: "뒤로", act: () => { outer = null; mine = false; whom = false; aim = -1; } } satisfies Wedge] : [...inner, ...(peers.length && inputs.length ? [{ id: "send", label: "내 기기", act: () => { const [one] = peers; if (peers.length === 1 && one) void give(one); else { whom = true; aim = -1; } } } satisfies Wedge] : []), { id: "list", label: "더 보기", act: () => { asList = true; unfold(true); } } satisfies Wedge]);
  /** A small picture of the one file that was dropped, for the middle. */
  let thumb = $state<string | null>(null);
  $effect(() => { const f = only; thumb = null; if (f?.group === "image" || f?.group === "pdf") void call("files.describe", { index: 0 }).then((i) => { if (only === f) thumb = i.picture ?? null; }, () => {}); });
  const going = $derived(busy[0]);
  /** The middle is one button; what it does is what it says. */
  const heart = $derived.by((): { big: string; small: string; hint: string; act: () => void } => {
    const pointed = wedges[aim];
    if (over) return { big: "놓기", small: "원본은 그대로", hint: "여기에 놓으세요", act: () => {} };
    if (pointed && inputs.length) return { big: pointed.label, small: pointed.off ?? "", hint: pointed.label, act: pointed.off ? () => {} : pointed.act };
    if (folder !== null) return { big: `${inputs.length}개`, small: "추가하기", hint: "폴더에서 찾은 파일입니다. 하위 폴더와 숨김 파일은 제외했습니다. 누르면 추가합니다.", act: () => void act(async () => { if (folder !== null) receive(await call("files.confirm_folder", { folder })); }) };
    if (going) return { big: share === null ? "···" : `${Math.round(share * 100)}%`, small: "취소", hint: `${going.title}${share === null ? "" : ` ${Math.round(share * 100)}%`}. 누르면 취소합니다.`, act: () => void act(() => call("jobs.cancel", { job: going.id })) };
    if (inputs.length) return { big: only ? "" : `${inputs.length}개`, small: only?.name ?? size(total), hint: `${only?.name ?? `파일 ${inputs.length}개`} · ${size(total)}. 누르면 목록을 비웁니다.`, act: () => void act(() => call("files.clear", {})) };
    if (last) return { big: last.status === "succeeded" ? "완료" : last.status === "partial" ? "일부 완료" : "실패", small: last.result ? "폴더에서 보기" : "자세히", hint: outcome(last), act: () => { if (last.result) void act(() => call("jobs.reveal", { job: last.id })); else { asList = true; unfold(true); } } };
    return { big: "", small: "파일 놓기", hint: "파일을 끌어다 놓거나 눌러서 선택하세요", act: () => void act(() => call("files.pick", {})) };
  });
  onMount(() => {
    void act(async () => {
      receive(await call("files.current", {}));
      jobs = await call("jobs.list", {});
      const p = await call("files.preferences", {});
      presets = p.presets; order = p.order;
      const c = p.last["compress"], i = p.last["convert_image"], m = p.last["convert_media"];
      if (c && "quality" in c) quality = c.quality;
      if (i && "format" in i && ["webp", "jpeg", "png", "heic"].includes(i.format)) format = i.format as typeof format;
      if (m && "target" in m) target = m.target;
    });
    // Only there when the function is on.
    void call("share.status", {}).then((s) => (peers = s.peers.filter((p) => p.linked)), () => {});
    const stop = subscribe(({ type, payload }) => {
      if (type === "files.changed") receive(payload as HeldFiles);
      else if (type === "share.changed") peers = (payload as ShareState).peers.filter((p) => p.linked);
      else if (type === "slide.visibility" && !(payload as { visible: boolean }).visible) { outer = null; tool = null; asList = false; if (opened) unfold(false); }
      else if (type === "files.dragging") over = (payload as { over: boolean }).over;
      else if (type === "jobs.changed") {
        const j = payload as Job;
        jobs = jobs.some((x) => x.id === j.id) ? jobs.map((x) => (x.id === j.id ? j : x)) : [j, ...jobs];
      }
    }, () => void act(async () => { jobs = await call("jobs.list", {}); }));
    const asked = (e: Event) => { const v = (e as CustomEvent<string>).detail; outer = TOOLS.find((t) => t.id === v)?.id ?? null; };
    window.addEventListener("ol:view", asked);
    return () => { window.removeEventListener("ol:view", asked); void stop.then((f) => f()); };
  });

  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.isComposing) return;
    e.preventDefault();
    if (tool) { tool = null; unfold(false); }
    else if (outer || mine || whom) { outer = null; mine = false; whom = false; }
    else if (opened) { asList = false; unfold(false); }
    else void act(() => call("drop.toggle", {}));
  }

  const size = (n: number) => (n < 1000 ? `${n} B` : n < 1e6 ? `${(n / 1e3).toFixed(0)} KB` : `${(n / 1e6).toFixed(1)} MB`);
  const total = $derived(inputs.reduce((s, i) => s + i.bytes, 0));
  const statusText = { queued: "대기 중", running: "진행 중", cancelling: "취소 중", succeeded: "완료", failed: "실패", partial: "일부 완료" } as const;
  const tone = { queued: "off", running: "wait", cancelling: "wait", succeeded: "good", failed: "bad", partial: "wait" } as const;
  function outcome(j: Job): string {
    if (j.status === "failed") return j.error ?? "";
    if (!j.result) return "";
    const { inputBytes, outputBytes, made, failures } = j.result;
    const change = j.kind === "compress" && outputBytes < inputBytes ? ` (${Math.round((1 - outputBytes / inputBytes) * 100)}% 감소)` : "";
    return `${made.length === 1 ? made[0]?.name : `파일 ${made.length}개`} · ${size(inputBytes)} → ${size(outputBytes)}${change}${failures.length ? ` · 실패 ${failures.length}개: ${failures[0]?.message}` : ""}`;
  }

  /** The part to keep, by number: the same as drawing it. */
  function part(k: "x" | "y" | "w" | "h", n: number) {
    const [w, h] = info?.size ?? [0, 0];
    if (!w || !h || !Number.isFinite(n)) return;
    const c = { ...(crop ?? { x: 0, y: 0, w, h }), [k]: Math.round(n) }, x = Math.min(w - 8, Math.max(0, c.x)), y = Math.min(h - 8, Math.max(0, c.y));
    change(() => (crop = { x, y, w: Math.min(w - x, Math.max(8, c.w)), h: Math.min(h - y, Math.max(8, c.h)) }));
  }
  /** Dragging over the picture marks the part to keep, in real pixels. */
  function mark(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    const [w, h] = info?.size ?? [0, 0];
    if (e.button !== 0 || !w || !h) return;
    const box = el.getBoundingClientRect();
    const at = (p: PointerEvent) => ({
      x: Math.round(Math.min(1, Math.max(0, (p.clientX - box.left) / box.width)) * w),
      y: Math.round(Math.min(1, Math.max(0, (p.clientY - box.top) / box.height)) * h),
    });
    const from = at(e);
    past = [...past, JSON.stringify(edited())];
    const move = (p: PointerEvent) => {
      const to = at(p);
      const next = { x: Math.min(from.x, to.x), y: Math.min(from.y, to.y), w: Math.abs(to.x - from.x), h: Math.abs(to.y - from.y) };
      crop = next.w > 4 && next.h > 4 ? next : null;
    };
    el.setPointerCapture(e.pointerId);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", () => el.removeEventListener("pointermove", move), { once: true });
  }
</script>

<svelte:window onkeydown={onKey} />

{#if !opened}
  <Ring slices={wedges} bind:aim name={(outer && TOOLS.find((t) => t.id === outer)?.label) || "파일 작업"} full={over} onpick={(i) => { const w = wedges[i]; if (w && !w.off) w.act(); }}>
    {#snippet rim()}{#if busy.length}<circle class={["going", { unsure: share === null }]} cx="150" cy="150" r="61" pathLength="100" stroke-dasharray={`${share === null ? 22 : Math.max(1, share * 100)} 100`} />{/if}{/snippet}
    {#snippet core()}<button type="button" aria-label={heart.hint} title={heart.hint} onclick={heart.act}>
      {#if thumb && aim < 0 && !over && !going}<img src={`data:image/png;base64,${thumb}`} alt="" />{:else if heart.big}<b>{heart.big}</b>{:else}<Pix name="drop" size={30} />{/if}
      {#if heart.small}<small>{heart.small}</small>{/if}
    </button>{/snippet}
  </Ring>
{:else}
<Ground hue="teal" />
<header>
  <h1>파일 변환</h1>
  <button class="tool" type="button" aria-label="원형으로 보기" title="원형으로 보기" onclick={() => { tool = null; asList = false; unfold(false); }}><Pix name="ring" size={16} /></button>
  <button class="tool" type="button" aria-label="닫기" onclick={() => act(() => call("drop.toggle", {}))}><Pix name="close" size={14} /></button>
</header>

<main class={{ over }}>
  {#if tool && action}
    <section class="options">
      <div class="line"><button class="btn" type="button" onclick={() => { tool = null; if (!asList) unfold(false); }} aria-label="뒤로"><Pix name="left" size={12} /></button><b class="grow">{TOOLS.find((x) => x.id === tool)?.label}</b></div>
      {#if tool === "image"}
        <label class="field">형식<select class="btn" bind:value={format}><option value="webp">WebP</option><option value="jpeg">JPEG</option><option value="png">PNG</option><option value="heic">HEIC</option></select></label>
        <div class="field">투명한 부분을 흰색으로<Switch checked={flat} label="투명한 부분을 흰색으로" onchange={(v) => (flat = v)} /></div>
      {/if}
      {#if tool === "compress" && all(inputs, "image")}<label class="field">긴 쪽 최대 길이<select class="btn" value={String(shrink ?? "")} onchange={(e) => (shrink = Number(e.currentTarget.value) || null)}><option value="">원본 크기</option>{#each [3840, 2560, 1920, 1280] as n (n)}<option value={String(n)}>{n}px</option>{/each}</select></label>{/if}
      {#if tool === "document"}<label class="field">변환할 형식<select class="btn" bind:value={documentTo}><option value="document_text">텍스트 (TXT)</option><option value="document_pdf">PDF</option></select></label>{/if}
      {#if (tool === "image" && format !== "png") || tool === "compress"}
        <label class="field">품질 {quality}<input type="range" min="30" max="100" bind:value={quality} /></label>
      {/if}
      {#if tool === "image" || tool === "edit"}
        <div class="field">촬영 정보 유지<Switch checked={keepMetadata} label="촬영 정보 유지" onchange={(v) => (keepMetadata = v)} /></div>
      {/if}
      {#if tool === "upscale"}
        <label class="field">배율<select class="btn" bind:value={factor}><option value={2}>2배</option><option value={4}>4배</option></select></label>
      {/if}
      {#if tool === "edit" && info?.picture}
        <div class="stage"><!-- The number fields below do the same from the keyboard. -->
          <div class="picture" onpointerdown={mark} role="presentation">
            <img src={`data:image/png;base64,${info.picture}`} alt="편집할 이미지" draggable="false" />
            {#if crop && info.size}<i style:left={`${(crop.x / info.size[0]) * 100}%`} style:top={`${(crop.y / info.size[1]) * 100}%`} style:width={`${(crop.w / info.size[0]) * 100}%`} style:height={`${(crop.h / info.size[1]) * 100}%`}></i>{/if}
          </div>
        </div>
        <details><summary>{crop ? `${crop.w}×${crop.h}` : `전체 ${info.size?.join("×")}`}</summary>
          <div class="line parts">{#each [["x", "왼쪽"], ["y", "위"], ["w", "너비"], ["h", "높이"]] as const as [k, name] (k)}<label>{name}<input type="number" min="0" value={crop?.[k] ?? (k === "w" ? info.size?.[0] : k === "h" ? info.size?.[1] : 0)} onchange={(e) => part(k, e.currentTarget.valueAsNumber)} /></label>{/each}</div></details>
        <div class="line">
          <button class="btn" type="button" onclick={() => change(() => (turns = (turns + 1) % 4))}>오른쪽으로 회전{turns ? ` (${turns * 90}°)` : ""}</button>
          <button class="btn" type="button" aria-pressed={mirror} onclick={() => change(() => (mirror = !mirror))}>좌우 뒤집기{mirror ? " ✓" : ""}</button>
          {#if crop}<button class="btn" type="button" onclick={() => change(() => (crop = null))}>자르기 취소</button>{/if}
          <button class="btn" type="button" disabled={!past.length} onclick={undo}>실행 취소</button><button class="btn" type="button" onclick={preview}>결과 보기</button>
        </div>
        <label class="field">긴 쪽 최대 길이<input class="btn num" type="number" min="16" max="20000" placeholder="원본" value={maxSide} onchange={(e) => { const n = e.currentTarget.valueAsNumber; maxSide = Number.isFinite(n) && n >= 16 ? Math.round(n) : null; }} /></label>
      {/if}
      {#if tool === "pdf" && inputs.length === 1 && all(inputs, "pdf")}
        <label class="field">작업<select class="btn" bind:value={pdfMode}><option value="images">쪽마다 이미지로 저장</option><option value="split">쪽 나누기</option></select></label>
        {#if pdfMode === "split"}<label class="field">쪽 {info?.pages ? `(전체 ${info.pages}쪽)` : ""}<input class="btn num wide" type="text" bind:value={ranges} placeholder="1-3, 5" /></label>{/if}
      {/if}
      {#if info?.pages && info.picture}<div class="stage"><img class="page" src={`data:image/png;base64,${info.picture}`} alt={`${page + 1}쪽`} /><div class="line"><button class="btn" type="button" aria-label="이전 쪽" disabled={page === 0} onclick={() => turnPage(-1)}><Pix name="left" size={10} /></button><small>{page + 1} / {info.pages}</small><button class="btn" type="button" aria-label="다음 쪽" disabled={page >= info.pages - 1} onclick={() => turnPage(1)}><Pix name="right" size={10} /></button></div></div>{/if}
      {#if sample}<div class="stage">{#if sample.mime.startsWith("image")}<img class="page" src={`data:${sample.mime};base64,${sample.data}`} alt="결과 미리보기" />{:else if sample.mime.startsWith("video")}<!-- svelte-ignore a11y_media_has_caption --><video class="page" controls src={`data:${sample.mime};base64,${sample.data}`}></video>{:else if sample.mime.startsWith("audio")}<audio controls src={`data:${sample.mime};base64,${sample.data}`}></audio>{/if}</div>{/if}
      {#if tool === "media"}
        <label class="field">형식<select class="btn" bind:value={target}><option value="mp4">MP4 영상</option><option value="mp4_small">작은 MP4 (720p)</option><option value="m4a">M4A 오디오</option><option value="wav">WAV 오디오</option><option value="flac">FLAC 오디오 (무손실)</option></select></label>
      {/if}
      {#if tool === "trim"}
        <label class="field">시작 시간(초)<input class="btn num" type="number" min="0" step="0.1" bind:value={start} /></label>
        <label class="field">끝 시간(초){info?.av ? `, 전체 ${info.av.seconds.toFixed(1)}초` : ""}<input class="btn num" type="number" min="0" step="0.1" bind:value={end} /></label>
        <button class="btn" type="button" disabled={end - start > 15 || end <= start} onclick={preview}>이 구간 미리보기</button>{#if end - start > 15}<small>15초까지 미리 볼 수 있습니다</small>{/if}
      {/if}
      {#if tool === "text"}
        {#if !all(inputs, "text")}<label class="field">말하는 언어<select class="btn" bind:value={locale}><option value="ko-KR">한국어</option><option value="en-US">영어</option><option value="ja-JP">일본어</option></select></label>{/if}
        <label class="field">저장 형식<select class="btn" bind:value={textFormat}><option value="srt">SRT 자막</option><option value="vtt">VTT 자막</option><option value="txt">텍스트만 (TXT)</option></select></label>
        {#if inputs.length === 1 && all(inputs, "text") && !cues}<button class="btn" type="button" onclick={openCues}>자막 편집</button>{/if}
        {#if cues}<div class="cues">{#each cues as c, i (i)}<div class="cue"><input type="number" step="0.1" min="0" bind:value={c.start} aria-label={`${i + 1}번째 자막 시작 시간(초)`} title={clockOf(c.start)} /><input type="number" step="0.1" min="0" bind:value={c.end} aria-label={`${i + 1}번째 자막 끝 시간(초)`} title={clockOf(c.end)} /><button class="x" type="button" aria-label={`${i + 1}번째 자막 삭제`} onclick={() => (cues = cues?.filter((_, n) => n !== i) ?? null)}><Pix name="close" size={9} /></button><textarea rows="2" bind:value={c.text} aria-label={`${i + 1}번째 자막 내용`}></textarea></div>{/each}</div>{/if}
      {/if}
      <div class="plan">
        {#if planError}<State tone="bad" text="변환할 수 없음" /><p role="alert">{planError}</p>
        {:else if plan}
          <b>만들 파일 {plan.outputs.length}개</b>
          <ul>{#each plan.outputs.slice(0, 4) as o (o)}<li>{o}</li>{/each}{#if plan.outputs.length > 4}<li>외 {plan.outputs.length - 4}개</li>{/if}</ul>
          <!-- The first two are the same for everything. -->{#each plan.notes.slice(2) as n (n)}<p class="dim">{n}</p>{/each}
        {:else}<p class="dim">…</p>{/if}
      </div>
      <button class="btn strong go" type="button" disabled={!plan} onclick={run}>실행</button>
      {#if tool !== "text" || !cues}<form class="line" onsubmit={(e) => { e.preventDefault(); void savePreset(); }}><input class="btn grow" type="text" maxlength="40" bind:value={naming} placeholder="이 설정의 이름" aria-label="내 도구 이름" /><button class="btn" type="submit" disabled={!naming.trim() || !plan}>저장</button></form>{/if}
    </section>
  {:else}
      <section class="group list">
        {#each TOOLBOX as t, i (t.id)}
          <div class="line"><button class="item" type="button" disabled={!t.fits(inputs)} onclick={() => choose(t.id)}><span class="grow">{t.label}</span>{#if !t.fits(inputs)}<small>{t.why}</small>{/if}</button><button class="x" type="button" aria-label={`${t.label} 위로`} disabled={i === 0} onclick={() => raise(t.id)}><Pix name="up" size={10} /></button></div>
        {/each}
        {#each presets as p (p.label)}<div class="line"><button class="item" type="button" disabled={!inputs.length} onclick={() => quick(p.action)}><span class="grow">{p.label}</span><small>내 도구</small></button><button class="x" type="button" aria-label={`${p.label} 삭제`} onclick={() => act(async () => { presets = await call("files.presets", { presets: presets.filter((x) => x !== p) }); })}><Pix name="close" size={9} /></button></div>{/each}
      </section>
    {#if inputs.length}
      <p class="names">{inputs.slice(0, 3).map((i) => i.name).join(", ")}{inputs.length > 3 ? ` 외 ${inputs.length - 3}개` : ""}</p>
    {/if}
    {#each problems.slice(0, 3) as p (p)}<p class="bad">{p}</p>{/each}
    <div class="line center">
      <button class="btn" type="button" onclick={() => act(() => call("files.pick", {}))}>파일 선택…</button>
      {#if inputs.length}<button class="btn" type="button" onclick={() => act(() => call("files.clear", {}))}>목록 비우기</button>{/if}
    </div>
  {/if}

  {#if compared}<section class="stage"><div class="both"><figure><img src={`data:image/png;base64,${compared.before}`} alt="원본" /><figcaption>원본</figcaption></figure><figure><img src={`data:image/png;base64,${compared.after}`} alt="결과" /><figcaption>결과</figcaption></figure></div><small>{compared.sizes}</small><button class="btn" type="button" onclick={() => (compared = null)}>닫기</button></section>{/if}
  {#if jobs.length}
    <div class="line head"><h2 class="grow">최근 작업</h2>
      {#if jobs.some((j) => ["succeeded", "failed", "partial"].includes(j.status))}<button class="btn" type="button" onclick={() => act(async () => { jobs = await call("jobs.clear", {}); })}>기록 삭제</button>{/if}</div>
    <section class="group">
      {#each jobs as j (j.id)}
        <div class="job">
          <div class="line"><span class="grow name">{j.title}</span><State tone={tone[j.status]} text={statusText[j.status]} /></div>
          {#if j.status === "running" || j.status === "cancelling"}
            <progress max="1" value={j.progress ?? undefined} aria-label={`${j.title} 진행`}></progress>
            <button class="btn" type="button" disabled={j.status === "cancelling"} onclick={() => act(() => call("jobs.cancel", { job: j.id }))}>취소</button>
          {:else if j.status === "queued"}<button class="btn" type="button" onclick={() => act(() => call("jobs.cancel", { job: j.id }))}>취소</button>
          {:else}
            <small>{outcome(j)}</small>
            <div class="line">
              {#if j.result}<button class="btn" type="button" onclick={() => act(() => call("jobs.reveal", { job: j.id }))}>폴더에서 보기</button>{/if}
              {#if j.kind === "upscale" && j.result && only?.group === "image"}<button class="btn" type="button" onclick={() => compare(j)}>비교</button>{/if}
              {#if j.kind === "transcribe" && j.result}<button class="btn" type="button" onclick={() => act(async () => { await choose("text"); cues = await call("files.cues", { index: 0, job: j.id }); })}>자막 편집</button>{/if}
              <button class="btn" type="button" aria-expanded={detail === j.id} onclick={() => (detail = detail === j.id ? null : j.id)}>자세히</button>
              {#if j.status !== "succeeded"}<button class="btn" type="button" onclick={() => act(() => call("jobs.retry", { job: j.id }))}>다시 시도</button>{/if}
            </div>
            {#if detail === j.id}<ul class="log">{#if j.result}<li>{j.result.sourcesUnchanged ? "원본은 바뀌지 않았습니다" : "작업하는 동안 원본이 바뀌었습니다"}</li>{#each j.result.made as m (m.name)}<li>{m.name} · {size(m.bytes)}{m.size ? ` · ${m.size.join("×")}` : ""}</li>{/each}{/if}</ul>{/if}
          {/if}
        </div>
      {/each}
    </section>
  {/if}
</main>
{/if}
<div class={["notice", { round: !opened }]} role="status" aria-live="polite">{notice}</div>

<style>
  .going { fill: none; stroke: #fff; stroke-width: 3; stroke-linecap: round; transform: rotate(-90deg); transform-origin: 150px 150px; transition: stroke-dasharray 160ms; } .unsure { animation: around 1.4s linear infinite; } @keyframes around { to { transform: rotate(270deg); } }
  img { max-width: 70px; max-height: 52px; border-radius: 6px; box-shadow: 0 2px 6px #0006; }
  header { display: flex; align-items: center; gap: 4px; padding: 18px 14px 8px 22px; }
  header h1 { margin: 0 auto 0 0; }
  .tool { width: 34px; height: 34px; display: grid; place-items: center; border: 0; border-radius: 17px; background: none; color: var(--dim); }
  .tool:hover { background: var(--hover); }
  main { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 14px 44px; border-radius: 20px; transition: background-color 140ms; }
  main.over { background: color-mix(in srgb, var(--lit), transparent 88%); box-shadow: inset 0 0 0 2px var(--lit); }
  small { color: var(--dim); font-size: 11.5px; }
  .names { overflow: hidden; margin: 6px 0; color: var(--dim); font-size: 12px; text-align: center; text-overflow: ellipsis; white-space: nowrap; }
  .bad { color: var(--bad); font-size: 12px; text-align: center; }
  .line { display: flex; align-items: center; gap: 8px; }
  .center { justify-content: center; margin: 8px 0; }
  .head { margin-top: 14px; }
  .grow { flex: 1; min-width: 0; }
  .options { display: grid; gap: 11px; }
  .field { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 30px; }
  .num { width: 96px; } .parts label { display: grid; flex: 1; gap: 4px; font-size: 12px; } .parts input { width: 100%; }
  .wide { width: 150px; }
  input { user-select: text; -webkit-user-select: text; }
  .stage { display: grid; place-items: center; padding: 8px; border-radius: 18px; background: var(--surface); }
  .picture { position: relative; cursor: crosshair; touch-action: none; }
  .picture img { display: block; max-width: 100%; max-height: 220px; pointer-events: none; }
  .picture i { position: absolute; border: 2px solid var(--lit); background: color-mix(in srgb, var(--lit), transparent 82%); }
  .plan { display: grid; gap: 5px; padding: 12px; border-radius: 18px; background: var(--surface); }
  .plan b { font-weight: 550; }
  ul { margin: 0; padding-left: 18px; }
  li { overflow-wrap: anywhere; }
  .go { min-height: 38px; }
  .list { overflow: hidden; }
  .item { display: flex; align-items: center; width: 100%; min-height: 40px; padding: 4px 14px; border: 0; background: none; text-align: left; }
  .item:hover:not(:disabled) { background: var(--hover); }
  .item:disabled { opacity: 0.5; }
  .job { display: grid; gap: 6px; padding: 10px 12px; }
  .job + .job { border-top: 1px solid var(--line); }
  .job .btn { justify-self: start; min-height: 26px; padding: 2px 10px; font-size: 12px; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  progress { width: 100%; height: 5px; accent-color: var(--lit); }
  .notice { position: fixed; left: 24px; right: 24px; bottom: 26px; text-align: center; font-size: 12px; padding: 9px 16px; border-radius: 18px; background: var(--selected); color: var(--on-selected); }
  .notice:empty { opacity: 0; pointer-events: none; } .notice.round { right: 54px; bottom: 44px; left: 54px; }
  .page { max-width: 100%; max-height: 260px; border-radius: 10px; } .stage { gap: 8px; } .both { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; } figure { margin: 0; text-align: center; font-size: 12px; } .both img { width: 100%; border-radius: 10px; }
  .cues { display: grid; gap: 8px; max-height: 260px; overflow-y: auto; } .cue { display: grid; grid-template-columns: 1fr 1fr 28px; gap: 4px; } .cue textarea { grid-column: 1 / -1; } .cue :is(input, textarea) { min-width: 0; padding: 6px 10px; border: 0; border-radius: 12px; background: var(--surface); color: inherit; font: inherit; resize: vertical; user-select: text; -webkit-user-select: text; }
  .log { color: var(--dim); font-size: 12px; }
</style>
