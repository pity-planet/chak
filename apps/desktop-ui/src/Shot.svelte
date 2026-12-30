<script lang="ts">
  import { onMount, tick } from "svelte";
  import { call, CommandError, subscribe } from "./lib/api";
  import Ground from "./look/Ground.svelte";
  import Pix from "./look/Pix.svelte";
  import { History, bounds, cropBox, font, hit, ink, move, paint, type Mark, type Point, type Frame } from "./shot/draw";

  const tools = ["move","pen","arrow","rect","marker","letter","grid","crop"] as const;
  const keys = "vparhtmc";
  const names = ["이동","펜","화살표","사각형","형광펜","텍스트","모자이크","자르기"].map((name,i) => name+" ("+keys[i]!.toUpperCase()+")");
  const weights = ["얇게","보통","굵게"];
  const colors = ["#ff3b30","#ffcc00","#34c759","#2f7bff","#ffffff"];
  const labels = ["빨강","노랑","초록","파랑","흰색"];
  const sizes = [2,4,7];
  let tool = $state<typeof tools[number]>("pen"), color = $state(0), weight = $state(1);
  let base: HTMLCanvasElement, top: HTMLCanvasElement;
  let input = $state<HTMLInputElement>();
  let image: HTMLImageElement, history: History, scale = $state(1), version = 0;
  let frame = $state.raw<Frame>({ marks:[], crop:{ x:0,y:0,w:1,h:1 } });
  let crop = $derived(frame.crop);
  let width = $state(0), height = $state(0), ratio = $state(1);
  let zoom = $derived(Math.min(width/crop.w,height/crop.h));
  let ready = $state(false), busy = $state(false), error = $state("");
  let back = $state(false), ahead = $state(false), selected = -1;
  let start: Point | null = null, draft: Mark | null = null, pointer = -1;
  let typing = $state<Point | null>(null), value = $state("");
  let cursor = $state<Point | null>(null);
  let pending = 0, dirty = false;
  /** The picture as the host knows it: its number and what was drawn on it then. */
  let mine = 0, handed: Frame | null = null;
  let turn: Promise<unknown> = Promise.resolve();
  let copied = false;
  let saved = $state(false), retry = $state(false);
  let said = $state(""), quiet: ReturnType<typeof setTimeout> | undefined;
  let size = $derived(sizes[weight]! * scale * (tool === "marker" ? 5 : tool === "letter" ? 6 : 1));

  /** What was drawn goes back into the card. One after the other, however often it is asked for. */
  function hand(): Promise<void> {
    const next = turn.catch(() => {}).then(async () => {
      if (!mine || !handed || frame === handed) return;
      const now = frame, out = document.createElement("canvas");
      out.width = now.crop.w; out.height = now.crop.h;
      paint(out.getContext("2d")!,image,now.marks,now.crop);
      const png = out.toDataURL("image/png").split(",")[1];
      if (!png) throw new Error("그림을 PNG로 변환하지 못했습니다.");
      const result = await call("shot.apply",{ id:mine, png });
      mine = result.id;
      copied = result.copied;
      handed = now;
    });
    turn = next;
    return next;
  }
  /** Whatever way the page is left: nothing that was drawn is lost, and the host may forget the picture. */
  async function leave() {
    if (start) cancel();
    try { await hand(); } catch { return; }
    if (mine) await call("shot.close",{ id:mine }).catch(() => {});
  }

  async function load() {
    const id = ++version;
    cancel();
    await leave();
    if (version !== id) return;
    ready = busy = back = ahead = false;
    saved = retry = false;
    error = said = "";
    try {
      const data = await call("shot.image",{});
      const img = new Image();
      img.src = data.url;
      await img.decode();
      if (version !== id) return;
      image = img;
      scale = data.scale;
      history = new History({ marks:[], crop:{ x:0,y:0,w:data.width,h:data.height } });
      mine = data.id;
      handed = history.now;
      saved = data.saved;
      retry = !!data.failure;
      error = data.failure ?? "";
      ready = true;
      sync();
    } catch { if (version === id) error = "스크린샷을 불러오지 못했습니다"; }
  }

  onMount(() => {
    // After a gap the same picture may still be here, with work on it.
    const stop = subscribe(e => {
      if (e.type === "shot.changed" && (e.payload as { id: number }).id !== mine) void load();
      else if (e.type === "slide.visibility" && !(e.payload as { visible: boolean }).visible) void leave();
    },
      () => { if (frame === handed) void load(); });
    void load();
    window.addEventListener("keydown",key,true);
    return () => {
      version++;
      clearTimeout(quiet);
      void leave();
      window.removeEventListener("keydown",key,true);
      cancelAnimationFrame(pending);
      void stop.then(fn => fn());
    };
  });

  function sync(next?: Frame) {
    if (next) history.push(next);
    frame = history.now;
    back = !!history.past.length;
    ahead = !!history.future.length;
    selected = -1;
    cursor = null;
    refresh(true);
  }

  function refresh(full = false) {
    dirty ||= full;
    if (!pending && !document.hidden) pending = requestAnimationFrame(render);
  }
  function resize() {
    ratio = window.devicePixelRatio;
    refresh(true);
  }
  $effect(() => { if (width && height) resize(); });

  function render() {
    pending = 0;
    if (!ready || !zoom || document.hidden) return;
    const w = Math.max(1,Math.round(crop.w*zoom*ratio)), h = Math.max(1,Math.round(crop.h*zoom*ratio));
    function context(canvas: HTMLCanvasElement) {
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      const c = canvas.getContext("2d")!;
      c.setTransform(w/crop.w,0,0,h/crop.h,0,0);
      c.clearRect(0,0,crop.w,crop.h);
      return c;
    }
    if (dirty) {
      paint(context(base),image,frame.marks.filter((_,i) => !start || i !== selected),crop);
      dirty = false;
    }
    const c = context(top);
    c.translate(-crop.x,-crop.y);
    top.style.mixBlendMode = draft?.kind === "marker" ? "multiply" : "normal";
    if (draft && tool !== "crop") ink(c,image,draft);
    const mark = draft ?? frame.marks[selected];
    if (mark && (tool === "crop" || tool === "move")) {
      const b = tool === "crop" ? cropBox(mark.points[0]!,mark.points[1]!,crop) : bounds(mark);
      const d = tool === "crop" ? 0 : 4/zoom;
      c.lineWidth = 1/zoom;
      for (const stroke of ["--shell","--focus"]) {
        c.strokeStyle = getComputedStyle(top).getPropertyValue(stroke);
        c.strokeRect(b.x-d,b.y-d,b.w+2*d,b.h+2*d);
        c.setLineDash([5/zoom,5/zoom]);
      }
    }
  }

  function cancel() {
    const full = !!start && selected >= 0;
    if (pointer >= 0 && top.hasPointerCapture(pointer)) top.releasePointerCapture(pointer);
    pointer = selected = -1;
    start = draft = typing = null;
    refresh(full);
  }
  function choose(t: typeof tool) { cancel(); tool = t; }
  function step(redo: boolean) {
    cancel();
    if (redo) history.redo(); else history.undo();
    heard = redo ? "다시 실행했습니다" : "실행 취소했습니다";
    sync();
  }
  function begin(p: Point) {
    start = p;
    if (tool === "move") {
      selected = hit(frame.marks,p,5/zoom);
      draft = frame.marks[selected] ?? null;
      refresh(selected >= 0);
    } else if (tool === "letter") {
      start = null;
      typing = p;
      value = "";
      void tick().then(() => input?.focus());
    } else {
      draft = { kind:tool === "crop" ? "rect" : tool, points:[p,p], color:colors[color]!, size };
      refresh();
    }
  }
  function finishText() {
    if (!typing) return;
    const a = typing;
    typing = null;
    if (!value.trim()) return;
    const c = top.getContext("2d")!;
    c.font = font(size);
    const b = { x:a.x+c.measureText(value).width,y:a.y+size };
    add({ kind:"letter",points:[a,b],text:value,size,color:colors[color]! });
  }
  /** For those who cannot see it. */
  let heard = $state("");
  const things = { pen:"펜",arrow:"화살표",rect:"사각형",marker:"형광펜",letter:"텍스트",grid:"모자이크" };
  function add(mark: Mark) { heard = `${things[mark.kind]} 추가됨, 모두 ${frame.marks.length+1}개`; sync({ crop, marks:[...frame.marks,mark] }); }
  function update(p: Point) {
    if (!start || !draft) return;
    if (tool === "move") draft = move(frame.marks[selected]!,p.x-start.x,p.y-start.y);
    else if (tool === "pen" || tool === "marker") {
      const last = draft.points.at(-1)!;
      if (last.x !== p.x || last.y !== p.y) draft.points.push(p);
    } else draft.points[1] = p;
    refresh();
  }
  function end(p: Point) {
    if (!start) return;
    update(p);
    const a = start, m = draft;
    start = draft = null;
    pointer = -1;
    if (!m) return;
    if (tool === "move") {
      const index = selected;
      if (p.x !== a.x || p.y !== a.y) sync({ crop,marks:frame.marks.map((v,i) => i === index ? m : v) });
      selected = index;
      refresh(true);
    } else if (tool === "crop") { if (Math.min(Math.abs(p.x-a.x),Math.abs(p.y-a.y)) < 8) refresh(true); else sync({ ...frame,crop:cropBox(a,p,crop) }); }
    else add(m);
  }
  function point(e: PointerEvent) {
    const r = top.getBoundingClientRect();
    return { x:crop.x+(e.clientX-r.left)*crop.w/r.width,y:crop.y+(e.clientY-r.top)*crop.h/r.height };
  }
  function down(e: PointerEvent) {
    if (!ready || busy || start || e.button !== 0) return;
    top.focus();
    cursor = null;
    begin(point(e));
    if (start) { pointer = e.pointerId; top.setPointerCapture(pointer); }
  }
  function drag(e: PointerEvent) {
    if (e.pointerId !== pointer) return;
    for (const q of e.getCoalescedEvents?.() ?? []) update(point(q));
    update(point(e));
  }

  const mac = navigator.userAgent.includes("Mac");
  /** Reads what is written in the picture, on this computer. */
  async function letters() {
    if (busy) return;
    busy = true;
    error = "";
    try { said = (await call("shot.text", { id: mine })).text ? "글자를 복사했습니다" : "글자를 찾지 못했습니다"; }
    catch (e) { error = e instanceof Error ? e.message : "글자를 읽지 못했습니다."; }
    finally { busy = false; }
  }
  async function run(action: "done" | "copy" | "save" | "reveal" | "delete") {
    if (start) cancel();
    if (busy || !ready) return;
    const id = version;
    busy = true;
    error = said = "";
    try {
      const drawn = frame !== handed;
      if (action === "delete") {
        await turn.catch(() => {});
        await call("shot.delete", { id: mine });
        handed = frame;
        mine = 0;
        if (id !== version) return;
        return void await call("slide.hide", {});
      }
      if (action === "reveal") {
        await turn.catch(() => {});
        if (id === version) await call("shot.reveal", { id: mine });
        return;
      }
      await hand();
      if (id !== version) return;
      if (!mac && (action === "done" || action === "save")) {
        await call("shot.save", { id: mine });
        if (id !== version) return;
        saved = true;
        retry = false;
      }
      if (action === "done") return void await call("slide.hide",{});
      if (action === "copy" && (!drawn || !copied)) await call("shot.copy",{ id:mine });
      if (id !== version) return;
      said = action === "save" ? "저장했습니다" : "복사했습니다";
      clearTimeout(quiet);
      quiet = setTimeout(() => said = "",1600);
    } catch (e) {
      if (id === version && !mac && (action === "done" || action === "save" || frame !== handed)) retry = true;
      if (id === version) error = e instanceof CommandError || e instanceof Error ? e.message : "스크린샷 처리를 마치지 못했습니다. 다시 시도하세요.";
    }
    finally { if (id === version) busy = false; }
  }

  function key(e: KeyboardEvent) {
    if (e.isComposing) { e.stopPropagation(); return; }
    const k = e.key.toLowerCase();
    if (typing) {
      e.stopPropagation();
      if (k === "enter" || k === "escape") {
        e.preventDefault();
        if (k === "enter") finishText(); else cancel();
        top.focus();
      }
      return;
    }
    if (busy || e.altKey) return;
    if (k === "escape") {
      if (start || selected >= 0) cancel(); else void run("done");
    } else if (!ready) return;
    else if (e.metaKey || e.ctrlKey) {
      if (k === "z") step(e.shiftKey);
      else if (k === "c" || k === "s") void run(k === "c" ? "copy" : "save");
      else return;
    } else if (k === "enter" && !(e.target instanceof HTMLButtonElement)) void run("done");
    else if (k === "delete" || k === "backspace") {
      if (selected >= 0 && !start) sync({ crop, marks:frame.marks.filter((_,i) => i !== selected) });
    } else if (k.length === 1 && keys.includes(k)) choose(tools[keys.indexOf(k)]!);
    else if (/^[1-5]$/.test(k)) color = Number(k)-1;
    else if (k === "[" || k === "]") weight = Math.max(0,Math.min(2,weight+(k === "[" ? -1 : 1)));
    else if (e.target === top && pointer < 0 && (k === " " || k.startsWith("arrow"))) {
      const p = cursor ?? { x:crop.x+crop.w/2,y:crop.y+crop.h/2 };
      const d = e.shiftKey ? 10 : 1;
      cursor = { x:Math.max(crop.x,Math.min(crop.x+crop.w,p.x+d*(Number(k==="arrowright")-Number(k==="arrowleft")))),
        y:Math.max(crop.y,Math.min(crop.y+crop.h,p.y+d*(Number(k==="arrowdown")-Number(k==="arrowup")))) };
      if (k === " ") { if (!e.repeat) { if (start) end(cursor); else begin(cursor); } }
      else update(cursor);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<svelte:window onresize={resize} />
<svelte:document onvisibilitychange={() => { if (document.hidden) { void hand().catch(() => {}); cancelAnimationFrame(pending); pending = 0; } else resize(); }} />
<Ground hue="sky" root={["top"]} />
<div class="shot">
  <div class="seg" role="toolbar" aria-label="그리기 도구" inert={busy || !ready}>
    {#each tools as t,i}
      <button aria-label={names[i]!.split(" (")[0]} aria-keyshortcuts={keys[i]!.toUpperCase()} title={names[i]} aria-pressed={tool === t} onclick={() => choose(t)}><Pix name={t} size={15}/></button>
    {/each}
    <i></i>
    {#each colors as c,i}
      <button aria-label={labels[i]} title={labels[i]} aria-pressed={color === i} onclick={() => color = i}><span style:background={c}></span></button>
    {/each}
    <i></i>
    {#each sizes as s,i}
      <button aria-label={weights[i]} title={weights[i]} aria-pressed={weight === i} onclick={() => weight = i}><span style:width={s+3+"px"}></span></button>
    {/each}
    <i></i>
    <button aria-label="실행 취소" title="실행 취소" disabled={!back} onclick={() => step(false)}><Pix name="undo" size={15}/></button>
    <button aria-label="다시 실행" title="다시 실행" disabled={!ahead} onclick={() => step(true)}><Pix name="redo" size={15}/></button>
    <!-- On the Mac this is on the card that comes first. -->
    {#if !mac}<button aria-label="글자 복사" title="그림에 있는 글자 복사" onclick={letters}><Pix name="copy" size={15}/></button>{/if}
  </div>
  <div class="actions" inert={busy || !ready}>
    {#if !mac}
      {#if saved}
        <button class="btn" onclick={() => run("reveal")}>폴더에서 보기</button>
        <button class="btn" title="휴지통으로 이동" onclick={() => run("delete")}>삭제</button>
      {/if}
      {#if !saved || retry}<button class="btn" title="저장 (Ctrl+S)" onclick={() => run("save")}>{retry ? "다시 저장" : "저장"}</button>{/if}
    {/if}
    <button class="btn strong" title={mac ? "완료" : "저장하고 닫기"} onclick={() => run("done")}>완료</button>
  </div>
  <div class="stage" bind:clientWidth={width} bind:clientHeight={height}>
    <div class="paper" role="application" aria-label="스크린샷 편집" style:width={crop.w*zoom+"px"} style:height={crop.h*zoom+"px"} style:visibility={ready ? "visible" : "hidden"}>
      <canvas bind:this={base}></canvas>
      <canvas bind:this={top} tabindex="0" aria-label="스크린샷에 그리기" aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Space"
        onpointercancel={e => { if (pointer === e.pointerId) cancel(); }}
        style:cursor={tool === "move" ? "move" : tool === "letter" ? "text" : "crosshair"}
        onmousedown={e => { if (typing) e.preventDefault(); }}
        onpointerdown={down} onpointermove={drag} onpointerup={e => { if (pointer === e.pointerId) end(point(e)); }}
        onlostpointercapture={e => { if (pointer === e.pointerId) cancel(); }}></canvas>
      {#if cursor}<b style:left={(cursor.x-crop.x)*zoom+"px"} style:top={(cursor.y-crop.y)*zoom+"px"}></b>{/if}
      {#if typing}
        <input bind:this={input} bind:value aria-label="텍스트" onblur={finishText} style:left={(typing.x-crop.x)*zoom+"px"} style:top={(typing.y-crop.y)*zoom+"px"}
          style:width={(crop.x+crop.w-typing.x)*zoom+"px"} style:font={font(size*zoom)} style:color={colors[color]}/>
      {/if}
    </div>
  </div>
  <div class="said" role="status">{#if error}{error}{:else if said === "저장했습니다" && saved}<button class="btn" title="폴더에서 보기" onclick={() => run("reveal")}>저장했습니다</button>{:else}{said}{/if}</div>
  <p class="spoken" role="status">{heard}</p>
</div>

<style>
  .shot { position:relative; height:100%; display:flex; flex-direction:column; gap:12px; padding:12px; }
  :global(:root[data-sheet="top"]) .shot { padding:30px var(--end) 12px; }
  .seg { display:flex; align-items:center; background:color-mix(in srgb,var(--text),transparent 87%); padding:4px; }
  .seg button { display:grid; place-items:center; flex:1; min-width:0; max-width:36px; padding:0; }
  .seg button[aria-pressed=true], .seg .strong { background:var(--selected); color:var(--on-selected); }
  .actions { display:flex; flex-wrap:wrap; align-items:center; gap:6px; flex:none; }
  .actions button { white-space:nowrap; }
  .actions .strong { margin-left:auto; }
  button:disabled { opacity:.4; }
  :focus-visible { outline:2px solid var(--focus); outline-offset:2px; }
  span { width:13px; aspect-ratio:1; border-radius:50%; background:currentColor; box-shadow:0 0 0 1px color-mix(in srgb,currentColor,transparent 55%); }
  i { height:16px; width:1px; background:var(--line); margin:0 3px; }
  .stage { flex:1; min-height:0; display:grid; place-items:center; }
  .paper { position:relative; isolation:isolate; }
  canvas { position:absolute; inset:0; width:100%; height:100%; touch-action:none; }
  input { position:absolute; background:transparent; border:0; padding:0; }
  b { position:absolute; width:9px; height:9px; border:2px solid var(--focus); outline:1px solid var(--shell); border-radius:50%; transform:translate(-50%,-50%); pointer-events:none; }
  .said { position:absolute; left:50%; bottom:28px; transform:translateX(-50%); padding:9px 16px; border-radius:18px; background:var(--selected); color:var(--on-selected); }
  .said:empty { opacity:0; pointer-events:none; }
</style>
