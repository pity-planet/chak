<script lang="ts">
  /** Backspace in the Finder: what it does, a place to try it, and when it keeps out. */
  import { onMount } from "svelte";
  import { call, subscribe } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import { FILES, type Act } from "./index";
  let { act }: { act: Act } = $props();
  let active = $state(true);
  let sample = $state<{ of: number; here: number } | null>(null);
  let outcome = $state("");
  const LEFT: Record<string, string> = {
    not_file_list: "파일 목록이 아니어서 Backspace가 원래대로 입력되었습니다.",
    no_selection: "선택한 파일이 없어 Backspace가 원래대로 입력되었습니다.",
    unknown_items: "선택한 파일을 확인하지 못해 옮기지 않았습니다.",
    in_trash: "이미 휴지통에 있는 파일이라 옮기지 않았습니다.",
    no_trash: "외장·네트워크 드라이브의 파일은 옮기지 않습니다.",
    cloud: "클라우드 폴더의 파일은 옮기지 않습니다.",
    no_command: "지금은 이 파일을 휴지통으로 옮길 수 없습니다.",
    changed: "그사이 선택한 파일이 바뀌어 옮기지 않았습니다.",
  };
  function describe(p: Record<string, unknown>): string {
    if (p["result"] === "moved") return `${p["count"]}개를 휴지통으로 옮겼습니다. ${FILES}의 실행 취소로 되돌릴 수 있습니다.`;
    if (p["result"] === "unconfirmed") return `${p["count"]}개를 아직 옮기지 못했습니다. ${FILES}에 확인 창이 떠 있는지 보세요.`;
    if (p["result"] === "stopped") return "응답이 늦어 이 기능이 중단되었습니다. 스위치를 껐다가 다시 켜세요.";
    return LEFT[String(p["reason"])] ?? "파일을 옮기지 않았습니다.";
  }
  onMount(() => {
    const load = () => void call("keys.status", {}).then((k) => (active = k.active), () => {});
    load();
    const stop = subscribe(({ type, payload }) => { if (type === "keys.outcome") outcome = describe((payload ?? {}) as Record<string, unknown>); else if (type === "access.changed") load(); }, load);
    return () => void stop.then((f) => f());
  });
</script>

<div class="throw" aria-hidden="true"><span><Pix name="notes" size={34} /></span><kbd>⌫</kbd><i></i><span><Pix name="drop" size={34} /></span></div>
<div class="group">
  {#if !active}<div class="row"><span class="grow" role="status">손쉬운 사용 권한이 필요합니다</span><button class="btn strong" type="button" aria-label="손쉬운 사용 허용하기" onclick={() => act(() => call("permissions.open", { id: "accessibility" }))}>허용</button></div>{/if}
  <div class="row"><span class="grow">연습하기<span class="why">지워도 되는 파일 3개가 든 폴더를 엽니다.</span></span>
    {#if sample}<span class="dim" role="status">{sample.here}/{sample.of}개 남음</span><button class="btn" type="button" onclick={() => act(async () => { sample = await call("keys.sample_state", {}); })}>확인</button>{/if}
    <button class="btn" type="button" onclick={() => act(async () => { await call("keys.sample", {}); sample = await call("keys.sample_state", {}); })}>폴더 열기</button></div>
  {#if outcome}<div class="row"><span class="grow note" role="status">{outcome}</span></div>{/if}
  <details class="row"><summary>옮기지 않는 경우</summary><p class="note">파일 이름을 바꾸거나 검색할 때, 대화상자·바탕화면·휴지통에서, 외장·네트워크·클라우드 폴더에서, 다른 키와 함께 누르거나 길게 누를 때</p></details>
</div>

<style>
  .throw { display: flex; align-items: center; justify-content: center; gap: 22px; height: 116px; margin-bottom: 10px; border-radius: 20px; background: var(--surface); } .throw kbd { min-width: 44px; padding: 9px 12px; border-radius: 12px; background: color-mix(in srgb, var(--text), transparent 90%); font: inherit; font-size: 19px; text-align: center; } .throw i { width: 34px; height: 2px; background: currentColor; opacity: 0.5; }
  details summary { flex: 1; } details[open] { display: block; }
</style>
