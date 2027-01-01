<script lang="ts">
  /** An iPhone near this computer: its notices, as they come and as a list. Windows only; the Mac has this in the system. */
  import PhoneSetup from "./PhoneSetup.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type AirDrop, type AppleDevice, type DirectState, type Iphone, type NearState, type PadState } from "../lib/api";
  import State from "../lib/State.svelte";
  import Switch from "../lib/Switch.svelte";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
  let s = $state<Iphone | null>(null);
  let pad = $state.raw<PadState | null>(null);
  let direct = $state.raw<DirectState | null>(null);
  type PhoneList = NearState & { phones?: [string, string][] };
  let near = $state.raw<PhoneList | null>(null);
  let drop = $state.raw<AirDrop | null>(null);
  let pairing=$state(false);
  let saving = $state(false), problem = $state("");
  async function always(on: boolean) {
    saving = true; problem = "";
    try { drop = await call("airdrop.always", { on }); }
    catch (e) { problem = e instanceof Error ? e.message : "항상 켜 두기를 변경하지 못했습니다."; }
    finally { saving = false; }
  }
  let round = $state.raw<{ name: string; at: string }[] | null>(null), looks = $state(false);
  let setupError = $state("");
  let preparing = $state(false);
  async function prepare() {
    if (preparing) return;
    preparing = true;
    setupError = "";
    try {
      drop = await call("airdrop.setup", {});
    } catch (e) {
      setupError = e instanceof Error ? e.message : "에어드롭 준비에 실패했습니다.";
    } finally {
      preparing = false;
    }
  }
  const give = (at: string) => act(async () => { const r = await call("airdrop.send", { at }); return r.sent ? "보냈습니다" : undefined; });
  const AIR = { off: "", starting: "Wi-Fi를 넘겨받는 중", on: "켜짐", standby: "대기 중", ending: "Wi-Fi를 복원하는 중" } as const;
  const seek = () => act(async () => { looks = true; try { round = await call("airdrop.look", {}); } finally { looks = false; } });
  /** All that are paired; asked for once, since it takes a moment. */
  let all = $state<AppleDevice[]>([]);
  onMount(() => {
    const load = () => void call("iphone.get", {}).then((v) => (s = v), () => {});
    load();
    void call("near.get", {}).then((v) => (near = v), () => {});
    const look = () => { if (!document.hidden) void call("iphone.direct", {}).then((v) => (direct = v), () => {}); };
    look();
    const every = setInterval(look, 3000);
    void call("airdrop.get", {}).then((v) => (drop = v), () => {});
    void call("pad.get", {}).then((v) => (pad = v), () => {});
    void call("iphone.devices", {}).then((l) => (all = l), () => {});
    const stop = subscribe(({ type, payload }) => { if (type === "iphone.changed") s = payload as Iphone; else if (type === "pad.changed") pad = payload as PadState; else if (type === "near.changed") near = payload as NearState; else if (type === "airdrop.changed") drop = payload as AirDrop; }, load);
    return () => { clearInterval(every); void stop.then((f) => f()); };
  });
  const set = (to: { actual?: boolean; on?: boolean; screen?: boolean; words?: boolean }) => act(async () => { s = await call("iphone.set", to); });
  const put = (uid: number, yes: boolean) => act(async () => { await call("iphone.act", { uid, yes }); });
  const hush = (app: string, name: string, quiet: boolean) => act(async () => { s = await call("iphone.hush", { app, name, quiet }); });
  const at = (d: string) => (/^\d{8}T\d{4}/.test(d) ? `${d.slice(9, 11)}:${d.slice(11, 13)}` : "");
  const HELP = {
    missing: "아이폰 알림이 연결되어 있지 않습니다.",
    away: "아이폰이 가까이 있고 Bluetooth가 켜져 있으면 저절로 연결됩니다",
    refused: "아이폰의 설정 › Bluetooth에서 이 컴퓨터 옆의 ⓘ를 누르고 ‘시스템 알림 공유’를 켜세요.",
  } as const;
</script>

