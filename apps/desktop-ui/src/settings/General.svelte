<script lang="ts">
  import { onMount } from "svelte";
  import logo from "../brand/yhk-wild.svg";
  import { call, subscribe, type Status } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import type { Act } from "./index";
  import Update from "./Update.svelte";
  import Toggle from "./Toggle.svelte";
  let { act }: { act: Act } = $props();
  let status = $state<Status | null>(null);
  let login = $state<boolean | null>(null);
  let erase = $state("");
  onMount(() => {
    const load = () => { void call("app.status", {}).then((s) => (status = s), () => {}); void call("login.get", {}).then((l) => (login = l.enabled), () => {}); };
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "app.paused" && status) status.paused = (payload as { paused: boolean }).paused; }, load);
    return () => void stop.then((f) => f());
  });
</script>

{#if status}
  <div class="group">
    <Toggle name="로그인 시 자동으로 열기" {...status.demo ? { note: "데모 모드에서는 바꿀 수 없습니다" } : {}} checked={login === true} disabled={login === null || status.demo} onchange={(enabled) => act(async () => { login = (await call("login.set", { enabled })).enabled; })} />
    <div class="row"><span class="grow">모든 기능 일시 정지<span class="why" id="pause-why">단축키와 백그라운드 작업이 모두 멈춥니다.</span></span><Switch checked={status.paused} label="모든 기능 일시 정지" describedby="pause-why" onchange={(paused) => act(() => call("app.pause", { paused }))} /></div>
  </div>
  {#if navigator.userAgent.includes("Windows")}
    <button type="button" class="btn" onclick={() => window.dispatchEvent(new Event("tour"))}>처음 안내 다시 보기</button>
  {/if}
  <h2>내 데이터</h2>
  <div class="group">
    <div class="row"><span class="grow">데이터 내보내기<span class="note">내보낸 파일에는 개인정보가 들어 있습니다</span></span><button class="btn" type="button" onclick={() => act(() => call("data.export", {}))}>내보내기…</button></div>
    <div class="row"><span class="grow">모든 데이터 삭제 후 종료<span class="note">되돌릴 수 없습니다. 이 앱으로 만든 파일은 삭제하지 않습니다.</span><span class="why">앱의 데이터와 저장된 인증 정보를 삭제하고 Dock, 창, 연결을 원래대로 되돌립니다.</span></span>
      <form onsubmit={(e) => { e.preventDefault(); void act(() => call("data.erase", { confirm: erase })); }}><input type="text" bind:value={erase} placeholder="“삭제” 입력" aria-label="확인을 위해 삭제라고 입력하세요" /><button class="btn" type="submit" disabled={erase.trim() !== "삭제"}>삭제</button></form></div>
  </div>
  <h2>정보</h2>
  <div class="group">
    <!-- The logo is used only as the file it is, never drawn again. -->
    <div class="row brand"><img src={logo} alt="yhk.wild" /><span class="grow"></span><b>.wildchak</b></div>
    <div class="row"><span class="grow">버전</span><span class="dim">{status.version}</span></div>
    {#if status.os === "Windows" && !status.demo && !status.perf}<Update {act} />{/if}
    <div class="row"><span class="grow">라이선스</span><span class="dim">GPL-3.0</span></div>
    <div class="row"><span class="grow">저작권</span><span class="dim">© 2026 yhk.</span></div>
    <div class="row"><span class="grow">앱 종료</span><button class="btn" type="button" onclick={() => act(() => call("app.quit", {}))}>종료</button></div>
  </div>
{/if}

<style> form { display: flex; gap: 6px; } form input { width: 120px; } .brand { min-height: 76px; } .brand img { width: 150px; height: auto; } .brand b { font-size: 17px; font-weight: 700; } </style>
