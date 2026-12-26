<script lang="ts">
  let { checked, disabled = false, label, describedby, onchange }: {
    checked: boolean;
    disabled?: boolean;
    label: string;
    describedby?: string;
    onchange: (next: boolean) => void;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  aria-describedby={describedby}
  {disabled}
  onclick={() => onchange(!checked)}
>
  <i></i>
</button>

<style>
  button { flex: none; position: relative; width: 44px; height: 28px; padding: 0; border: 0; border-radius: 14px; background: none; }
  /* The groove. Switched on, the light comes in with the knob. */
  button::before { content: ""; position: absolute; inset: 2px 0; border-radius: 12px; background: linear-gradient(90deg, var(--l3, #4d5a70), var(--heart, var(--l5, #dfe8f7)) 88%) no-repeat 0 0 / 0% 100%, color-mix(in srgb, var(--text), transparent 52%); transition: background-size 260ms var(--go); }
  [aria-checked="true"]::before { background-size: 100% 100%, auto; }
  /* The knob stretches on its way, as every mark does. */
  i { position: absolute; top: 5px; left: 3px; width: 18px; height: 18px; border-radius: 9px; background: #fff; box-shadow: 0 1px 3px #0007; transition: left 260ms cubic-bezier(0.3, 1.2, 0.4, 1), width 260ms var(--go); }
  [aria-checked="true"] i { left: 23px; }
  button:active:not(:disabled) i { width: 23px; } [aria-checked="true"]:active:not(:disabled) i { left: 18px; }
  button:disabled { opacity: 0.45; }
  :global(:root:not([data-palette="neutral"])[data-palette]) button::before, :global(:root[data-contrast="high"]) button::before { background: linear-gradient(var(--selected) 0 0) no-repeat 0 0 / 0% 100%, color-mix(in srgb, var(--text), transparent 74%); } :global(:root:not([data-palette="neutral"])[data-palette]) [aria-checked="true"]::before, :global(:root[data-contrast="high"]) [aria-checked="true"]::before { background-size: 100% 100%, auto; }
  :global(:root:not([data-palette="neutral"])[data-palette]) [aria-checked="true"] i, :global(:root[data-contrast="high"]) [aria-checked="true"] i { background: var(--on-selected); }
</style>
