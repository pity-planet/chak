<script lang="ts" module>
  import { call } from "./api";
  /** Icons come from the installed apps at run time and live only in memory. */
  const cache = new Map<string, Promise<string | null>>();
  const load = (id: string) => {
    let hit = cache.get(id);
    if (!hit) {
      hit = call("apps.icon", { id }).then((b) => `data:image/png;base64,${b}`, () => null);
      cache.set(id, hit);
    }
    return hit;
  };
</script>

<script lang="ts">
  let { id, name, size = 24 }: { id: string; name: string; size?: number } = $props();
</script>

<span style:width={`${size}px`} style:height={`${size}px`} aria-hidden="true">
  {#await load(id) then src}
    {#if src}<img {src} alt="" draggable="false" />{:else}<b>{name.slice(0, 1)}</b>{/if}
  {/await}
</span>

<style>
  span { flex: none; display: grid; place-items: center; }
  img { width: 100%; height: 100%; }
  b { width: 100%; height: 100%; display: grid; place-items: center; border-radius: 6px; background: var(--hover); font-weight: 500; }
</style>
