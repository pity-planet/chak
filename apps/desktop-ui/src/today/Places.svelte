<script lang="ts">
  /** A pop-up list of cities, for a clock or a date that belongs to another place. */
  import { cityOf, KNOWN, OTHERS } from "./cities";
  let { value = "", none, label, onpick }: { value?: string; none: string; label: string; onpick: (zone: string) => void } = $props();
</script>

<select class="btn" aria-label={label} {value} onchange={(e) => { const z = e.currentTarget.value; e.currentTarget.value = value; onpick(z); }}>
  <option value="">{none}</option>{#each KNOWN as z (z)}<option value={z}>{cityOf(z)}</option>{/each}
  <optgroup label="다른 곳">{#each OTHERS as z (z)}<option value={z}>{cityOf(z)}</option>{/each}</optgroup>
</select>
