<script lang="ts">
  /** Connects a list of the Mac, says when the Mac refuses it, and lets go of it again. */
  import { call, type Link2Mac } from "../lib/api";
  let { what, state, act }: { what: "calendar" | "reminders"; state: Link2Mac; act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  const name = $derived(what === "calendar" ? "맥 캘린더" : "미리 알림");
  const set = (on: boolean) => act(async () => { await call("agenda.connect", { what, on }); });
</script>

{#if state === "off"}<button class="btn" type="button" data-connect={what} aria-label={`${name} 연결`} onclick={() => set(true)}>연결</button>
{:else if state === "asking"}<span class="dim" role="status">macOS에서 접근을 허용해 주세요</span>
{:else if state === "refused"}<span class="no" role="status">접근이 허용되지 않았습니다</span><button class="btn strong" type="button" aria-label={`${name} 허용하기`} onclick={() => act(async () => { await call("permissions.open", { id: what }); })}>허용</button><button class="btn" type="button" aria-label={`${name} 연결 취소`} onclick={() => set(false)}>취소</button>
{:else if state === "on"}<button class="btn" type="button" aria-label={`${name} 연결 해제`} onclick={() => set(false)}>연결 해제</button>{/if}

<style> .no { color: var(--wait); } </style>
