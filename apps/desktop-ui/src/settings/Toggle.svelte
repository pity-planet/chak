<script lang="ts">
  /** One line with a switch. A small picture shows what it does; `why` is for whoever rests on it. */
  import Switch from "../lib/Switch.svelte";
  import Mini, { type Scene } from "../look/Mini.svelte";
  let { of, name, why, note, checked, disabled = false, onchange }: { of?: Scene; name: string; why?: string; note?: string; checked: boolean; disabled?: boolean; onchange: (on: boolean) => void } = $props();
  const id = $props.id();
</script>

<div class="row">{#if of}<Mini {of} />{/if}<span class="grow">{name}{#if note}<span class="note" {id}>{note}</span>{:else if why}<span class="why" {id}>{why}</span>{/if}</span><Switch {checked} {disabled} label={name} {...why || note ? { describedby: id } : {}} {onchange} /></div>
