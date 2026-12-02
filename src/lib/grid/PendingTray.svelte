<script lang="ts">
  import { ChevronUp, Redo2, Undo2, X, Copy, Check, RotateCcw } from 'lucide-svelte';
  import { slide } from 'svelte/transition';
  import type { ChangeSet } from './changes.svelte';
  import { plainText, displayText, cellKind } from './format';
  import { formatShortcut, toast } from '../state/commands.svelte';
  import { copyText } from './export';

  let { changes, sql, sqlError, loading, applying, error, readOnlyReason, onApply, onDiscard, expanded = $bindable(false) }: {
    changes: ChangeSet;
    sql: string[] | null;
    sqlError: string;
    loading: boolean;
    applying: boolean;
    /** Error from the last apply attempt. */
    error: string;
    readOnlyReason?: string;
    onApply: () => void;
    onDiscard: () => void;
    expanded?: boolean;
  } = $props();

  const st = $derived(changes.state);
  const short = (v: unknown) => { const k = cellKind(v as any, 'text'); const t = displayText(v as any, k); return t.length > 40 ? t.slice(0, 40) + '…' : t; };
  const keyText = (k: Record<string, unknown>) => Object.entries(k).map(([a, b]) => `${a}=${plainText(b as any)}`).join(', ');
</script>

<section class="tray" transition:slide={{ duration: 180 }} aria-label="Pending changes">
  <div class="bar">
    <strong class="n">{changes.count} {changes.count === 1 ? 'change' : 'changes'}</strong>
    <span class="sum">{changes.summary()}</span>
    <span class="sp"></span>
    <button type="button" class="btn btn-ghost" onclick={() => changes.undo()} disabled={!changes.canUndo || applying} aria-label="Undo" title="Undo ({formatShortcut('Mod+Z').join('+')})"><Undo2 size={14} /></button>
    <button type="button" class="btn btn-ghost" onclick={() => changes.redo()} disabled={!changes.canRedo || applying} aria-label="Redo" title="Redo ({formatShortcut('Mod+Shift+Z').join('+')})"><Redo2 size={14} /></button>
    <button type="button" class="btn btn-ghost" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
      <span class="chev" class:open={expanded}><ChevronUp size={14} /></span> Review SQL
    </button>
    <button type="button" class="btn" onclick={onDiscard} disabled={applying}><X size={14} /> Discard</button>
    <button type="button" class="btn btn-primary" onclick={onApply} disabled={applying || !!readOnlyReason} title={readOnlyReason}>
      {applying ? 'Applying…' : 'Apply'} <kbd class="k">{formatShortcut('Mod+S').join('+')}</kbd>
    </button>
  </div>
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  {#if expanded}
    <div class="exp" transition:slide={{ duration: 180 }}>
      <ul class="list">
        {#each Object.entries(st.updates) as [id, u] (id)}
          <li>
            <span class="tag upd">Edit</span><span class="mono k1">{keyText(u.key)}</span>
            <span class="d mono">{#each Object.entries(u.set) as [c, v], i}{i ? ', ' : ''}{c}: <s>{short(u.orig[c])}</s> → <b>{short(v)}</b>{/each}</span>
            <button type="button" class="rv" aria-label="Revert this edit" title="Revert" onclick={() => changes.revert('update', id)}><RotateCcw size={12} /></button>
          </li>
        {/each}
        {#each st.inserts as ins, i (i)}
          <li><span class="tag ins">New</span><span class="d mono">{Object.entries(ins).map(([c, v]) => `${c}: ${short(v)}`).join(', ') || 'all defaults'}</span>
            <button type="button" class="rv" aria-label="Remove this new row" title="Remove" onclick={() => changes.revert('insert', i)}><RotateCcw size={12} /></button></li>
        {/each}
        {#each Object.entries(st.deletes) as [id, k] (id)}
          <li><span class="tag del">Delete</span><span class="mono k1">{keyText(k)}</span>
            <button type="button" class="rv" aria-label="Restore this row" title="Restore" onclick={() => changes.revert('delete', id)}><RotateCcw size={12} /></button></li>
        {/each}
      </ul>
      <div class="sqlh">
        <span class="muted">SQL that will run</span>
        {#if sql?.length}<button type="button" class="btn btn-ghost sm" onclick={async () => { await copyText(sql!.join('\n')); toast('success', 'Copied SQL'); }}><Copy size={12} /> Copy</button>{/if}
      </div>
      <pre class="sql mono selectable" aria-label="Generated SQL">{#if sqlError}<span class="bad">{sqlError}</span>{:else if sql}{sql.join('\n')}{:else if loading}<span class="muted">Generating…</span>{/if}</pre>
    </div>
  {/if}
</section>

<style>
  .tray { flex: none; border-top: 1px solid var(--line-strong); background: var(--surface-1); box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.12); }
  .bar { display: flex; align-items: center; gap: 6px; padding: 6px 12px; }
  .n { font-weight: 500; }
  .sum { color: var(--muted); font-size: var(--fs-sm); margin-left: 4px; }
  .sp { flex: 1; }
  .chev { display: inline-flex; transition: transform var(--dur) var(--ease); }
  .chev.open { transform: rotate(180deg); }
  .k { margin-left: 2px; color: inherit; border-color: currentColor; opacity: 0.7; height: 16px; }
  .err { padding: 6px 12px; background: var(--danger-soft); color: var(--danger); font-size: var(--fs-sm); user-select: text; }
  .exp { padding: 0 12px 12px; max-height: 42vh; overflow: auto; }
  .list { list-style: none; margin: 0 0 8px; padding: 0; max-height: 140px; overflow: auto; font-size: var(--fs-sm); }
  li { display: flex; align-items: center; gap: 8px; height: 24px; }
  .tag { font-size: var(--fs-micro); font-weight: 500; padding: 0 6px; border-radius: var(--r-sm); height: 16px; line-height: 16px; flex: none; }
  .tag.upd { background: var(--accent-soft); color: var(--accent); }
  .tag.ins { background: var(--info); color: var(--on-accent); opacity: 0.9; }
  .tag.del { background: var(--danger-soft); color: var(--danger); }
  .k1 { color: var(--muted); flex: none; }
  .d { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .d s { color: var(--faint); }
  .d b { font-weight: 500; color: var(--text); }
  .rv { width: 22px; height: 22px; border: 0; background: transparent; color: var(--muted); cursor: pointer; border-radius: var(--r-sm); display: inline-flex; align-items: center; justify-content: center; }
  .rv:hover { background: var(--hover); color: var(--text); }
  .sqlh { display: flex; align-items: center; justify-content: space-between; font-size: var(--fs-sm); margin-bottom: 4px; }
  .sm { height: 22px; font-size: var(--fs-sm); padding: 0 6px; }
  .sql { margin: 0; padding: 10px 12px; background: var(--surface-2); border: 1px solid var(--line); border-radius: var(--r); max-height: 200px; overflow: auto; white-space: pre; color: var(--syn-str); user-select: text; }
  .bad { color: var(--danger); white-space: pre-wrap; }
</style>
