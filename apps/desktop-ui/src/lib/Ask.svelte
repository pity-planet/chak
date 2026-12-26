<script lang="ts">
  /** Asks the chosen AI about one document: first what would be sent and where, then the answer. */
  import { call, CommandError, type AiReady } from "./api";
  import { preview } from "./preview";

  let { paper, words, act }: { paper: number; words: string[]; act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  let order = $state("핵심을 다섯 줄로 요약해 줘");
  let ready = $state<AiReady | null>(null);
  let answer = $state<{ text: string; cut: boolean } | null>(null);
  let busy = $state(false);
  const prepare = () => act(async () => { answer = null; ready = await call("ai.prepare", { instruction: order, paper, words }); });
  /** The notes belong to 오늘, which may be off. Then it is switched on from here. */
  let off = $state(false);
  const keep = () => act(async () => {
    if (off) await call("modules.set", { id: "focus", enabled: true });
    off = false;
    try { await call("items.put", { kind: "note", id: null, body: { text: `AI가 쓴 글\n${answer?.text ?? ""}`.slice(0, 5000) } }); } catch (e) { off = e instanceof CommandError && e.code === "PermissionDenied"; throw e; }
  }, "메모로 남겼습니다.");
  const send = () => act(async () => {
    if (!ready) return;
    busy = true;
    try { answer = await call("ai.send", { ticket: ready.ticket }); } finally { busy = false; ready = null; }
  });
</script>

<div class="ask">
  <form onsubmit={(e) => { e.preventDefault(); void prepare(); }}><input type="text" bind:value={order} maxlength="500" aria-label="AI에게 시킬 일" /><button class="btn" type="submit" disabled={busy || !order.trim()}>AI에게 시키기…</button></form>
  {#if ready}
    <p>아래 글 {ready.characters.toLocaleString("ko-KR")}자를 <b>{ready.to}</b>에 보냅니다. {ready.outside ? `인터넷으로 전송되며, 요금은 최대 약 $${(ready.mostDollars ?? 0).toFixed(2)}입니다.` : "글은 이 컴퓨터 밖으로 나가지 않습니다."}
      {Object.keys(ready.masked).length ? `가린 개인정보: ${Object.entries(ready.masked).map(([k, n]) => `${k} ${n}`).join(", ")}.` : "가릴 개인정보를 찾지 못했습니다."} 이름처럼 자동으로 찾지 못한 개인정보가 있는지 확인하세요.</p>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0" aria-label="보낼 글" {@attach preview(ready.ticket)}>{ready.text}</pre>
    <div class="line"><button class="btn" type="button" data-esc disabled={busy} onclick={() => (ready = null)}>취소</button><button class="btn strong" type="button" disabled={busy} onclick={send}>{busy ? "답을 기다리는 중" : "보내기"}</button></div>
  {/if}
  {#if answer}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0" aria-label="AI의 답">{answer.text}</pre>
    <p class="dim">AI가 쓴 글이라 틀릴 수 있습니다.{answer.cut ? " 답이 너무 길어 중간에 끊겼습니다." : ""}</p>
    <div class="line"><button class="btn" type="button" onclick={keep}>{off ? "‘오늘’을 켜고 메모로 저장" : "메모로 저장"}</button></div>
  {/if}
</div>

<style>
  .ask { display: grid; gap: 8px; padding-top: 10px; border-top: 1px solid var(--line); }
  form, .line { display: flex; gap: 8px; }
  p { margin: 0; }
  input { flex: 1; }
  pre { max-height: 200px; margin: 0; padding: 10px; overflow: auto; border-radius: 14px; background: var(--entry); font: inherit; font-size: 13px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
</style>
