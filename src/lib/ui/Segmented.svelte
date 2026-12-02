<script lang="ts" generics="T extends string">
  import type { IconComponent } from './types';

  let {
    options, value = $bindable(), label, size = 'md', onchange,
  }: {
    options: { value: T; label: string; icon?: IconComponent; hint?: string }[];
    value: T; label?: string; size?: 'sm' | 'md'; onchange?: (v: T) => void;
  } = $props();

  function pick(v: T) {
    value = v;
    onchange?.(v);
  }
  function key(e: KeyboardEvent) {
    const i = options.findIndex((o) => o.value === value);
    const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    pick(options[(i + d + options.length) % options.length].value);
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
  }
</script>

<div class="seg {size}" role="radiogroup" aria-label={label} tabindex="-1" onkeydown={key}>
  {#each options as o (o.value)}
    {@const on = o.value === value}
    <button
      type="button" role="radio" aria-checked={on} tabindex={on ? 0 : -1} class:on title={o.hint}
      onclick={() => pick(o.value)}
    >
      {#if o.icon}<o.icon size={13} strokeWidth={1.75} />{/if}{o.label}
    </button>
  {/each}
</div>

<style>
  .seg { display: inline-flex; padding: 2px; gap: 2px; background: var(--surface-1); border: 1px solid var(--line-strong); border-radius: var(--r); }
  button {
    display: inline-flex; align-items: center; justify-content: center; gap: 5px; border: 0; cursor: pointer;
    background: transparent; color: var(--text-2); border-radius: var(--r-sm); padding: 0 10px; height: 22px;
    font-size: var(--fs-sm);
    transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease);
  }
  .md button { height: 24px; }
  button:hover { color: var(--text); }
  button:active { transform: scale(0.97); }
  button.on { background: var(--hover); color: var(--text); font-weight: 500; box-shadow: 0 0 0 1px var(--line-strong); }
</style>
