<script lang="ts">
  /** Fingers on the trackpad, shown as they move. Nothing of it is a setting of macOS. */
  import { onMount } from "svelte";
  import { call, subscribe, type Gestures } from "./lib/api";
  import Switch from "./lib/Switch.svelte";
  import Pad from "./look/Pad.svelte";
  import PadCorners from "./look/PadCorners.svelte";
  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let g = $state<Gestures | null>(null);
  const mac = navigator.userAgent.includes("Mac");
  /** Windows does something of its own with three fingers. The person can turn that off while this page is open. */
  let taken = $state(false);
  const ask = () => { if (!mac && !document.hidden) void call("gestures.taken", {}).then((v) => (taken = v), () => {}); };
  /** Without this right macOS lets nothing listen; once it is given everything begins by itself. Windows asks for none. */
  let allowed = $state(true);
  const look = () => void call("capabilities.snapshot", {}).then((all) => (allowed = !mac || all.some((c) => c.id === "accessibility" && c.state === "available")), () => {});
  onMount(() => {
    void call("gestures.get", {}).then((v) => (g = v), () => {});
    look();
    ask();
    const every = setInterval(ask, 2000);
    const stop = subscribe((e) => { if (e.type === "access.changed") look(); }, look);
    return () => { clearInterval(every); void stop.then((off) => off()); };
  });
  const set = (change: Partial<Gestures>) => act(async () => { if (g) g = await call("gestures.set", { ...g, ...change }); });
</script>

{#if g}
  <div class="row"><span class="grow">트랙패드 사용<span class="note" id="why-pad">꺼도 옆 패널, 화면 가장자리, Slide Over는 그대로 작동합니다</span></span><Switch checked={g.on} label="트랙패드 사용" describedby="why-pad" onchange={(on) => set({ on })} /></div>
  {#if g.on}
  {#if !allowed}<div class="row"><span class="grow" role="status">손쉬운 사용 권한이 필요합니다</span><button class="btn strong" type="button" aria-label="손쉬운 사용 허용하기" onclick={() => act(async () => { await call("permissions.open", { id: "accessibility" }); })}>허용</button></div>{/if}
  {#if taken && g.aside}<div class="row"><span class="grow" role="status">Windows의 세 손가락 동작을 끄는 것이 좋습니다<span class="note">켜져 있으면 앱을 바꿀 때 Windows의 창 전환도 함께 일어납니다. ‘세 손가락 제스처’에서 왼쪽과 오른쪽을 ‘없음’으로 고르세요</span></span><button class="btn strong" type="button" onclick={() => act(async () => { await call("permissions.open", { id: "touchpad" }); })}>설정 열기</button></div>{/if}
  {#if !mac}<div class="row"><span class="grow">세 손가락으로 옆으로 쓸기<span class="note" id="why-aside">Slide Over에 담아 둔 앱을 차례로 바꿉니다</span></span><Switch checked={g.aside} label="세 손가락으로 옆으로 쓸기" describedby="why-aside" onchange={(aside) => set({ aside })} /></div>{/if}
  <div class="row two">
    <div><Pad of="outside" /><p><span class="grow">트랙패드 바깥에서 안으로 쓸기</span><Switch checked={g.outside} label="트랙패드 바깥에서 안으로 쓸기, 두세 손가락으로 Slide Over 열기" onchange={(outside) => set({ outside })} /></p></div>
    <div><Pad of="down" /><p><span class="grow">세 손가락으로 쓸어내리기{#if !mac}<span class="note">Windows의 세 손가락 동작과 겹치니, 쓰려면 Windows 터치패드 설정에서 그 동작을 끄세요</span>{/if}</span><Switch checked={g.down} label="세 손가락으로 쓸어내리기, 알림 센터 열기" onchange={(down) => set({ down })} /></p></div>
    <div class="wide"><Pad of="sides" /><p><span class="grow">트랙패드 가장자리 따라 밀기<span class="note">왼쪽은 밝기, 오른쪽은 음량</span></span><Switch checked={g.sides} label="패드 옆면을 한 손가락으로 따라 밀기, 왼쪽은 밝기, 오른쪽은 음량" onchange={(sides) => set({ sides })} /></p></div>
  </div>
  <PadCorners {act} />
  {/if}
{/if}

<style> .two { display: grid; gap: 10px; padding: 12px; } .two > div { display: grid; gap: 8px; min-width: 0; } p { display: flex; align-items: center; gap: 8px; } .grow { flex: 1; min-width: 0; } @media (min-width: 560px) { .two { grid-template-columns: 1fr 1fr; } .wide { grid-column: 1 / -1; } } </style>
