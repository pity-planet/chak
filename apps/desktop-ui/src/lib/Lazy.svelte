<script lang="ts" generics="P extends Record<string, unknown>">
  /** A page whose code is read when it is first wanted, so that every window opens with little. */
  import type { Component } from "svelte";
  let { load, props }: { load: () => Promise<{ default: Component<P> }>; props: P } = $props();
</script>

{#await load() then m}<m.default {...props} />{/await}
