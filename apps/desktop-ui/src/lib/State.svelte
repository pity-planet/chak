<script lang="ts">
  /** Status is always a shape plus words, never colour alone. */
  let { tone, text }: { tone: "good" | "wait" | "bad" | "off"; text: string } = $props();
  const mark = { good: "●", wait: "◐", bad: "▲", off: "○" } as const;
</script>

<span class={tone}><b aria-hidden="true">{mark[tone]}</b> {text}</span>

<style>
  span {
    flex: none;
    font-size: 12px;
    white-space: nowrap;
  }
  .good { color: var(--good); }
  .wait { color: var(--wait); }
  .bad { color: var(--bad); }
  .off { color: var(--dim); }
</style>
