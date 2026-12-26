<script lang="ts">
  import { call, type TodayState } from "../lib/api";
  import { span } from "../look/cards";
  let { act, battery: b }: { act: (work: () => Promise<string | void>) => Promise<void>; battery: NonNullable<TodayState["battery"]> } = $props();
</script>

<p class="line"><span class="grow">전원</span><b>{b.charging ? "충전 중" : b.plugged ? "연결됨" : "배터리"}</b></p>
{#if b.minutesLeft}<p class="line"><span class="grow">{b.charging ? "다 찰 때까지" : "쓸 수 있는 시간"}</span><b>{span(b.minutesLeft * 60)}</b></p>{/if}
<div class="line"><button class="btn" type="button" onclick={() => act(async () => { await call("permissions.open", { id: "battery" }); })}>배터리 설정</button></div>

<style> .grow { flex: 1; } b { font-weight: 600; } </style>
