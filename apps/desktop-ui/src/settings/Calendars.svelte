<script lang="ts">
  /** Google Calendar and others, read from the private address they give out. The address is never shown again. */
  import { call, type TodayState } from "../lib/api";
  import Pix from "../look/Pix.svelte";
  import type { Act } from "./index";
  let { act, links, reload }: { act: Act; links: TodayState["schedule"]["links"]; reload: () => Promise<void> } = $props();
  let address = $state("");
  let busy = $state(false);
  const link = () => act(async () => {
    busy = true;
    try { await call("calendar.link", { address }); address = ""; await reload(); } finally { busy = false; }
  });
</script>

{#each links as l (l.id)}<div class="row"><span class="grow">{l.name}</span><button class="x" type="button" aria-label={`${l.name} 연결 해제`} title="연결 해제" onclick={() => act(async () => { await call("calendar.unlink", { id: l.id }); await reload(); })}><Pix name="close" size={11} /></button></div>{/each}
<div class="row google"><span class="grow">구글 캘린더<span class="note">구글 캘린더 설정의 내 캘린더 › 캘린더 통합에서 iCal 형식의 비공개 주소를 복사하세요. 네이버, Outlook, iCloud의 iCal 주소도 됩니다</span></span>
  <form onsubmit={(e) => { e.preventDefault(); void link(); }}><input type="password" autocomplete="off" spellcheck="false" bind:value={address} maxlength="2000" placeholder="iCal 형식의 비공개 주소" aria-label="iCal 형식의 비공개 주소" /><button class="btn" type="submit" disabled={busy || !address.trim()}>{busy ? "읽는 중" : "연결"}</button></form></div>

<style> .google { flex-wrap: wrap; gap: 8px; } .google .grow { min-width: 200px; } form { display: flex; flex: 1; gap: 6px; min-width: 260px; } input { flex: 1; min-width: 0; } </style>
