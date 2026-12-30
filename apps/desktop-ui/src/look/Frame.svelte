<script lang="ts">
  /** The three buttons of a window on Windows, on the page itself: a title bar of the system would cut its light off. */
  import { call } from "../lib/api";
</script>

<div class="frame">
  <button type="button" aria-label="최소화" title="최소화" onclick={() => void call("surface.minimize", {}).catch(() => {})}><svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" /></svg></button>
  <button type="button" aria-label="최대화 또는 이전 크기로" title="최대화 또는 이전 크기로" onclick={() => void call("surface.grow", {}).catch(() => {})}><svg viewBox="0 0 10 10" aria-hidden="true"><path d="M.5 .5h9v9h-9z" /></svg></button>
  <button class="close" type="button" aria-label="닫기" title="닫기" onclick={() => void call("surface.hide", {}).catch(() => {})}><svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" /></svg></button>
</div>

<style>
  .frame { position: fixed; z-index: 70; top: 0; right: 0; display: flex; }
  button { display: grid; place-items: center; width: 46px; height: 34px; padding: 0; border: 0; border-radius: var(--corner); background: none; color: var(--text); transition: background-color var(--press); }
  button:hover { background: var(--hover); } button:focus-visible { outline-offset: -3px; }
  .close:hover { background: #c42b1c; color: #fff; }
  svg { width: 10px; height: 10px; overflow: visible; } path { fill: none; stroke: currentColor; stroke-width: 1; }
</style>
