<script lang="ts">
  /** The trackpad on a page of its own. */
  import Gestures from "../Gestures.svelte";
  import type { Act } from "./index";
  let { act }: { act: Act } = $props();
</script>

<div class="group"><Gestures {act} /></div>
