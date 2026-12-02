<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { IconComponent } from './types';

  let {
    icon: Icon, title, text, action, compact = false,
  }: { icon?: IconComponent; title: string; text?: string; action?: Snippet; compact?: boolean } = $props();
</script>

<div class="empty" class:compact>
  {#if Icon}<div class="ico"><Icon size={compact ? 18 : 22} strokeWidth={1.5} /></div>{/if}
  <h2>{title}</h2>
  {#if text}<p>{text}</p>{/if}
  {#if action}<div class="act">{@render action()}</div>{/if}
</div>

<style>
  .empty { display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 6px; padding: 32px 24px; height: 100%; min-height: 0; }
  .ico { color: var(--faint); margin-bottom: 4px; }
  h2 { margin: 0; font-size: var(--fs-hero); font-weight: 500; letter-spacing: -0.01em; color: var(--text); }
  p { margin: 0; max-width: 40ch; color: var(--muted); text-wrap: pretty; }
  .act { margin-top: 12px; display: flex; gap: 8px; }
  .compact { padding: 16px; }
  .compact h2 { font-size: var(--fs); font-weight: 500; }
  .compact p { font-size: var(--fs-sm); }
  .compact .act { margin-top: 8px; }
</style>
