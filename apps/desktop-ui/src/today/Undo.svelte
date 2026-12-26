<script lang="ts">
  /** Takes back what was just taken away. The same in every list. */
  import { call } from "../lib/api";
  let { ids = $bindable(), act }: { ids: string[]; act: (work: () => Promise<string | void>) => Promise<void> } = $props();
</script>

{#if ids.length}<button class="btn" type="button" onclick={() => act(async () => { for (const id of ids) await call("items.restore", { id }); ids = []; })}>삭제 취소</button>{/if}
