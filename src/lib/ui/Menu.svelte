<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Check } from 'lucide-svelte';
  import { formatShortcut } from '../state/commands.svelte';
  import type { MenuItem } from './types';

  let {
    items, x = 0, y = 0, anchor, onclose, align = 'start',
  }: {
    items: MenuItem[]; x?: number; y?: number;
    /** When set, the menu opens under this element instead of at the point. */
    anchor?: HTMLElement | null; onclose: () => void; align?: 'start' | 'end';
  } = $props();

  let el = $state<HTMLDivElement>();
  let pos = $state({ left: -9999, top: -9999 });
  let active = $state(-1);
  let ready = $state(false);

  const actionable = $derived(items.map((it, i) => (!it.separator && !it.disabled ? i : -1)).filter((i) => i >= 0));

  onMount(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    const down = (e: PointerEvent) => { if (el && !el.contains(e.target as Node)) onclose(); };
    const blur = () => onclose();
    addEventListener('pointerdown', down, true);
    addEventListener('blur', blur);
    addEventListener('resize', blur);
    tick().then(() => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      let left = x, top = y;
      if (anchor) {
        const a = anchor.getBoundingClientRect();
        left = align === 'end' ? a.right - r.width : a.left;
        top = a.bottom + 4;
        if (top + r.height > innerHeight - 8) top = a.top - r.height - 4;
      }
      pos = {
        left: Math.max(8, Math.min(left, innerWidth - r.width - 8)),
        top: Math.max(8, Math.min(top, innerHeight - r.height - 8)),
      };
      ready = true;
      el.focus();
    });
    return () => {
      removeEventListener('pointerdown', down, true);
      removeEventListener('blur', blur);
      removeEventListener('resize', blur);
      if (returnTo?.isConnected) returnTo.focus();
    };
  });

  function move(d: number) {
    if (!actionable.length) return;
    const cur = actionable.indexOf(active);
    active = actionable[cur < 0 ? (d > 0 ? 0 : actionable.length - 1) : (cur + d + actionable.length) % actionable.length];
    el?.querySelector<HTMLElement>(`[data-i="${active}"]`)?.scrollIntoView({ block: 'nearest' });
  }
  function run(i: number) {
    const it = items[i];
    if (!it || it.disabled || it.separator) return;
    onclose();
    it.run?.();
  }
  function onkeydown(e: KeyboardEvent) {
    switch (e.key) {
      case 'ArrowDown': e.preventDefault(); move(1); break;
      case 'ArrowUp': e.preventDefault(); move(-1); break;
      case 'Home': e.preventDefault(); active = actionable[0] ?? -1; break;
      case 'End': e.preventDefault(); active = actionable.at(-1) ?? -1; break;
      case 'Enter': case ' ': e.preventDefault(); if (active >= 0) run(active); break;
      case 'Escape': e.preventDefault(); e.stopPropagation(); onclose(); break;
      case 'Tab': e.preventDefault(); onclose(); break;
      default:
        if (e.key.length === 1 && !e.metaKey && !e.ctrlKey) {
          const k = e.key.toLowerCase();
          const hit = actionable.find((i) => items[i].label?.toLowerCase().startsWith(k));
          if (hit !== undefined) active = hit;
        }
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  bind:this={el} class="menu popover" class:ready role="menu" tabindex="0" {onkeydown}
  style:left="{pos.left}px" style:top="{pos.top}px" oncontextmenu={(e) => e.preventDefault()}
>
  {#each items as it, i}
    {#if it.separator}
      <hr class="divider" />
    {:else}
      <button
        type="button" role="menuitem" data-i={i} class:danger={it.danger} class:active={active === i}
        disabled={it.disabled} tabindex="-1"
        onpointermove={() => { if (!it.disabled) active = i; }} onclick={() => run(i)}
      >
        <span class="ico">
          {#if it.checked}<Check size={13} strokeWidth={2} />{:else if it.icon}<it.icon size={14} strokeWidth={1.75} />{/if}
        </span>
        <span class="lbl">{it.label}</span>
        {#if it.shortcut}<span class="sc">{#each formatShortcut(it.shortcut) as k}<kbd>{k}</kbd>{/each}</span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed; z-index: 700; min-width: 190px; max-width: 320px; max-height: calc(100vh - 16px); overflow: auto;
    padding: 4px; outline: none; opacity: 0; transform: translateY(-2px);
  }
  .menu.ready { opacity: 1; transform: none; transition: opacity var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease); }
  button {
    display: flex; align-items: center; gap: 8px; width: 100%; height: 28px; padding: 0 8px; border: 0; border-radius: var(--r-sm);
    background: transparent; color: var(--text); text-align: left; cursor: pointer; white-space: nowrap;
  }
  button.active { background: var(--hover); }
  button:disabled { color: var(--faint); cursor: default; }
  button.danger { color: var(--danger); }
  button.danger.active { background: var(--danger-soft); }
  .ico { width: 14px; display: inline-flex; color: var(--muted); flex: none; }
  .danger .ico { color: inherit; }
  .lbl { flex: 1; overflow: hidden; text-overflow: ellipsis; }
  .sc { display: inline-flex; gap: 2px; margin-left: 12px; }
  hr { margin: 4px 2px; }
</style>
