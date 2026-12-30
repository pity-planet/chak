<script lang="ts">
  import { onMount } from "svelte";
  import { call, type PhoneSetup } from "../lib/api";
  let { paired, refresh }: { paired: boolean; refresh: () => void } = $props();
  let checks = $state.raw<PhoneSetup | null>(null);
  let videoOffered=$state(false);
  let busy = $state(false);
  let message = $state("");
  let waiting = $state<"apple" | "receiver" | "installer" | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let deadline = 0;
  let disposed = false;

  function stop() {
    clearTimeout(timer);
    waiting = null;
  }

  async function check() {
    if (busy || disposed) return;
    busy = true;
    const target = waiting;
    try {
      const state = await call("near.check", {});
      if (disposed) return;
      checks = state;
      videoOffered = "videoOffered" in state && state.videoOffered === true;
      refresh();
      if (!target) {
        message = "";
      } else if (waiting === target) {
        if (target === "installer" && state.winget) {
          stop();
          message = "WinGet을 찾았습니다. UxPlay 설치를 누르세요.";
        } else if (target === "receiver" && !state.receiver) {
          stop();
          message = "설치가 끝났지만 실행 파일을 찾지 못했습니다. Program Files 아래의 uxplay-windows 설치 위치를 확인하세요.";
        } else if (target === "apple" && (state.apple === "closed" || state.apple === "running")) {
          stop();
          if (state.apple === "closed") {
            message = "Apple 기기 앱을 여는 중입니다.";
            await call("near.setup", { action: "launch" });
            checks = { ...state, apple: "running" };
          }
          message = "Apple 기기 앱을 확인했습니다. 아이폰을 케이블로 연결하세요.";
        } else if (target === "receiver" && state.receiver) {
          stop();
          message = "수신기를 찾았습니다. 아래에서 화면 받기를 켜세요.";
        } else if (Date.now() >= deadline) {
          stop();
          message = "설치를 확인하지 못했습니다. 설치가 취소됐거나 실패했으면 다시 시도하세요. 설치 중이면 끝난 뒤 다시 검사하세요.";
        }
      }
    } catch (e) {
      stop();
      message = e instanceof Error ? e.message : "연결 준비 상태를 확인하지 못했습니다. 다시 검사하세요.";
    } finally {
      busy = false;
      if (!disposed && waiting) {
        clearTimeout(timer);
        timer = setTimeout(() => void check(), 6000);
      }
    }
  }

  async function setup(action: "apple" | "receiver" | "installer" | "features" | "image" | "launch" | "video") {
    if (busy || waiting) return;
    busy = true;
    message = action === "receiver" ? "WinGet 창에서 설치 조건을 확인하세요. 취소하려면 설치 창을 닫으세요."
      : action === "image" ? "개발용 이미지 파일을 받고 있습니다. 인터넷 속도에 따라 몇 분 걸릴 수 있습니다."
      : action === "launch" ? "Apple 기기 앱을 여는 중입니다." : "설치 페이지를 여는 중입니다.";
    try {
      if (action === "video") {
        message = "재생 부품을 받아 확인하고 있습니다.";
        // @ts-expect-error Windows extends the setup actions with the pinned decoder.
        await call("near.setup", { action });
        busy = false;
        await check();
        return;
      }
      await call("near.setup", { action });
      if (disposed) return;
      if (action === "features") {
        message = "Windows N에서는 선택적 기능에서 미디어 기능 팩을 추가하고 다시 검사하세요.";
        return;
      }
      if (action !== "launch" && action !== "image") {
        waiting = action;
        deadline = Date.now() + 180000;
        message = action === "receiver" ? "UxPlay 설치 결과를 확인하는 중입니다."
          : "Microsoft Store에서 설치와 약관을 확인하세요. 설치가 끝나면 자동으로 다시 검사합니다.";
      }
      busy = false;
      await check();
      if (action === "image" && checks) {
        message = checks.cached ? "개발용 이미지 파일을 확인했습니다. 화면을 열면 아이폰이 서명을 확인합니다." : "파일이 불완전합니다. 다시 받아 주세요.";
      }
    } catch (e) {
      message = e instanceof Error ? e.message : "작업에 실패했습니다. 취소한 경우 다시 시도하세요.";
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    const resume = () => { if (waiting && !document.hidden) void check(); };
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resume);
    void check();
    return () => {
      disposed = true;
      stop();
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resume);
    };
  });
