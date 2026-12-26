<script lang="ts">
  /** A button for what cannot be taken back: the first press asks, the second does it. Nothing comes in between. */
  let { label, ask, name, disabled = false, onclick }: { label: string; ask: string; name?: string; disabled?: boolean; onclick: () => void } = $props();
  let armed = $state(false);
  let timer = 0;
  const rest = () => { clearTimeout(timer); armed = false; };
  function press() {
    if (armed) { rest(); onclick(); return; }
    armed = true;
    timer = window.setTimeout(rest, 4000);
  }
</script>

<button class={["btn", { strong: armed }]} type="button" {disabled} aria-label={name ? `${name} ${armed ? ask : label}` : undefined} onclick={press} onblur={rest}>{armed ? ask : label}</button><span class="spoken" role="status">{armed ? ask : ""}</span>
