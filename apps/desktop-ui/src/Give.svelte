<script lang="ts">
  import { onMount } from "svelte";
  import { airSearch } from "./lib/airdrop";
  import { call, type AirDrop } from "./lib/api";

  let { folder = false, found, close }: { folder?: boolean; found?: { turn: number; at: number }; close: () => void } = $props();
  let around = $state.raw<AirDrop["around"]>([]);
  let message = $state("에어드롭 켜는 중…");
  let timer: ReturnType<typeof setTimeout>;
  let stopped = false, sending = false;

  function finish(text: string) {
    if (stopped) return;
    message = text;
    around = [];
    timer = setTimeout(close, 3000);
  }
  async function send(at: string) {
    if (sending) return;
    sending = true;
    clearTimeout(timer);
    around = [];
    message = "보내는 중…";
    try {
      await call("airdrop.give", { at, ...(found ? { found } : {}) });
      finish("보냈습니다.");
    } catch (e) { finish(e instanceof Error ? e.message : "보내지 못했습니다."); }
  }
  onMount(() => {
    let began = 0;
    const start = Date.now();
    async function look(first: boolean) {
      try {
        if (folder) return finish("폴더는 아직 보낼 수 없습니다. ZIP으로 압축해 주세요.");
        const air = await call("airdrop.get", {});
        if (stopped || sending) return;
        const next = airSearch(air, first, began ? Date.now() - began : 0);
        if (next === "setup") {
          message = "아이폰 설정에서 에어드롭을 먼저 준비하세요.";
          timer = setTimeout(() => void call("surface.show", { page: "iphone" }).then(close, () => finish("아이폰 설정을 열지 못했습니다.")), 1200);
          return;
        }
        if (next === "failed") return finish("에어드롭을 켜지 못했습니다. Wi-Fi 연결을 확인하세요.");
        if (next === "start") {
          await call("airdrop.air", { on: true });
          if (stopped) return;
        } else if (next === "wait") {
          around = [];
          message = "에어드롭 켜는 중…";
          if (Date.now() - start > 110000) return finish("에어드롭 연결을 확인하세요.");
        } else {
          began ||= Date.now();
          around = air.around;
          message = around.length ? "받을 기기를 선택하세요." : "가까운 기기를 찾는 중…";
          if (next === "done") {
            if (!around.length) finish("가까운 기기를 찾지 못했습니다.");
            return;
          }
        }
        timer = setTimeout(() => void look(false), 750);
      } catch (e) { if (!sending) finish(e instanceof Error ? e.message : "기기를 찾지 못했습니다."); }
    }
    void look(true);
    return () => { stopped = true; clearTimeout(timer); };
  });
</script>

<div class="give">
  <strong>에어드롭으로 보내기</strong>
  <span role="status">{message}</span>
  {#each around as p (p.at)}<button class="btn" type="button" onclick={() => send(p.at)}>{p.name}</button>{/each}
  <button class="btn" type="button" onclick={close}>닫기</button>
</div>

<style>
  .give { position: absolute; inset: 0; z-index: 2; margin: auto; width: 264px; height: fit-content; max-height: 86%; overflow: auto; display: grid; gap: 10px; padding: 18px; border-radius: 22px; background: #18191d; color: white; text-align: center; }
  span { font-size: 13px; }
  button { background: #ffffff18; color: inherit; border-radius: 12px; padding: 8px; overflow-wrap: anywhere; }
  button:hover { background: #ffffff32; }
</style>