</script>

<h2>아이폰 연결 준비</h2>
<div class="group">
  {#if checks}
    {#if !paired}
      <div class="row">
        <span class="grow">Apple 기기 · 첫 케이블 연결
          <span class="note">{({
            missing: "설치되지 않았습니다. 아이폰의 신뢰 요청과 페어링에 쓰는 무료 앱입니다.",
            closed: "설치되어 있습니다. Apple 기기 앱을 여세요.",
            starting: "앱은 실행 중이지만 USB 연결 서비스(27015)가 응답할 준비가 되지 않았습니다. 앱의 안내를 확인하고 다시 검사하세요.",
            running: "아이폰을 케이블로 연결하세요.",
            broken: "앱 실행 파일을 찾지 못했습니다. 스토어에서 다시 설치하세요.",
            unknown: "설치 여부를 확인하지 못했습니다. 시작 메뉴에서 Apple 기기를 확인하세요.",
          })[checks.apple]}</span>
        </span>
        {#if checks.apple === "missing" || checks.apple === "broken"}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("apple")}>스토어에서 설치</button>
        {:else if checks.apple === "starting"}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("launch")}>실행 확인</button>
        {:else if checks.apple === "closed"}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("launch")}>앱 열기</button>
        {/if}
      </div>
    {/if}
    <div class="row">
      <span class="grow">아이폰 화면 재생
        <span class="note">{({
          ready: "아이폰 영상을 재생할 디코더가 준비됐습니다.",
          missing: "아이폰 화면 재생 부품이 필요합니다.",
          failed: "Windows 영상 기능이나 그래픽 장치를 초기화하지 못했습니다. Windows N이면 미디어 기능 팩을 확인하세요.",
          unknown: "디코더를 검사하지 못했습니다. 다시 검사하세요.",
        })[checks.video]}</span>
      </span>
      {#if checks.video === "missing"}
        {#if videoOffered}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("video")}>무료 부품 받기</button>
        {:else}
          <span class="note">이 릴리스에는 다운로드 주소 또는 검증값이 없습니다.</span>
        {/if}
      {:else if checks.video === "failed"}
        <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("features")}>Windows 기능 열기</button>
      {/if}
    </div>
    <div class="row"><span class="grow">아이폰 개발용 이미지
      <span class="note">{checks.cached ? "파일 5개가 PC에 있습니다. 연결할 때 아이폰이 서명을 확인합니다." : "아이폰에 화면 서비스가 없으면 화면을 열 때 GitHub에서 파일을 받습니다. 인터넷이 필요합니다."} 설치할 때 기기 칩 번호를 Apple에 보내 서명을 받습니다. USB 테더링 중에는 케이블을 그대로 두세요.</span></span>
      {#if !checks.cached}
        <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("image")}>미리 받기</button>
      {/if}
    </div>
    {#if !paired && !checks.receiver}
      <div class="row"><span class="grow">AirPlay 수신기 UxPlay · 선택
        <span class="note">페어링 없이 화면 미러링을 쓸 때 쓰는 수신기를 찾지 못했습니다. {checks.winget ? "WinGet에서 설치하면 관리자 허용이나 Bonjour 서비스가 필요할 수 있습니다." : "설치에 필요한 WinGet이 없어 Microsoft Store에서 앱 설치 관리자를 먼저 받아야 합니다."}</span></span>
        {#if checks.winget}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("receiver")}>WinGet으로 설치</button>
        {:else}
          <button class="btn" type="button" disabled={busy || !!waiting} onclick={() => setup("installer")}>앱 설치 관리자 받기</button>
        {/if}
      </div>
    {/if}
  {/if}
  <div class="row">
    <span class="grow" role="status">{message || (busy ? "연결에 필요한 항목을 확인하는 중입니다." : "설치 후 이 창에서 바로 계속할 수 있습니다.")}</span>
    {#if waiting}
      <button class="btn" type="button" onclick={() => { stop(); message = "설치 확인을 취소했습니다. 진행 중인 설치는 해당 창에서 취소하세요."; }}>확인 중지</button>
    {/if}
    <button class="btn" type="button" disabled={busy} onclick={() => check()}>다시 검사</button>
  </div>
</div>
