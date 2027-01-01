<script lang="ts">
  /** How much the coding assistants have used, at an edge of the screen on Windows: a dot that swells into a column of rings
      under the pointer, an arm with the figures of the ring that is pointed at, and a sheet with the whole account. One shape,
      with the measures, springs and words of `meter.rs` on the Mac. */
  import { onMount } from "svelte";
  import { call, subscribe, type MeterPlan, type MeterTell, type MeterView } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import { css, Form, springs, type Spring } from "./look/drop";
  import { DropLight, lit, type Aim } from "./look/lamp";
  import { body, center, column, covers, DEPTH, dotBody, list, REACH, ringsBody, SHEET, shape, sheetBody, SIZE } from "./look/meter";
  import { follow } from "./look/paint";
  import { usageRows } from "./lib/usageRows";
  import Pix from "./look/Pix.svelte";

  const LIVELY: Spring = [300, 25], CALM: Spring = [210, 28], WIDE: Spring = [230, 26];
  /** How long the pointer may be away before everything goes back, and how old open figures may get. */
  const AWAY = 250, OLD = 60_000;
  const usage = () => call("spend.probe", { codex: "claudeusage" }).catch(() => feedback = "사용량 페이지를 열지 못했습니다.");
  let feedback = $state("");
  $effect(()=>{
    if(!feedback)return;
    const clear=setTimeout(()=>feedback="",5000);
    return ()=> clearTimeout(clear);
  });
  async function probe() {
    feedback = "사용량을 확인하고 있습니다.";
    feedback = await call("spend.probe", {}).catch(() => "사용량을 확인하지 못했습니다.");
  }
  let v = $state.raw<MeterView | null>(null);
  let open = $state<"dot" | "rings" | "sheet">("dot"), at = $state<number | null>(null), pinned = $state(false), detail = $state(false);
  let hand = $state<{ x: number; y: number } | null>(null);
  let form: Form | null = null, frame = 0, last = 0, leave = 0, asked = 0, calm = false, press: { x: number; y: number } | null = null;
  let stage: HTMLElement, light: DropLight | null = null, now = $state.raw(dotBody(260));
  const place = $derived(v?.place ?? null), left = $derived(place?.side === "left"), dot = $derived(place?.dot ?? 260);
  const rings = $derived(v?.rings ?? []), sheet = $derived(v?.sheet ?? null);
  const gear = $derived(open === "sheet" ? sheetBody().to + 28 : column(rings.length, dot)[1] + 30);
  const seconds = () => performance.now() / 1000;
  /** Where something so far away from the edge stands, for a piece of that width. */
  const x = (away: number, wide: number) => (left ? away : SIZE[0] - away - wide);
  const rgb = (c: readonly number[]) => `rgb(${c.map((n) => Math.round(n * 255)).join(" ")})`;

  type Refill = { assistant: "Codex" | "Claude"; reset: string[] };
  let toast = $state<Refill | null>(null);
  let expire = 0;
  const top = $derived(Math.max(4, Math.min(SIZE[1] - 68, dot - 32)));
  function bubble(next: Refill | null) {
    clearTimeout(expire);
    toast = next;
    if (next) expire = window.setTimeout(() => bubble(null), 4000);
    if (stage && place) {
      draw();
      cover(now);
    }
  }
  function announce(value: MeterView | Refill) {
    if ("reset" in value) {
      if (place && open === "dot" && !hand && !document.hidden) bubble(value);
    } else {
      if (!value.place && toast) bubble(null);
      take(value);
    }
  }

  function draw() {
    const t = seconds();
    if (!form) return;
    now = body(form.now(t)[0]);
    const going = form.moving(t);
    stage.style.clipPath = toast ? `inset(${top}px ${left ? 24 : 0}px ${SIZE[1] - top - 64}px ${left ? 0 : 24}px round 16px)` : hand ? `circle(19px at ${hand.x}px ${hand.y}px)` : now.depth < 0.3 ? "inset(50%)" : css([shape(now, left)]).replace(/"\)$/, `${open === "dot" ? "" : disc()}")`);
    light?.step(Math.min(0.05, Math.max(0.001, t - last)));
    last = t;
    if(!hand)cover(now);
    frame = going ? requestAnimationFrame(draw) : 0;
    if(!going && !pinned && open!=="dot" && !stage.matches(":focus-within"))gone();
  }
  /** The wheel below the shape, as a piece of the same cut. */
  const disc = () => { const cx = x(DEPTH / 2, 0), r = 18; return `M${cx - r} ${gear}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0Z`; };
  function bend(to: ReturnType<typeof dotBody>, s: Spring) {
    const goal = list(to), from = form ? [...form.now(seconds())[0]] : list({ ...to, depth: 0 });
    // An arm that is out of sight first goes, unseen, to where it will come out.
    if ((from[5] ?? 0) < 0.5 && to.reach > 0) { [from[3], from[4]] = [to.at, to.thick * 0.45]; form = new Form(from); }
    form ??= new Form(from);
    const [top,bottom,depth]=springs("dock",open!=="dot");
    form.go(goal, place?.reduce ? null : [top!,bottom!,depth!,s,s,s], seconds());
    cancelAnimationFrame(frame);
    draw();
  }
  function shine(b: ReturnType<typeof dotBody>) {
    const mid = (b.from + b.to) / 2, aim = (along: number, away: number, rest: number, along2: number, away2: number): Aim => ({ x: x(away, 0), y: along, rx: away2, ry: along2, rest });
    const to = open === "dot" ? aim(mid, -60, 0, 120, 90) : open === "sheet" ? aim(b.from + 70, b.depth * 0.62, 0.46, 250, 230) : at !== null ? aim(b.at, b.depth + b.reach * 0.55, 0.5, 78, 150) : aim(mid, b.depth * 0.8, 0.5, 130, 74);
    if (!lit()) { light?.canvas.remove(); light = null; return; }
    if (!light) { light = new DropLight(SIZE[0], SIZE[1], "violet", aim(mid, -60, 0, 120, 90), [left ? "left" : "right"]); stage.prepend(light.canvas); }
    light.aim(to);
  }
  /** What of the window takes the pointer: the shape with a little around it, and the wheel below. */
  let previous="";
  let pending=false;
  let latest:number[][]=[];
  async function regions(){
    pending=true;
    try{
      do{
        const boxes=latest;
        previous=JSON.stringify([boxes,pinned]);
        await call("meter.covers",{boxes:boxes as [number,number,number,number][], ...(/Windows/.test(navigator.userAgent) ? { pinned } : {})});
      }while(previous!==JSON.stringify([latest,pinned]));
    }catch{previous=""}finally{pending=false}
  }
  function cover(b: ReturnType<typeof dotBody>) {
    const boxes: [number, number, number, number][] = [];
    if (toast) boxes.push([x(0, 276), top, 276, 64]);
    else if (open !== "dot") {
      const deep = Math.ceil(b.depth);
      // The hollows reach further along the edge than the form itself.
      boxes.push([x(0,deep),b.from,deep,b.to-b.from]);
      if(deep>=DEPTH-1)boxes.push([x(DEPTH/2-18,36),gear-18,36,36]);
      if (b.reach > 0) { const long = b.depth + b.reach; boxes.push([x(0, long), b.at - b.thick / 2, long, b.thick]); }
    }
    latest=boxes;
    if(!pending && JSON.stringify([boxes,pinned])!==previous)void regions();
  }
  function go(to: typeof open, i: number | null = null, pin = false) {
    if (toast) bubble(null);
    const was = open;
    epoch++;clearTimeout(leave);leave=0;
    [open, at, pinned] = [to, i, pin];
    if (to !== "sheet") detail = false;
    const b = to === "dot" ? dotBody(dot) : to === "sheet" ? sheetBody() : ringsBody(rings.length, i, now.at, dot);
    bend(b, to === "sheet" ? WIDE : to === "dot" || (was === "rings" && i === null) ? CALM : LIVELY);
    shine(b);
    if(!frame)cover(now);
  }
  const ask = () => { asked = performance.now(); tell({ what: "opened" }); };
  const tell = (e: MeterTell) => void call("meter.tell", e).catch(() => {});
  function look(e: PointerEvent) {
    if (hand || !place || toast) return;
    epoch++; clearTimeout(leave); leave=0;
    if (press && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 5) {
      const onButton = (e.target as Element).closest("button");
      if (open !== "sheet" || !onButton) { grab(e.clientX, e.clientY); return; }
    }
    const away = left ? e.clientX : SIZE[0] - e.clientX, along = e.clientY;
    if (open === "dot") {
      if (away <= 12 && !calm && covers(dotBody(dot), along, away, 14)) { go("rings", null, pinned); ask(); }
      return;
    }
    if (performance.now() - asked > OLD) ask();
    if (open !== "rings" || pinned) return;
    if(!covers(now,along,away,2) && Math.abs(along-gear)>20){gone();return}
    // The arm belongs to its ring, so pointing at the arm changes nothing.
    if (away >= DEPTH) return;
    const near = Math.abs(along - gear) < 26, i = Math.floor((along - column(rings.length, dot)[0] - 6) / 82);
    const next = near ? null : i >= 0 && i < rings.length ? i : at;
    if (next !== at) go("rings", next);
  }
  let epoch=0;
  function gone() {
    if(stage?.matches(":focus-visible"))return;
    if(!place || !stage)return;
    if(hand || pinned || leave)return;
    calm = false;
    if (open === "dot") return;
    const due=++epoch;
    leave = window.setTimeout(() => void call("meter.under", {}).catch(() => false).then((under) => {
      if (!leave || due!==epoch) return;
      leave = 0;
      if (hand || pinned || open === "dot" || stage.querySelector(":focus-visible")) return;
      if (under) gone();
      else go("dot");
    }), AWAY);
  }
  function grab(px: number, py: number) {
    press = null;
    [open, at, pinned, detail] = ["dot", null, false, false];
    hand = { x: px, y: py };
    light?.canvas.remove(); light = null;
    form = new Form(list({ ...dotBody(dot), depth: 0 }));
    draw();
    void call("meter.grab", { x: px, y: py }).catch(() => (hand = null));
  }
  function take(next: MeterView) {
    if (next.turn < (v?.turn ?? -1)) return;
    const before = v;
    v = next;
    if (!next.place) { [open, at, pinned] = ["dot", null, false]; form = null; if (stage) stage.style.clipPath = "inset(50%)"; return; }
    const moved = !before?.place || before.place.side !== next.place.side || before.place.dot !== next.place.dot || before.place.scale !== next.place.scale;
    if (hand || moved) {
      // Just let go: it opens only after the pointer has been away.
      calm = !!hand;
      hand = null;
      light?.canvas.remove(); light = null;
      [open, at, pinned] = ["dot", null, false];
      form = new Form(list(before?.place ? dotBody(next.place.dot) : { ...dotBody(next.place.dot), depth: 0 }));
      go("dot");
      cover(dotBody(next.place.dot));
    } else if (open === "rings") {
      const i = at !== null && at < next.rings.length ? at : null;
      if (next.rings.length !== before?.rings.length || i !== at) { go("rings", i, pinned && i !== null); }
    }
  }
  onMount(() => {
    const paint = follow(["motion", "contrast", "palette", "theme"]);
    const load = () => void call("meter.now", {}).then(take, () => {});
    const end = subscribe(({ type, payload }) => {
      if (type === "spend.login") feedback = "????? ????? ??? ?? ???.";
      else if (type === "meter.fold" && pinned) go("dot", null, true);
      else if (type === "meter.changed") announce(payload as MeterView | Refill);
    }, load);
    void end.then(load);
    return () => { clearTimeout(expire); paint(); cancelAnimationFrame(frame); clearTimeout(leave); void end.then((f) => f()); };
  });
  const arm = $derived(at === null ? null : (rings[at] ?? null));
  const PERIODS = ["오늘", "7일", "30일"], SHOWS = ["한도", "금액", "토큰"], EDGES = ["왼쪽", "오른쪽"];
</script>

{#snippet sparkle(size: number)}<svg class="sparkle" viewBox="0 0 14 14" width={size} height={size} aria-hidden="true"><path d="M7 0C7.5 4.5 9.5 6.5 14 7 9.5 7.5 7.5 9.5 7 14 6.5 9.5 4.5 7.5 0 7 4.5 6.5 6.5 4.5 7 0Z" /></svg>{/snippet}
{#snippet arc(share: number, r: number, thick: number, color: string, soft: number)}
  <circle cx="28" cy="28" {r} stroke="#fff" stroke-opacity={thick > 2 ? 0.17 : 0.12} stroke-width={thick} />
  {#if share > 0}<circle class="arc" cx="28" cy="28" {r} stroke={color} stroke-opacity={soft} stroke-width={thick} pathLength="1" stroke-dasharray={`${Math.min(1, share)} 1`} transform="rotate(-90 28 28)" />{/if}
{/snippet}
{#snippet choice(title: string, names: readonly string[], chosen: number, pick: (i: number) => void)}
  <div class="choice"><span>{title}</span><div role="radiogroup" aria-label={title}>{#each names as n, i (n)}<button type="button" role="radio" aria-checked={i === chosen} onclick={() => pick(i)}>{n}</button>{/each}</div></div>
{/snippet}
{#snippet missing(name: string)}
  <div class="missing" ><span>{name}</span><small>아직 사용량을 받지 못했습니다.</small><button type="button" class="way" onclick={usage}>사용량 보기</button></div>
{/snippet}
{#snippet plan(p: MeterPlan)}
  <section aria-label={p.name}>
    <header><b>{p.name}</b>{#if p.probe}<button type="button" class="refresh" disabled={feedback.includes("확인하고 있습니다")} onclick={probe}>사용량 확인</button>{:else if p.bars.length}<small>{p.note}</small>{/if}</header>
    {#each usageRows(p.name === "Claude", p.bars) as row (row.name)}
      {const b = $derived(row.value)}
      {#if b}
        <div class="bar"><span>{b.name}</span><strong>{b.value}</strong><small>{b.reset}</small><i><b style:width={`${Math.min(1, b.share) * 100}%`} style:background={rgb(p.color)}></b></i></div>
      {:else}
        {@render missing(row.name)}
      {/if}
    {:else}<p role="status">{p.probe && feedback ? feedback : p.note}</p>{/each}
  </section>
{/snippet}

<svelte:window onpointerup={() => (press = null)} />
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={["stage", { left }]} bind:this={stage} onpointerenter={look} onpointermove={look} onpointerleave={gone} onpointerdown={(e) => { if (e.button === 0) press = { x: e.clientX, y: e.clientY }; }}>
  {#if hand}<span class="drop" style:left={`${hand.x}px`} style:top={`${hand.y}px`}>{@render sparkle(14)}</span>
  {:else if place && toast}
    <span class="nub on" style:left={`${x(2.75, 3.5)}px`} style:top={`${dot - 1.75}px`}></span>
    <button type="button" aria-live="polite" onpointerdown={(e) => e.stopPropagation()} class={["refill", { warm: toast.assistant === "Claude" }]} style:left={x(15, 255) + "px"} style:top={top + "px"} style:--tip={Math.max(2, Math.min(44, dot - top - 9)) + "px"} onclick={() => { go("sheet"); ask(); }}>
      <b>{toast.assistant}를 다시 사용할 수 있습니다.</b>
      <small>{toast.reset.join(" 및 ")} 사용량이 초기화되었습니다.</small>
    </button>
  {:else if place}
    <span class={["nub", { on: open === "dot" }]} style:left={`${x(2.75, 3.5)}px`} style:top={`${dot - 1.75}px`}></span>
    {#if open === "rings"}
      {#each rings as r, i (r.name)}
        <button type="button" class="ring" aria-label={`${r.name} ${r.label}`} aria-pressed={pinned && at === i} style:left={`${x(1, 56)}px`} style:top={`${center(rings.length, i, dot) - 28}px`} style:--wait={`${35 + 22 * Math.abs(i - (rings.length - 1) / 2)}ms`} onfocus={() => { if (!pinned && at !== i) go("rings", i); }} onclick={() => go("rings", i, !(pinned && at === i))}>
          <svg viewBox="0 0 56 56" aria-hidden="true">{@render arc(r.share, 16.5, 3, rgb(r.color), 1)}{#if r.second}{@render arc(r.second[0], 21.5, 1.5, rgb(r.color), 0.62)}{/if}</svg>
          <span class="mark">{#if r.app}<AppIcon id={r.app} name={r.name} size={25} />{:else}{@render sparkle(13)}{/if}</span>
          <b>{r.label}</b>{#if r.second}<small>{r.second[1]}</small>{/if}
        </button>
      {/each}
      {#if arm}{const b = $derived(ringsBody(rings.length, at, 0, dot))}
        {#key at}<div class="arm" role="status" style:left={`${x(DEPTH, REACH)}px`} style:top={`${b.at - b.thick / 2}px`}>
          <b>{arm.name}</b><span class={["pin", { on: pinned }]} aria-hidden="true"><Pix name="pin" size={11} /></span>
          {#if "figures" in arm.says}<div class="figures">{#each arm.says.figures as [value, caption] (caption)}<span><strong>{value}</strong><small>{caption}</small></span>{/each}</div>
          {:else if arm.says.plan.name === "Claude" || arm.says.plan.bars.length}
            {const plan = $derived(arm.says.plan)}
            {#if plan.probe}<button type="button" class="refresh" onclick={probe}>사용량 확인</button>{:else}<em>{plan.note}</em>{/if}
            {#each usageRows(plan.name === "Claude", plan.bars) as row (row.name)}
            {const p = $derived(row.value)}
            {#if p}
              <div class="line"><small>{p.name}</small><strong>{p.value}</strong><small>{p.reset}</small></div>
            {:else}
              {@render missing(row.name)}
            {/if}
          {/each}
          {:else if arm.says.plan.probe}

            <button type="button" class="way" onclick={probe}>사용량 보기</button>
            <small role="status">{feedback || "사용량을 확인하면 한도가 조금 줄어듭니다."}</small>
          {:else}<p role="status">{feedback || arm.says.plan.note}</p>{/if}
        </div>{/key}{/if}
    {:else if open === "sheet" && sheet}{const b = sheetBody()}
      <div class="sheet" role="group" aria-label="AI 사용량" style:left={`${x(0, SHEET[0])}px`} style:top={`${b.from}px`}>
        <h1>{detail ? "토큰과 요금" : "AI 사용량"}</h1>
        {#if detail}
          <button type="button" class="way short" onclick={() => (detail = false)}>한도</button>
          <div class="when">{@render choice("기간", PERIODS, sheet.period, (i) => tell({ what: "period", value: i }))}</div>
          <table><thead><tr><th scope="col">모델</th><th scope="col">토큰</th><th scope="col">API 요금</th></tr></thead><tbody>{#each sheet.rows as [name, tokens, cost] (name)}<tr><th scope="row">{name}</th><td>{tokens}</td><td>{cost}</td></tr>{/each}</tbody><tfoot><tr><th scope="row">합계</th><td>{sheet.total[0]}</td><td>{sheet.total[1]}</td></tr></tfoot></table>
          <div class="budget"><span>하루 예산</span><button type="button" aria-label="예산 낮추기" onclick={() => tell({ what: "budget", value: -1 })}>−</button><b>{sheet.budget}</b><button type="button" aria-label="예산 높이기" onclick={() => tell({ what: "budget", value: 1 })}>+</button></div>
          <small class="note" role="status">{feedback || sheet.note}</small>
        {:else}
          <div class="plans">{#each sheet.plans.slice(0, 2) as p (p.name)}{@render plan(p)}{/each}</div>
          <div class="low">{@render choice("표시할 값", SHOWS, sheet.show, (i) => tell({ what: "show", value: i }))}{@render choice("위치", EDGES, left ? 0 : 1, (i) => tell({ what: "moved", value: i ? "right" : "left" }))}<button type="button" class="way" onclick={() => (detail = true)}>자세히</button></div>
        {/if}
      </div>
    {/if}
    {#if open !== "dot"}<button type="button" class="gear" aria-label={open === "sheet" ? "링으로" : "AI 사용량 설정"} style:left={`${x(DEPTH / 2 - 18, 36)}px`} style:top={`${gear - 18}px`} onclick={() => (open === "sheet" ? go("rings") : go("sheet"))}><Pix name="settings" size={13} /></button>{/if}
  {/if}
</div>

<style>
  .stage:has(.refill) { background: transparent; }
  .stage:has(.refill) :global(canvas) { visibility: hidden; }
  .refill { box-sizing: border-box; cursor: pointer; position: absolute; display: grid; align-content: center; text-align: left; gap: 4px; height: 64px; width: 255px; padding: 0 16px; border-radius: 18px; color: white; background: #5940a6; font: 14px var(--ui-font); }
  .refill.warm { background: #a34331; }
  .refill::after { content: ""; position: absolute; right: -14px; top: var(--tip); border-block: 9px solid transparent; border-left: 16px solid #5940a6; }
  .warm::after { border-left-color: #a34331; }
  .left .refill::after { right: auto; left: -14px; transform: scaleX(-1); }
  .refill small { font-size: 12px; opacity: .9; }
  .stage { position: fixed; inset: 0; overflow: hidden; clip-path: inset(50%); background: #000; color: #fff; }
  .stage :global(.glow) { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; }
  button { padding: 0; border: 0; background: none; color: inherit; font: inherit; }
  .nub { position: absolute; width: 3.5px; height: 3.5px; border-radius: 50%; background: #ffffffe6; opacity: 0; transition: opacity 80ms; } .nub.on { opacity: 1; transition: opacity 160ms 120ms; }
  .drop { position: absolute; display: grid; place-items: center; width: 38px; height: 38px; translate: -50% -50%; border-radius: 50%; }
  .ring :is(b,small) { animation: words 145ms ease-out 225ms backwards; }
  .ring { position: absolute; display: grid; justify-items: center; width: 56px; height: 78px; animation: arrive 220ms cubic-bezier(0.2, 0.9, 0.25, 1) var(--wait) backwards; }
  .sparkle { display: block; fill: #fff; }
  .ring > svg { width: 56px; height: 56px; fill: none; stroke-linecap: round; } .arc { animation: fill 600ms cubic-bezier(0.2, 0.78, 0.2, 1) calc(var(--wait) + 50ms) backwards; }
  .mark { position: absolute; top: 28px; left: 28px; translate: -50% -50%; } .ring b { position: absolute; top: 51px; font-size: 11.5px; font-weight: 500; line-height: 15px; } .ring small { position: absolute; top: 65px; font-size: 9.5px; line-height: 13px; opacity: 0.6; white-space: nowrap; }
  .arm { position: absolute; width: 218px; height: 94px; padding: 12px 14px 0 18px; animation: words 200ms ease-out 170ms backwards; } .arm > b { display: block; max-width: 172px; overflow: hidden; font-size: 13px; font-weight: 500; line-height: 17px; text-overflow: ellipsis; white-space: nowrap; }
  .pin { position: absolute; top: 15px; right: 12px; opacity: 0.45; } .pin.on { opacity: 1; } em { position: absolute; top: 14px; right: 32px; font-size: 10px; font-style: normal; opacity: 0.5; }
  .arm p { margin: 5px 0 0; font-size: 11px; line-height: 1.4; opacity: 0.7; white-space: pre-line; } .line { display: grid; grid-template-columns: 30px 44px 1fr; align-items: baseline; height: 24px; margin-top: 0; } .line:first-of-type { margin-top: 7px; } .line small { font-size: 10px; opacity: 0.6; white-space: nowrap; } .line small:first-child { font-size: 11px; } .line strong { font-size: 15px; font-weight: 500; }
  .figures { display: grid; grid-template-columns: 96px 1fr; margin-top: 5px; } .figures span { display: grid; } .figures strong { font-size: 18px; font-weight: 400; line-height: 23px; } .figures small { font-size: 10.5px; opacity: 0.6; }
  .gear { position: absolute; display: grid; place-items: center; width: 36px; height: 36px; border-radius: 50%; }
  .sheet { position: absolute; width: 272px; height: 408px; padding: 18px; animation: words 220ms ease-out 200ms backwards; } h1 { margin: 0; font-size: 15px; font-weight: 700; line-height: 20px; }
  .plans { position: absolute; inset: 52px 18px auto; } section { height: 108px; } header { display: flex; justify-content: space-between; align-items: baseline; line-height: 17px; } header b { font-size: 13px; } header small { font-size: 10.5px; opacity: 0.5; } section p { margin: 5px 0 0; font-size: 11px; line-height: 1.4; opacity: 0.65; white-space: pre-line; }
  .bar { display: grid; grid-template-columns: 34px 1fr auto; align-items: baseline; height: 35px; padding-top: 7px; font-size: 12px; line-height: 16px; } .bar span { opacity: 0.7; } .bar strong { font-size: 13px; } .bar small { font-size: 10.5px; opacity: 0.6; } .bar i { grid-column: 1 / -1; height: 4px; border-radius: 2px; background: #ffffff26; } .bar i b { display: block; min-width: 4px; height: 100%; border-radius: 2px; }
  .low { position: absolute; inset: 278px 18px auto; display: grid; gap: 8px; } .when { position: absolute; inset: 58px 18px auto; }
  .choice { display: grid; grid-template-columns: 80px 1fr; align-items: center; font-size: 12px; font-weight: 500; } .choice div { display: flex; height: 28px; padding: 2px; border-radius: 14px; background: #ffffff17; } .choice button { flex: 1; border-radius: 12px; opacity: 0.6; } .choice button[aria-checked="true"] { background: #ffffff33; opacity: 1; }
  .refresh { font-size: 11px; background: transparent; text-decoration: underline; }
  .missing { display: flex; align-items: center; justify-content: space-between; height: 32px; font-size: 11px; }
  .missing small { font-size: 10px; }
  .missing .way { height: 22px; font-size: 11px; padding: 0 5px; }
  .arm .missing { height: 24px; }
  .way { height: 28px; border-radius: 14px; background: #ffffff1f; font-size: 12px; font-weight: 500; } .short { position: absolute; top: 16px; right: 18px; width: 60px; }
  table { position: absolute; inset: 104px 18px auto; width: 236px; border-collapse: collapse; font-size: 12px; } th { font-weight: 500; text-align: left; } td, thead th:not(:first-child) { text-align: right; } tr { height: 22px; } thead th { font-size: 10.5px; font-weight: 400; opacity: 0.5; } tfoot tr { height: 30px; } tfoot :is(th, td) { border-top: 1px solid #ffffff24; font-weight: 700; } tbody th { max-width: 118px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .budget { position: absolute; inset: 330px 18px auto; display: grid; grid-template-columns: 1fr 28px 64px 28px; align-items: center; height: 28px; font-size: 12px; font-weight: 500; text-align: center; } .budget span { text-align: left; } .budget button { height: 28px; border-radius: 14px; background: #ffffff24; font-size: 16px; } .note { position: absolute; left: 18px; top: 377px; font-size: 10px; opacity: 0.5; }
  @keyframes arrive { from { opacity: 0; scale: 0.91; } } @keyframes words { from { opacity: 0; } } @keyframes fill { from { stroke-dasharray: 0 1; } }
  :global(:root[data-motion="reduced"]) .stage * { animation: none; }
</style>