{#if s}
  {#if near}
    {#if near.phones && near.phones.length > 1}
      <label class="row">
        <span class="grow">화면을 열 아이폰</span>
        <select class="btn" disabled={near.waits} value={near.phones[0]?.[0]}
          onchange={(event) => {
            const select = event.currentTarget;
            const slot = select.value;
            select.value = near?.phones?.[0]?.[0] ?? "";
            act(async () => {
              // @ts-expect-error Windows adds a device selector to the shared setup command.
              await call("near.setup", { action: { select: slot } });
              near = await call("near.get", {});
            });
          }}>
          {#each near.phones as [slot, label], index (slot)}
            <option value={slot}>{label} · {slot.slice(0, 4)}{index === 0 ? " (선택됨)" : ""}</option>
          {/each}
        </select>
      </label>
    {/if}
    <PhoneSetup paired={near.paired} refresh={() => { void call("iphone.get", {}).then((v) => (s = v), () => {}); }} />
    <h2>무선으로 바로 연결 (iOS 27 이상)</h2>
    <div class="group">
      {#if near.issue}<div class="row" role="alert">{near.issue}</div>{/if}
      <div class="row"><span class="grow">{near.pin ? "아이폰에 이 숫자를 넣으세요" : near.paired ? "아이폰을 페어링했습니다" : "이 PC는 아직 페어링하지 않았습니다"}<span class="note">{near.pin ? "아이폰에 나온 칸에 넣으면 끝납니다" : near.issue ? "" : near.waits ? "케이블을 그대로 두세요" : near.paired ? "아래 ‘아이폰 화면 열기’를 누르세요" : "아이폰을 케이블로 연결하세요"}</span></span>
        {#if near.pin}<b class="pin">{near.pin}</b>{:else if near.waits}<State tone="wait" text="아이폰을 기다리는 중" />{:else}<button class={["btn", { strong: !near.paired }]} type="button" onclick={() => act(async () => { near = await call("near.pair", {}); })}>{near.paired ? "다시 페어링 시작" : "시작"}</button>{/if}</div>
    </div>
  {/if}
  <div class="group">
    <div class="row"><span class="grow">아이폰 알림 받기<span class="note" id="why-iphone">{s.missingPair || s.status==="missing" ? (pairing?"아이폰에서 설정을 열고 Bluetooth를 선택하세요.":HELP.missing) : s.on && s.status in HELP ? HELP[s.status as keyof typeof HELP] : "아이폰에 온 알림과 전화를 화면 위쪽에 보여 줍니다. 저장하지 않습니다"}</span></span>
      {#if s.on}{#if s.status === "on"}<State tone="good" text={s.battery === null ? "연결했습니다." : `연결했습니다. 배터리는 ${s.battery}%입니다.`} />{:else if s.status === "refused"}<State tone="bad" text="시스템 알림 공유가 꺼져 있습니다." />{:else if s.status === "missing" || s.missingPair}<button class="btn" type="button" onclick={() => act(async () => { await call("permissions.open", { id: "bluetooth" }); pairing=true; })}>{pairing?"Bluetooth 열기":"다시 연결"}</button>{:else}<State tone="wait" text="연결을 기다리고 있습니다." />{/if}{/if}
      <Switch checked={s.on} label="아이폰 알림 받기" describedby="why-iphone" onchange={(on) => set({ on })} /></div>
    {#if s.name || all.length}<div class="row"><span class="grow">연결할 기기<span class="note">{s.name ? `지금 ‘${s.name}’에 연결합니다` : "이 PC에 블루투스로 추가한 기기입니다"}</span></span>{#if all.length > 1}{#each all as d (d.id)}<button class="btn" type="button" aria-pressed={s.name === d.name} onclick={() => act(async () => { s = await call("iphone.choose", { id: d.id }); })}>{d.name}</button>{/each}{/if}</div>{/if}
    {#if s.on}<div class="row"><span class="grow">화면에 내용 표시<span class="why" id="why-words">끄면 앱 이름만 나옵니다</span></span><Switch checked={s.words} label="화면에 내용 표시" describedby="why-words" onchange={(words) => set({ words })} /></div>{/if}
  </div>
  {#if direct}
    <h2>직접 연결</h2>
    <div class="group">
      <div class="row"><span class="grow">공유기 없이 이 PC에 바로 연결<span class="note" id="why-direct">{!direct.on ? "PC가 무선을 직접 만듭니다. 아이폰과 아이패드의 인터넷도 그대로 됩니다" : direct.guests ? "공유기를 거치지 않고 바로 이어져 있습니다" : "아이폰이나 아이패드의 카메라로 QR 코드를 비추고 연결을 누르세요. 처음 한 번만 하면 됩니다"}</span></span>
        {#if direct.on}<State tone={direct.guests ? "good" : "wait"} text={direct.guests ? `${direct.guests}대 연결됨` : "기다리는 중"} />{/if}
        <Switch checked={direct.on} label="공유기 없이 이 PC에 바로 연결" describedby="why-direct" onchange={(on) => act(async () => { direct = await call("iphone.set_direct", { on }); })} /></div>
      {#if direct.on && !direct.guests}<div class="row"><span class="grow">연결할 Wi-Fi<span class="note">{direct.name}</span></span><img src={`data:image/svg+xml;utf8,${encodeURIComponent(direct.svg)}`} alt="이 PC의 무선에 연결하는 QR 코드" width="180" height="180" /></div>{/if}
    </div>
  {/if}
  <h2>화면과 조작</h2>
  <div class="group">
    <div class="row"><span class="grow">아이폰 화면 받기<span class="note" id="why-screen">{near?.paired ? "아이폰을 열면 화면이 Slide Over로 나옵니다" : s.receiver ? "아이폰에서 제어 센터 › 화면 미러링 › .wildchak을 누르면 화면이 Slide Over로 나옵니다" : "AirPlay 수신기(UxPlay)가 없습니다. 위에서 페어링을 마치면 수신기 없이 화면을 볼 수 있습니다."}</span></span>
      {#if s.receiver && s.screen}<State tone={s.seen ? "good" : "wait"} text={s.seen ? (s.hands ? "화면과 조작 연결됨" : "화면 연결됨") : "기다리는 중"} />{/if}
      <Switch checked={s.screen && s.receiver} disabled={!s.receiver} label="아이폰 화면 받기" describedby="why-screen" onchange={(screen) => set({ screen })} /></div>
      <div class="row"><span class="grow">이 모니터의 아이폰 크기</span><button class="btn" type="button" onclick={() => set({ actual: true })}>실물 크기로</button></div>
    <div class="row"><span class="grow">Slide Over<span class="note">페어링한 아이폰 화면을 이 PC에서 봅니다.</span></span><button class="btn strong" type="button" onclick={() => act(async () => { await call("iphone.open", {}); })}>아이폰 화면 열기</button></div>
    <div class="row"><span class="grow">{s.name || "선택한 기기"}<span class="note">Ctrl+Alt+마침표를 누르면 PC로 돌아옵니다.</span></span><button class="btn" type="button" onclick={() => act(async () => { await call("iphone.drive", { on: true }); })}>마우스와 키보드로 조작</button></div>
    {#if s.receiver && !near?.paired}<div class="row"><span class="grow">저절로 연결<span class="note">{s.reach ? "아이폰을 열면 Chak이 화면 미러링을 대신 누릅니다. 아이폰의 잠금이 풀려 있어야 합니다" : s.seen ? "아이폰이 5초쯤 스스로 움직이며 화면 미러링 단추를 찾습니다" : "처음 한 번은 아이폰에서 직접 연결하세요. 그다음 여기서 켤 수 있습니다"}</span></span><button class="btn" type="button" disabled={!s.seen || !s.hands} onclick={() => act(async () => { await call("iphone.learn", {}); })}>{s.reach ? "다시 찾기" : "켜기"}</button></div>{/if}
    {#if near?.paired}<div class="row"><span class="grow">파일과 복사<span class="note">파일을 아이폰 화면에 놓으면 아이폰으로 갑니다. 아이폰에서 꾹 누른 것을 창 밖으로 끌면 PC로 옵니다. 복사한 것은 양쪽에서 바로 붙여넣을 수 있습니다</span></span></div>
    {:else}<div class="row"><span class="grow">아이폰에서 할 일<span class="note">마우스를 쓰려면 설정 › 손쉬운 사용 › 터치 › AssistiveTouch를 켜세요. 키보드는 바로 됩니다</span></span></div>{/if}
  </div>
  {#if drop}
    <h2>에어드롭 (시험 중)</h2>
    <p class="note">Intel AX200은 시험 중입니다. 지원하지 않는 카드에서는 기기 함께 쓰기나 케이블로 보내세요.</p>
    <div class="group">
      <div class="row"><span class="grow">아이폰과 아이패드<span class="note" id="why-air">{drop.air === "on" ? "아이폰의 공유 › AirDrop에서 Chak을 고르세요." : drop.air === "standby" ? "이 PC는 보이지 않습니다. 다시 켜면 바로 쓸 수 있습니다." : drop.ready ? "아이폰은 설정 › 일반 › AirDrop을 ‘모든 사람’으로 두세요." : drop.can ? "준비하려면 관리자 허용이 필요합니다." : "이 앱에 Wi-Fi 카드를 다루는 부품이 없습니다."}{#if drop.ready || drop.can} 처음 켤 때만 인터넷이 10~20초 동안 끊깁니다. 끄면 인터넷 연결을 유지한 채 대기합니다.{/if}</span></span>
        {#if drop.air !== "off"}<State tone={drop.air === "on" ? "good" : "wait"} text={AIR[drop.air]} />{/if}
        {#if drop.ready}<Switch checked={drop.air === "on"} disabled={drop.air === "ending"} label="아이폰과 아이패드와 에어드롭" describedby="why-air" onchange={(on) => act(async () => { drop = await call("airdrop.air", { on }); })} />{:else if drop.can}<button class="btn strong" type="button" disabled={preparing} onclick={prepare}>{preparing ? "준비 중…" : setupError ? "다시 시도" : "준비하기"}</button>{/if}</div>
      {#if drop.ready && drop.air === "off" && drop.reason}
        <div class="row"><span class="grow" role="status">{drop.reason}</span>
          <button class="btn" type="button" onclick={() => act(async () => { drop = await call("airdrop.air", { on: true }); })}>다시 시도</button></div>
      {/if}
      {#if drop.ready}<div class="row"><span class="grow">항상 켜 두기<span class="note">Chak을 시작할 때 Wi-Fi 카드를 연결합니다. 이때 인터넷이 잠시 끊길 수 있습니다. 절전이나 Wi-Fi 변경 후에는 최대 세 번 다시 시도합니다.</span>{#if problem}<span class="note" role="alert">{problem}</span>{/if}</span><Switch checked={drop.always} disabled={saving || drop.air === "ending"} label="항상 켜 두기" onchange={always} /></div>{/if}
      {#if drop.old && drop.air === "off"}<div class="row"><span class="grow">새 에어드롭 도우미가 있습니다</span><button class="btn" type="button" disabled={preparing} onclick={prepare}>{preparing ? "업데이트 중…" : setupError ? "다시 시도" : "업데이트"}</button></div>{/if}
      {#if setupError}
        <div class="row"><div class="grow" role="alert">{setupError.split("\n")[0]}
          {#if setupError.includes("\n")}<details><summary>자세히</summary>{setupError.split("\n")[1]}</details>{/if}
        </div></div>
      {/if}
      {#if drop.net}<div class="row"><span class="grow">Windows에서 Wi-Fi 관리하기<span class="note">항상 켜 두기가 해제되고 인터넷이 잠시 끊깁니다.</span></span><button class="btn" type="button" onclick={() => act(async () => { drop = await call("airdrop.release", {}); })}>원래 Wi-Fi로 되돌리기</button></div>{/if}
      {#if drop.air === "on"}<div class="row"><span class="grow">보낼 곳{#if !drop.around.length}<span class="note">가까운 기기를 찾는 중입니다. 받는 기기의 화면이 켜져 있어야 합니다</span>{/if}</span>{#each drop.around as p (p.at)}<button class="btn" type="button" onclick={() => give(p.at)}>{p.name}</button>{/each}</div>{/if}
      <div class="row"><span class="grow">같은 Wi-Fi의 맥과 주고받기<span class="note" id="why-drop">맥의 터미널에서 defaults write com.apple.NetworkBrowser BrowseAllInterfaces 1 을 한 번 실행하고 다시 로그인하면 서로 보입니다</span></span><Switch checked={drop.on} label="같은 Wi-Fi의 맥과 주고받기" describedby="why-drop" onchange={(on) => act(async () => { drop = await call("airdrop.set", { on }); })} /></div>
      <div class="row"><span class="grow">가까운 기기{#if round && !round.length}<span class="note">지금은 없습니다</span>{/if}</span>{#each round ?? [] as p (p.at)}<button class="btn" type="button" onclick={() => give(p.at)}>{p.name}</button>{/each}<button class="btn" type="button" disabled={looks} onclick={seek}>{looks ? "찾는 중" : "찾기"}</button></div>
    </div>
  {/if}
  <h2>아이패드와 맥</h2>
  <div class="group">
    <div class="row"><span class="grow">이 PC를 다른 기기에서 쓰기<span class="note" id="why-pad">{!pad?.on ? "아이패드나 맥의 Safari에서 이 PC를 보고 조작합니다. 설치할 것이 없고, 같은 Wi-Fi에 있어야 합니다" : pad.seen ? "아이패드에서는 두 손가락으로 넘기고, 두 손가락으로 톡 치면 오른쪽 단추입니다. 맥에서는 마우스와 키보드가 그대로 됩니다" : "아이패드는 카메라로 QR 코드를 비추고, 맥은 주소를 Safari에 넣으세요"}</span></span>
      {#if pad?.on}<State tone={pad.seen ? "good" : "wait"} text={pad.seen ? "보는 중" : "기다리는 중"} />{/if}
      <Switch checked={pad?.on ?? false} label="이 PC를 다른 기기에서 쓰기" describedby="why-pad" onchange={(on) => act(async () => { pad = on ? await call("pad.start", {}) : await call("pad.stop", {}); })} /></div>
    {#if pad?.on && !pad.seen}<div class="row"><span class="grow">연결 주소<span class="note">{pad.address}</span></span><img src={`data:image/svg+xml;utf8,${encodeURIComponent(pad.svg)}`} alt="아이패드로 여는 QR 코드" width="180" height="180" /></div>{/if}
    {#if pad?.on && pad.seen}<div class="row"><span class="grow">보낼 화면<span class="note">모니터가 여러 개면 다음 화면으로 바꿉니다</span></span><button class="btn" type="button" onclick={() => act(async () => { await call("pad.next", {}); })}>다음 화면</button></div>{/if}
  </div>
  {#if s.on && s.status === "on"}
    <h2>알림</h2>
    <div class="group">
      {#each s.notices as n (n.uid)}
        {const hushed = $derived(n.app in s!.quiet)}
        <div class="row notice"><span class="grow"><b>{n.title || n.name}</b>{#if n.text}<span class="text">{n.text}</span>{/if}<span class="from">{n.name}{at(n.date) && ` · ${at(n.date)}`}</span></span>
          {#if n.rings && n.yes}<button class="btn strong" type="button" onclick={() => put(n.uid, true)}>받기</button>{/if}
          <button class="btn" type="button" aria-pressed={hushed} onclick={() => hush(n.app, n.name, !hushed)}>{hushed ? "다시 띄우기" : "띄우지 않기"}</button>
          {#if n.no}<button class="x" type="button" aria-label={`${n.title || n.name} ${n.rings ? "거절" : "지우기"}`} title={n.rings ? "거절" : "아이폰에서도 지우기"} onclick={() => put(n.uid, false)}><Pix name="close" size={11} /></button>{/if}</div>
      {:else}<div class="row"><span class="grow dim">알림이 없습니다</span></div>{/each}
    </div>
  {/if}
  {#if Object.keys(s.quiet).length}
    <h2>띄우지 않는 앱</h2>
    <div class="group">{#each Object.entries(s.quiet) as [app, name] (app)}<div class="row"><span class="grow">{name || app}</span><button class="btn" type="button" onclick={() => hush(app, name, false)}>다시 띄우기</button></div>{/each}</div>
  {/if}
{/if}

<style>
  .pin { font-size: 28px; letter-spacing: 0.12em; font-variant-numeric: tabular-nums; }
  [aria-pressed="true"] { background: var(--selected); color: var(--on-selected); font-weight: 650; }
  .notice { align-items: flex-start; } .notice .grow { display: grid; gap: 3px; min-width: 0; }
  .text { white-space: pre-line; overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 4; line-clamp: 4; overflow-wrap: anywhere; }
  .from { font-size: 12px; color: var(--dim); }
</style>
