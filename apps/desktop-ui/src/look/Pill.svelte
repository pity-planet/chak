<script lang="ts">
  /** The one bright control: a pill of dots that swells into the menu. */
  let { label, open, onclick }: { label: string; open: boolean; onclick: () => void } = $props();
</script>

<button type="button" aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} {onclick}><i aria-hidden="true"></i></button>

<style>
  button { width: 116px; height: 48px; display: grid; place-items: center; border: 0; border-radius: 24px; background: var(--l5, var(--pill)); box-shadow: 0 0 0 3px color-mix(in srgb, var(--l5, var(--pill)), transparent 72%); transition: transform var(--press); }
  button:active { transform: scale(0.96); } button:hover { filter: brightness(1.04); }
  i { width: 58px; height: 24px; background: radial-gradient(circle, #16180a 1.05px, transparent 1.5px) 0 0 / 4px 4px; mask: radial-gradient(50% 50%, #000 55%, transparent); }
  :global(:root:not([data-palette="neutral"])[data-palette]) button { border-radius: 0; background: var(--pill); box-shadow: none; } :global(:root:not([data-palette="neutral"])[data-palette]) i { background: radial-gradient(circle, var(--on-selected) 1.05px, transparent 1.5px) 0 0 / 4px 4px; mask: none; } :global(:root[data-palette="pixel"]) i { background-image: radial-gradient(circle, var(--text) 1.05px, transparent 1.5px); }
</style>
