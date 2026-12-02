<script lang="ts">
  import { TriangleAlert, RotateCw } from 'lucide-svelte';
  let { message, onretry, compact = false }: { message: string; onretry?: () => void; compact?: boolean } = $props();
</script>

<div class="err" class:compact role="alert">
  <TriangleAlert size={compact ? 14 : 18} strokeWidth={1.75} />
  <div class="txt">
    {#if !compact}<div class="h">Could not load this</div>{/if}
    <div class="m selectable">{message}</div>
  </div>
  {#if onretry}
    <button class="btn" onclick={onretry}><RotateCw size={14} strokeWidth={1.75} />Retry</button>
  {/if}
</div>

<style>
  .err { display: flex; align-items: center; gap: 12px; margin: 16px; padding: 12px 14px; border-radius: var(--r-lg); background: var(--danger-soft); color: var(--danger); border: 1px solid color-mix(in srgb, var(--danger) 30%, transparent); }
  .err.compact { margin: 8px 0; padding: 6px 10px; gap: 8px; font-size: var(--fs-sm); }
  .txt { flex: 1; min-width: 0; }
  .h { font-weight: 500; }
  .m { color: var(--text); font-size: var(--fs-sm); word-break: break-word; }
</style>
