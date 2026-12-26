<script lang="ts">
  /** Settings page for phones that may see and control this computer. */
  import { onMount } from "svelte";
  import { call, subscribe, type RemoteScope, type RemoteState } from "./lib/api";
  import State from "./lib/State.svelte";
  import { josa } from "./lib/josa";
  import Switch from "./lib/Switch.svelte";
  import Twice from "./lib/Twice.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let s = $state<RemoteState | null>(null);
  let problem = $state("");
  let code = $state<{ svg: string; until: number } | null>(null);
  let left = $state(0);
  let open = $state<string | null>(null);
  const SCOPES: [RemoteScope, string][] = [
    ["status", "상태와 오늘 일정 보기"], ["control", "음량·밝기·데스크톱·창 조절"], ["launch", "즐겨찾는 앱과 프로젝트 열기"], ["media", "음악 재생 조절"], ["timer", "타이머"],
  ];
  /** Seeing comes with the pairing; doing anything is ticked by the user, one kind at a time. */
  let wanted = $state<RemoteScope[]>(["status"]);

  const load = async () => {
    try { s = await call("remote.status", {}); problem = ""; } catch (e) { problem = e instanceof Error ? e.message : "연결 상태를 불러오지 못했습니다."; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "remote.changed") {
        s = payload as RemoteState;
        // The code is used up as soon as a phone has shown it.
        if (s.asking) code = null;
      } else if (type === "modules.changed" || type === "app.paused") void load();
    }, () => void load());
    return () => void stop.then((f) => f());
  });
  // Counts only while there is a code to count for.
  $effect(() => {
    if (!code) return;
    const { until } = code;
    const clock = setInterval(() => {
      left = Math.max(0, Math.ceil((until - Date.now()) / 1000));
      if (!left) code = null;
    }, 500);
    return () => clearInterval(clock);
  });

  const invite = () => act(async () => {
    const i = await call("remote.invite", {});
    code = { svg: `data:image/svg+xml;utf8,${encodeURIComponent(i.svg)}`, until: Date.now() + i.seconds * 1000 };
    left = i.seconds;
  });
  const toggle = (list: RemoteScope[], id: RemoteScope) => (list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);
  const answer = (allow: boolean) => act(async () => { await call("remote.answer", { allow, code: s?.asking?.code ?? "", scopes: allow ? wanted : [] }); });
</script>

{#if problem}
  <div class="group"><div class="row"><span class="grow">{problem}</span></div></div>
{:else if s}
  {#if s.asking}
    <div class="group ask" role="alertdialog" aria-labelledby="ask-title" aria-describedby="ask-code" {@attach (n: HTMLElement) => n.querySelector<HTMLElement>(".bar button")?.focus()}>
      <h2 id="ask-title">{josa(`“${s.asking.name}”`, "을")} 연결할까요?</h2>
      <p id="ask-code">휴대폰에 같은 숫자가 보이면 연결하세요. <span class="spoken">{[...s.asking.code].join(" ")}</span></p>
      <strong class="code" aria-hidden="true">{s.asking.code.slice(0, 3)} {s.asking.code.slice(3)}</strong>
      <div class="scopes">
        {#each SCOPES as [id, label] (id)}
          <label><input type="checkbox" checked={wanted.includes(id)} onchange={() => (wanted = toggle(wanted, id))} /> {label}</label>
        {/each}
      </div>
      <div class="bar"><button class="btn" type="button" onclick={() => answer(false)}>취소</button><button class="btn strong" type="button" onclick={() => answer(true)}>연결</button></div>
    </div>
  {/if}
  <div class="group">
    <div class="row">
      <span class="grow">휴대폰 연결 허용<span class="why" id="listen-why">같은 Wi-Fi에 있는 아래 기기만 암호화하여 연결합니다.</span></span>
      {#if s.on && !s.listening}<State tone="wait" text="멈춤" />{/if}
      <Switch checked={s.on} label="휴대폰 연결 허용" describedby="listen-why" onchange={(on) => act(async () => { s = await call("remote.listen", { on }); if (!on) code = null; })} />
    </div>
    {#if s.listening && !s.asking}
      {#if code}
        <div class="row qr">
          <img src={code.svg} alt="연결용 QR 코드" width="180" height="180" />
          <span class="grow">휴대폰의 리모컨 앱으로 이 코드를 찍으세요<span class="note">{left}초 남음</span></span>
        </div>
      {:else}
        <div class="row"><span class="grow">새 휴대폰 연결</span><button class="btn" type="button" onclick={invite}>QR 코드 보기</button></div>
      {/if}
    {/if}
  </div>
  {#if s.devices.length}
    <h2>기기</h2>
    <div class="group">
      {#each s.devices as d (d.id)}
        <div class="row">
          <span class="grow">{d.name}<span class="note">{new Date(d.pairedAt).toLocaleDateString("ko-KR")}</span></span>
          <State tone={d.connected ? "good" : "off"} text={d.connected ? "연결됨" : "연결 안 됨"} />
          <button class="btn" type="button" aria-expanded={open === d.id} onclick={() => (open = open === d.id ? null : d.id)}>권한</button>
          <Twice label="연결 해제" ask="정말 해제할까요?" name={d.name} onclick={() => act(async () => { s = await call("remote.revoke", { id: d.id, scopes: null }); })} />
        </div>
        {#if open === d.id}
          <div class="row scopes">
            {#each SCOPES as [id, label] (id)}
              <label><input type="checkbox" checked={d.scopes.includes(id)} onchange={() => act(async () => { s = await call("remote.scopes", { id: d.id, scopes: toggle(d.scopes, id) }); })} /> {label}</label>
            {/each}
          </div>
        {/if}
      {/each}
      {#if s.devices.length > 1}<div class="row"><span class="grow"></span><Twice label="모두 연결 해제" ask="정말 모두 해제할까요?" onclick={() => act(async () => { s = await call("remote.revoke_all", {}); })} /></div>{/if}
    </div>
  {/if}
{/if}

<style>
  .grow { flex: 1; }
  .ask { display: grid; gap: 10px; margin-bottom: 16px; padding: 16px; }
  .ask h2, .ask p { margin: 0; }
  .code { font-size: 32px; font-weight: 550; letter-spacing: 0.08em; font-variant-numeric: tabular-nums; }
  .scopes { display: flex; flex-wrap: wrap; gap: 8px 18px; }
  .bar { display: flex; gap: 8px; }
  .qr { align-items: center; gap: 18px; }
  .qr img { border-radius: 10px; }
</style>
