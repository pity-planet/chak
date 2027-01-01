<script lang="ts">
  /** The other computers of the user: connecting one, what is shared with it, and files on their way. */
  import Board from "./Board.svelte";
  import { onMount } from "svelte";
  import { call, canDrive, subscribe, type ShareState, type Transfer } from "../lib/api";
  import { josa } from "../lib/josa";
  import { folderName } from "../lib/places";
  import State from "../lib/State.svelte";
  import Switch from "../lib/Switch.svelte";
  import Twice from "../lib/Twice.svelte";
  import { light } from "../look/light.svelte";
  import Pix from "../look/Pix.svelte";
  import { bytes } from "../shelf/tiles";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  let s = $state.raw<ShareState | null>(null);
  /** The device the files are held over. */
  let over = $state<string | null>(null);
  let open = $state<string | null>(null);
  let portrait=$state(false);
  let clipboard=$state(false);
  const connectPad=(on:boolean)=>act(async()=>{s=await call("share.tablet",{on,clipboard,portrait})});
  const now = $derived(s?.now ?? null);
  /** The Mac has no part in this yet. */
  const windows = navigator.userAgent.includes("Windows");
  const hands = windows || navigator.userAgent.includes("Mac");
  const under = (p: { x: number; y: number }) => document.elementFromPoint(p.x, p.y)?.closest<HTMLElement>("[data-peer]")?.dataset["peer"] ?? null;
  const send = (id: string, what: "pick" | "pick_folder" | "dropped" | "clipboard") => act(async () => { const r = await call("share.send", { id, what }); return what === "clipboard" && r.sent ? "복사한 내용을 보냈습니다" : ""; });
  onMount(() => {
    const load = () => void act(async () => { s = await call("share.status", {}); });
    load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "share.changed") s = payload as ShareState;
      else if (type === "share.drag") {
        const p = payload as { state: "over" | "drop" | "leave"; x: number; y: number };
        const at = p.state === "leave" ? null : under(p), there = s?.peers.find((x) => x.id === at && x.linked);
        over = p.state === "over" ? (there?.id ?? null) : null;
        if (p.state === "drop" && there) void send(there.id, "dropped");
      }
    }, load);
    // Nobody can be found by its name any longer than somebody looks at this.
    return () => { void stop.then((f) => f()); void call("share.look", { on: false }).catch(() => {}); };
  });
  const look = (on: boolean) => act(async () => { s = await call("share.look", { on }); });
  const answer = (yes: boolean) => act(async () => { await call("share.answer", { code: now?.pairing?.code ?? "", yes }); });
  const told = (t: Transfer) => {
    const what = t.count > 1 ? `${t.name} 외 ${t.count - 1}개` : t.name, whom = t.way === "in" ? `${t.peerName}에서` : `${t.peerName}에`;
    if (t.state === "moving") return [what, `${whom} ${t.way === "in" ? "받는 중" : "보내는 중"} · ${bytes(t.done)} / ${bytes(t.bytes)}`];
    if (t.state === "waiting") return [what, `${whom} ${t.way === "in" ? "받을 준비 중" : "연결 중"}`];
    return [what, `${whom} ${{ done: t.way === "in" ? "받음" : "보냄", failed: t.message ?? "실패", stopped: "그만둠" }[t.state]} · ${bytes(t.bytes)}`];
  };
  const inbox = $derived(folderName(s?.inbox.split(/[\\/]/).at(-1) ?? ""));
</script>

