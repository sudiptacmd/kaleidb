<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ChevronRight } from 'lucide-svelte';
  import { formatShortcut } from '../state/commands.svelte';
  import type { MenuItem } from './types';
  import { portal } from './portal';

  let { x, y, items, onClose, minWidth = 200 }: { x: number; y: number; items: MenuItem[]; onClose: () => void; minWidth?: number } = $props();

  let el = $state<HTMLDivElement>();
  let pos = $state({ x: -9999, y: -9999 });
  let active = $state(-1);
  let sub = $state<{ index: number; top: number } | null>(null);
  let subEl = $state<HTMLDivElement>();
  let subLeft = $state(true);

  onMount(() => {
    pos = { x, y };
    tick().then(() => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      pos = { x: Math.max(4, Math.min(x, innerWidth - r.width - 4)), y: Math.max(4, Math.min(y, innerHeight - r.height - 4)) };
      el.focus({ preventScroll: true });
    });
    const down = (e: PointerEvent) => { if (!el?.contains(e.target as Node) && !subEl?.contains(e.target as Node)) onClose(); };
    const blur = () => onClose();
    addEventListener('pointerdown', down, true);
    addEventListener('blur', blur);
    addEventListener('resize', blur);
    return () => {
      removeEventListener('pointerdown', down, true);
      removeEventListener('blur', blur);
      removeEventListener('resize', blur);
    };
  });

  function run(it: MenuItem) {
    if (it.disabled || it.separator) return;
    if (it.children) return;
    onClose();
    it.run?.();
  }

  function openSub(i: number, e: Element) {
    const it = items[i];
    if (!it.children || it.disabled) { sub = null; return; }
    const r = (e as HTMLElement).getBoundingClientRect();
    subLeft = r.right + 220 > innerWidth;
    sub = { index: i, top: r.top - 4 };
  }

  function move(d: number) {
    let i = active;
    for (let n = 0; n < items.length; n++) {
      i = (i + d + items.length) % items.length;
      if (!items[i].separator && !items[i].disabled) { active = i; return; }
    }
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
    else if (e.key === 'ArrowRight' && items[active]?.children) {
      e.preventDefault();
      const node = el?.querySelectorAll<HTMLElement>('[data-mi]')[active];
      if (node) openSub(active, node);
    } else if (e.key === 'ArrowLeft') { sub = null; }
    else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); const it = items[active]; if (it) run(it); }
  }
</script>

<div class="menu popover" use:portal bind:this={el} tabindex="-1" role="menu" style:left="{pos.x}px" style:top="{pos.y}px" style:min-width="{minWidth}px" onkeydown={onkey} oncontextmenu={(e) => e.preventDefault()}>
  {#each items as it, i}
    {#if it.separator}
      <hr class="divider" />
    {:else}
      <button
        type="button" role="menuitem" data-mi
        class="item" class:danger={it.danger} class:active={active === i || sub?.index === i}
        disabled={it.disabled}
        onpointerenter={(e) => { active = i; openSub(i, e.currentTarget); }}
        onclick={() => run(it)}
      >
        <span class="ic">{#if it.icon}{@const Icon = it.icon}<Icon size={14} strokeWidth={1.75} />{/if}</span>
        <span class="lbl">{it.label}</span>
        {#if it.children}
          <ChevronRight size={13} />
        {:else if it.shortcut}
          <span class="sc">{#each formatShortcut(it.shortcut) as k}<kbd>{k}</kbd>{/each}</span>
        {:else if it.hint}
          <span class="hint">{it.hint}</span>
        {/if}
      </button>
    {/if}
  {/each}
</div>

{#if sub && items[sub.index]?.children}
  <div class="menu popover sub" use:portal bind:this={subEl} role="menu" style:top="{sub.top}px" style:left={subLeft ? 'auto' : `${pos.x + (el?.offsetWidth ?? 200) - 2}px`} style:right={subLeft ? `${innerWidth - pos.x - 2}px` : 'auto'}>
    {#each items[sub.index].children! as it}
      {#if it.separator}<hr class="divider" />{:else}
        <button type="button" role="menuitem" class="item" class:danger={it.danger} disabled={it.disabled} onclick={() => run(it)}>
          <span class="ic">{#if it.icon}{@const Icon = it.icon}<Icon size={14} strokeWidth={1.75} />{/if}</span>
          <span class="lbl">{it.label}</span>
          {#if it.hint}<span class="hint">{it.hint}</span>{/if}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .menu { position: fixed; z-index: 1000; padding: 4px; outline: none; max-height: calc(100vh - 8px); overflow: auto; animation: pop var(--dur) var(--ease); }
  .sub { min-width: 180px; }
  @keyframes pop { from { opacity: 0; transform: translateY(-2px); } }
  .item {
    display: flex; align-items: center; gap: 8px; width: 100%; height: 28px; padding: 0 8px; border: 0; border-radius: var(--r-sm);
    background: transparent; color: var(--text); text-align: left; cursor: pointer; font-size: var(--fs);
  }
  .item.active { background: var(--hover); }
  .item:disabled { opacity: 0.4; cursor: default; }
  .item.danger { color: var(--danger); }
  .item.danger.active { background: var(--danger-soft); }
  .ic { width: 14px; display: inline-flex; color: var(--muted); flex: none; }
  .danger .ic { color: inherit; }
  .lbl { flex: 1; white-space: nowrap; }
  .sc { display: inline-flex; gap: 2px; margin-left: 16px; }
  .hint { color: var(--faint); font-size: var(--fs-sm); margin-left: 16px; }
</style>
