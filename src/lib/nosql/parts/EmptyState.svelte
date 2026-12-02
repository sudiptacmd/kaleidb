<script lang="ts">
  import type { Snippet } from 'svelte';
  let { title, hint, action, onaction, icon }: { title: string; hint?: string; action?: string; onaction?: () => void; icon?: Snippet } = $props();
</script>

<div class="empty">
  {#if icon}<div class="ic">{@render icon()}</div>{/if}
  <h3>{title}</h3>
  {#if hint}<p>{hint}</p>{/if}
  {#if action && onaction}<button class="btn btn-primary" onclick={onaction}>{action}</button>{/if}
</div>

<style>
  .empty { display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 8px; padding: 40px 24px; height: 100%; min-height: 160px; }
  h3 { margin: 0; font-size: var(--fs-hero); font-weight: 500; color: var(--text); }
  p { margin: 0; color: var(--muted); max-width: 42ch; }
  .ic { color: var(--faint); margin-bottom: 4px; }
  .btn { margin-top: 8px; }
</style>