{#if s}
  {#if now?.blocked}<div class="group"><div class="row"><span class="grow">네트워크에 접근할 수 없습니다<span class="note">시스템 설정의 개인정보 보호 및 보안 → 로컬 네트워크에서 이 앱을 켜세요.</span></span></div></div>{/if}
  {#if now?.pairing}
    <div class="card ask" role="alertdialog" aria-labelledby="same" {@attach light(() => ({ hue: "sky", x: 0.5, y: 0.4, rx: 0.9, ry: 1.1 }))}>
      <b id="same">“{now.pairing.name}” 화면에도 같은 숫자가 보이나요?</b>
      <strong aria-label={[...now.pairing.code].join(" ")}>{now.pairing.code.slice(0, 3)} {now.pairing.code.slice(3)}</strong>
      {#if now.pairing.answered}<span role="status">상대 기기의 확인을 기다립니다</span>
      {:else}<span class="line"><button class="btn" type="button" onclick={() => answer(false)}>아니요</button><button class="btn strong" type="button" onclick={() => answer(true)}>같습니다</button></span>{/if}
    </div>
  {/if}
  {#if windows && s.running}
    <div class="group">
      <div class="line"><span class="grow">iPad</span>
        {#if s.board?.["tablet"]}
          <button class="btn" onclick={()=>act(async()=>{await call("share.drive",{id:"tablet"})})}>조작 시작</button>
          <button class="btn" onclick={()=>connectPad(false)}>연결 해제</button>
        {:else}
          <button class="btn" onclick={()=>connectPad(true)}>연결</button>
        {/if}
      </div>
      {#if !s.board?.["tablet"]}
        <label class="line"><input type="checkbox" bind:checked={portrait}/>세로 방향</label>
        <label class="line"><input type="checkbox" bind:checked={clipboard}/>텍스트 클립보드 함께 쓰기</label>
        <span class="note">Bluetooth로 iPad를 페어링하세요. 클립보드를 함께 쓰려면 iPadOS 27에서 케이블을 연결하세요.</span>
      {/if}
    </div>
  {/if}
  {#if hands && s.board && (s.board["tablet"] || s.peers.some(p=>p.linked))}
    <Board identify={()=>act(async()=>{await call("share.identify",{})})} data={s} move={(id,position)=>act(async()=>{s=await call("share.set",{id,position})})}/>
  {/if}
  {#each s.peers as p (p.id)}
    <div class={["card", { over: over === p.id }]} data-peer={p.id} {@attach light(() => ({ hue: "sky", x: p.linked ? 0.84 : 0.08, y: 0.4, rx: 0.7, ry: 1.3, rest: over === p.id ? 0.72 : p.linked ? 0.48 : 0.2 }))}>
      <div class="line"><Pix name={p.system === "Windows" ? "windows" : "home"} size={22} /><b class="grow">{p.name}</b><State tone={p.linked ? "good" : "off"} text={p.linked ? "연결됨" : "꺼져 있음"} /></div>
      {#if p.linked}<div class="line"><span class="grow dim">{over === p.id ? "놓으면 보냅니다" : "파일을 여기로 끌어 놓으세요"}</span><button class="btn" type="button" onclick={() => send(p.id, "pick")}>파일…</button><button class="btn" type="button" onclick={() => send(p.id, "pick_folder")}>폴더…</button></div>{/if}
      <div class="line"><span class="grow">클립보드 함께 쓰기<span class="note">{windows ? "글, 그림, 500MB까지의 파일을 복사하면 저쪽에서 바로 붙여 넣습니다" : "글과 그림을 함께 씁니다. Mac에서 파일은 파일 보내기로 보내세요."}</span></span><Switch checked={p.clipboard} label={`${josa(p.name, "과")} 클립보드 함께 쓰기`} onchange={(clipboard) => act(async () => { s = await call("share.set", { id: p.id, clipboard }); })} /></div>
      {#if hands && (p.system === "Windows" || s.board?.[p.id]?.desk.pointer)}
        <label class="line"><span class="grow">가장자리로 이동 (시험 중)<span class="note">기본값은 수동입니다. 맞닿은 화면 쪽으로 밀면 넘어갑니다. {#if windows}파일은 가장자리에서 복사 표시가 뜨면 놓으세요.{/if}</span></span>
          <select class="btn" value={p.side ?? 0} onchange={(e) => { const side = Number(e.currentTarget.value); void act(async () => { s = await call("share.set", { id: p.id, side }); }); }}>
            {#each ["수동", "왼쪽", "위", "오른쪽", "아래"] as name, side}
              <option value={side}>{name}</option>
            {/each}
          </select>
        </label>
        {#if p.side}
          <label class="line"><span class="grow">넘어가는 힘</span>약하게
            <input type="range" min="46" max="240" value={p.pressure ?? 90} onchange={(e) => { const pressure = e.currentTarget.valueAsNumber; void act(async () => { s = await call("share.set", { id: p.id, pressure }); }); }} />세게
          </label>
        {/if}
      {/if}
      {#if hands && canDrive(s, p)}<div class="line"><span class="grow">마우스와 키보드로 조작<span class="note">{windows ? "Ctrl+Alt" : "Control+Option"}+마침표(숫자판 점 포함)를 누르면 {windows ? "이 PC로" : "이 Mac으로"} 돌아옵니다.</span></span><button class="btn" type="button" aria-label={`${p.name} 조작 시작`} onclick={() => act(async () => { await call("share.drive", { id: p.id }); })}>시작</button></div>{/if}
      {#if hands}<div class="line"><span class="grow">이 컴퓨터를 조작하게 허용<span class="note">상대 기기의 마우스와 키보드로 이 컴퓨터를 조작할 수 있습니다.{#if !windows} 시스템 설정에서 손쉬운 사용 권한을 허용하세요.{/if}</span></span><Switch checked={p.hands} label={`${p.name}에서 이 컴퓨터를 조작하게 허용`} onchange={(v) => act(async () => { s = await call("share.set", { id: p.id, hands: v }); })} /></div>{/if}
      <button class="more" type="button" aria-expanded={open === p.id} onclick={() => (open = open === p.id ? null : p.id)}>{open === p.id ? "접기" : "더 보기"}</button>
      {#if open === p.id}
        <div class="line"><span class="grow">파일을 받기 전에 묻기</span><Switch checked={p.ask} label={`${p.name}의 파일을 받기 전에 묻기`} onchange={(ask) => act(async () => { s = await call("share.set", { id: p.id, ask }); })} /></div>
        <div class="line">{#if p.linked && !p.clipboard}<button class="btn" type="button" onclick={() => send(p.id, "clipboard")}>복사한 내용 보내기</button>{/if}<span class="grow"></span><Twice label="연결 해제" ask="정말 해제할까요?" name={p.name} onclick={() => act(async () => { s = await call("share.forget", { id: p.id }); })} /></div>
      {/if}
    </div>
  {/each}

  <div class="group">
    {#if now?.visible}
      <div class="row"><span class="grow" role="status">다른 기기에서도 이 화면의 ‘새 기기 연결’을 누르세요<span class="note">이 기기 이름: {s.name}</span></span><button class="btn" type="button" onclick={() => look(false)}>그만 찾기</button></div>
      {#each now.found as f (f.place)}<div class="row"><Pix name="home" size={16} /><span class="grow">{f.name}</span><button class="btn strong" type="button" disabled={!!now.pairing} onclick={() => act(() => call("share.pair", { place: f.place }))}>연결</button></div>{:else}<div class="row dim">찾는 중…</div>{/each}
    {:else}
      <div class="row"><span class="grow">새 기기 연결<span class="note">같은 Wi-Fi에 있고 이 앱이 켜져 있어야 합니다. 처음 한 번만 연결합니다.</span></span><button class={["btn", { strong: !s.peers.length }]} type="button" onclick={() => look(true)}>찾기</button></div>
    {/if}
    {#if now?.trouble}<div class="row" role="alert">{now.trouble}</div>{/if}
  </div>

  {#if now?.transfers.length}
    <h2>주고받은 파일</h2>
    <div class="group">
      {#each now.transfers as t (t.id)}
        {const [what, how] = $derived(told(t))}
        <div class="row file"><Pix name={t.way === "in" ? "drop" : "out"} size={15} /><span class="grow cut">{what}<span class="note cut">{how}</span></span>
          {#if t.state === "moving" || t.state === "waiting"}<button class="btn" type="button" aria-label={`${what} 그만두기`} onclick={() => act(() => call("share.cancel", { id: t.id }))}>그만두기</button>
          {:else if t.way === "in" && t.state === "done"}<button class="btn" type="button" aria-label={`${what} 위치 보기`} onclick={() => act(() => call("share.reveal", { id: t.id }))}>위치 보기</button>{/if}
          {#if t.state === "moving"}<i style:width={`${(t.done / Math.max(1, t.bytes)) * 100}%`}></i>{/if}</div>
      {/each}
      <div class="row"><span class="grow"></span><button class="btn" type="button" onclick={() => act(() => call("share.clear", {}))}>목록 비우기</button></div>
    </div>
  {/if}
  <h2>받기</h2>
  <div class="group"><div class="row"><span class="grow">받은 파일 저장 위치<span class="note cut">{inbox}</span></span><button class="btn" type="button" onclick={() => act(async () => { s = await call("share.inbox", {}); })}>변경…</button></div></div>
{/if}

<style>
  .grow { flex: 1; min-width: 0; } .cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card { display: grid; gap: 11px; margin-bottom: 12px; padding: 17px 18px 15px 20px; border-radius: 24px; } .card b { font-size: 16px; } .over { outline: 2px solid #fff; outline-offset: -2px; }
  .line { display: flex; align-items: center; gap: 9px; min-height: 28px; }
  .ask { justify-items: center; gap: 14px; padding: 24px; text-align: center; } .ask strong { font-size: 40px; font-weight: 700; letter-spacing: 0.06em; font-variant-numeric: tabular-nums; }
  .more { justify-self: start; min-height: 28px; padding: 0 2px; border: 0; background: none; color: inherit; font-size: 12px; opacity: 0.8; } .more:hover { opacity: 1; }
  .file { position: relative; } .file i { position: absolute; left: 0; bottom: 0; height: 2px; border-radius: 1px; background: var(--selected); transition: width 200ms linear; }
  h2 { margin-top: 18px; }
</style>
