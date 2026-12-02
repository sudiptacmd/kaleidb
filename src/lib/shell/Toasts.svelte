<script lang="ts">
  import { Check, CircleAlert, Info, TriangleAlert, X } from 'lucide-svelte';
  import { toasts } from '../state/commands.svelte';

  const ICON = { success: Check, error: CircleAlert, info: Info, warning: TriangleAlert } as const;
  function dismiss(id: number) {
    const i = toasts.findIndex((t) => t.id === id);
    if (i >= 0) toasts.splice(i, 1);
  }
</script>

<div class="stack" role="status" aria-live="polite">
  {#each toasts as t (t.id)}
    {@const Ico = ICON[t.kind]}
    <div class="toast popover {t.kind}">
      <span class="ico"><Ico size={14} strokeWidth={2} /></span>
      <span class="txt">{t.text}</span>
      {#if t.action}<button class="act" onclick={() => { t.action!.run(); dismiss(t.id); }}>{t.action.label}</button>{/if}
      <button class="x" aria-label="Dismiss" onclick={() => dismiss(t.id)}><X size={12} strokeWidth={2} /></button>
    </div>
  {/each}
</div>

<style>
  .stack { position: fixed; right: 16px; bottom: 36px; z-index: 900; display: flex; flex-direction: column; gap: 8px; align-items: flex-end; pointer-events: none; max-width: calc(100vw - 32px); }
  .toast { pointer-events: auto; display: flex; align-items: flex-start; gap: 10px; padding: 9px 8px 9px 12px; max-width: 420px; animation: in var(--dur) var(--ease); user-select: text; }
  .ico { margin-top: 2px; display: inline-flex; flex: none; }
  .success .ico { color: var(--accent); } .error .ico { color: var(--danger); } .warning .ico { color: var(--warning); } .info .ico { color: var(--info); }
  .txt { flex: 1; min-width: 0; text-wrap: pretty; }
  .act { border: 0; background: transparent; color: var(--accent); cursor: pointer; font-weight: 500; padding: 0 4px; height: 20px; border-radius: var(--r-sm); }
  .act:hover { background: var(--accent-soft); }
  .x { border: 0; background: transparent; color: var(--muted); cursor: pointer; width: 20px; height: 20px; border-radius: var(--r-sm); display: grid; place-items: center; flex: none; }
  .x:hover { color: var(--text); background: var(--hover); }
  @keyframes in { from { opacity: 0; transform: translateY(6px); } }
</style>
