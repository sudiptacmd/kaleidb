<script lang="ts" generics="T extends string | number">
  import { ChevronDown } from 'lucide-svelte';

  let {
    options, value = $bindable(), label, size = 'md', disabled = false, onchange, width,
  }: {
    options: { value: T; label: string }[]; value: T; label?: string; size?: 'sm' | 'md' | 'lg';
    disabled?: boolean; onchange?: (v: T) => void; width?: string;
  } = $props();

  function change(e: Event) {
    const raw = (e.currentTarget as HTMLSelectElement).value;
    const opt = options.find((o) => String(o.value) === raw);
    if (!opt) return;
    value = opt.value;
    onchange?.(opt.value);
  }
</script>

<span class="sel {size}" style:width>
  <select aria-label={label} {disabled} value={String(value)} onchange={change}>
    {#each options as o (o.value)}<option value={String(o.value)}>{o.label}</option>{/each}
  </select>
  <ChevronDown size={13} strokeWidth={1.75} />
</span>

<style>
  .sel { position: relative; display: inline-flex; align-items: center; min-width: 0; }
  select {
    appearance: none; width: 100%; height: var(--h-control); padding: 0 26px 0 9px; border-radius: var(--r);
    border: 1px solid var(--line-strong); background: var(--surface-1); color: var(--text); cursor: pointer; outline: none;
    text-overflow: ellipsis;
    transition: border-color var(--dur-fast) var(--ease), box-shadow var(--dur-fast) var(--ease);
  }
  .lg select { height: var(--h-control-lg); }
  .sm select { height: 24px; font-size: var(--fs-sm); padding-left: 7px; }
  select:hover { border-color: var(--muted); }
  select:focus-visible { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); outline: none; }
  select:disabled { opacity: 0.5; cursor: default; }
  option { background: var(--surface-3); color: var(--text); }
  .sel :global(svg) { position: absolute; right: 8px; pointer-events: none; color: var(--muted); }
</style>
