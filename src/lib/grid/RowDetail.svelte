<script lang="ts">
  import { ChevronDown, ChevronRight, Copy, KeyRound, X, Ban } from 'lucide-svelte';
  import type { Value } from '../api';
  import { toast } from '../state/commands.svelte';
  import { cellKind, editText, isObj, kindOfType, parseInput, plainText, displayText, valuesEqual } from './format';
  import { copyText } from './export';
  import type { GridColumn } from './types';

  let {
    columns, row, index, label, editable = false, dirty, flag, onEdit, onClose, width = $bindable(380),
  }: {
    columns: GridColumn[];
    row: Value[] | undefined;
    index: number;
    /** Heading, e.g. "Row 12". */
    label?: string;
    editable?: boolean;
    dirty?: (c: number) => boolean;
    flag?: 'new' | 'deleted';
    onEdit?: (c: number, value: Value) => void;
    onClose: () => void;
    width?: number;
  } = $props();

  let mode = $state<'form' | 'json'>('form');
  let editingCol = $state<number | null>(null);
  let text = $state('');
  let err = $state('');
  let closed = $state<Record<string, boolean>>({});

  const asObject = $derived(row ? Object.fromEntries(columns.map((c, i) => [c.name, row[i] ?? null])) : {});

  function begin(c: number) {
    if (!editable || flag === 'deleted' || !row) return;
    editingCol = c;
    text = editText(row[c]);
    err = '';
  }
  function commit(c: number) {
    const col = columns[c];
    const res = parseInput(text, kindOfType(col.dataType) === 'text' && isObj(row?.[c] as Value) ? 'json' : kindOfType(col.dataType), col.nullable !== false, col.dataType);
    if (!res.ok) { err = res.error; return false; }
    editingCol = null;
    if (!valuesEqual(res.value, row?.[c])) onEdit?.(c, res.value);
    return true;
  }
  function setNull(c: number) {
    editingCol = null;
    if (row?.[c] !== null) onEdit?.(c, null);
  }
  async function copy(v: Value | undefined) {
    toast((await copyText(plainText(v))) ? 'success' : 'error', 'Copied');
  }
  function onkey(e: KeyboardEvent, c: number) {
    e.stopPropagation();
    if (e.key === 'Escape') { editingCol = null; }
    else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey || !(e.target as HTMLElement).matches('textarea'))) { e.preventDefault(); commit(c); }
  }

  function resize(e: PointerEvent) {
    e.preventDefault();
    const sx = e.clientX, w0 = width;
    const mv = (ev: PointerEvent) => (width = Math.round(Math.max(280, Math.min(900, w0 + sx - ev.clientX))));
    const up = () => { removeEventListener('pointermove', mv); removeEventListener('pointerup', up); };
    addEventListener('pointermove', mv);
    addEventListener('pointerup', up);
  }
  const isTree = (v: Value | undefined): v is Value[] | { [k: string]: Value } => v !== null && typeof v === 'object' && !('$oid' in (v as object)) && !('$binary' in (v as object)) && !('$date' in (v as object));
  const nkeys = (v: Value[] | { [k: string]: Value }) => (Array.isArray(v) ? v.length : Object.keys(v).length);
  function focusEl(n: HTMLElement) { n.focus(); if (n instanceof HTMLInputElement || n instanceof HTMLTextAreaElement) n.select(); }
</script>

{#snippet tree(key: string, v: Value, path: string, depth: number)}
  {#if isTree(v)}
    {@const open = !closed[path]}
    <div class="tn" style:padding-left="{depth * 14}px">
      <button type="button" class="tg" onclick={() => (closed[path] = open)} aria-expanded={open} aria-label="{open ? 'Collapse' : 'Expand'} {key}">
        {#if open}<ChevronDown size={12} />{:else}<ChevronRight size={12} />{/if}
      </button>
      {#if key}<span class="tk">{key}</span><span class="tp">:</span>{/if}
      <span class="tm">{Array.isArray(v) ? `[ ${nkeys(v)} ]` : `{ ${nkeys(v)} }`}</span>
    </div>
    {#if open}
      {#each Array.isArray(v) ? v.map((x, i) => [String(i), x] as const) : Object.entries(v) as [k, x] (k)}
        {@render tree(k, x, path + '/' + k, depth + 1)}
      {/each}
    {/if}
  {:else}
    {@const k = cellKind(v, 'text')}
    <div class="tn" style:padding-left="{depth * 14 + 16}px">
      {#if key}<span class="tk">{key}</span><span class="tp">:</span>{/if}
      <span class="tv {k}">{typeof v === 'string' ? JSON.stringify(v) : displayText(v, k)}</span>
    </div>
  {/if}
{/snippet}

<aside class="rd" style:width="{width}px" aria-label="Row detail">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grip" onpointerdown={resize}></div>
  <header>
    <div class="ttl">
      <strong>{label ?? `Row ${index + 1}`}</strong>
      {#if flag === 'new'}<span class="chip chip-accent">New</span>{/if}
      {#if flag === 'deleted'}<span class="chip tag-del">Deleted</span>{/if}
    </div>
    <div class="seg" role="tablist" aria-label="View">
      <button type="button" role="tab" aria-selected={mode === 'form'} class:on={mode === 'form'} onclick={() => (mode = 'form')}>Fields</button>
      <button type="button" role="tab" aria-selected={mode === 'json'} class:on={mode === 'json'} onclick={() => (mode = 'json')}>JSON</button>
    </div>
    <button type="button" class="btn btn-icon" aria-label="Copy row as JSON" title="Copy row as JSON" onclick={() => copy(asObject as Value)}><Copy size={14} /></button>
    <button type="button" class="btn btn-icon" aria-label="Close row detail" title="Close (Space)" onclick={onClose}><X size={14} /></button>
  </header>

  <div class="scroll">
    {#if !row}
      <p class="muted pad">No row selected. Click a cell, then press Space.</p>
    {:else if mode === 'json'}
      <div class="tree mono selectable">
        {@render tree('', asObject as Value, 'root', 0)}
      </div>
    {:else}
      {#each columns as col, c (col.name)}
        {@const v = row[c]}
        {@const k = cellKind(v, kindOfType(col.dataType))}
        <section class="f" class:dirty={dirty?.(c)}>
          <div class="fh">
            <span class="fn">{#if col.pk}<KeyRound size={11} />{/if}{col.name}</span>
            <span class="ft">{col.dataType}{col.nullable === false ? ' · required' : ''}</span>
            <span class="fa">
              {#if editable && flag !== 'deleted' && col.nullable !== false && v !== null}<button type="button" class="ib" aria-label="Set {col.name} to NULL" title="Set NULL" onclick={() => setNull(c)}><Ban size={12} /></button>{/if}
              <button type="button" class="ib" aria-label="Copy {col.name}" title="Copy value" onclick={() => copy(v)}><Copy size={12} /></button>
            </span>
          </div>
          {#if editingCol === c}
            {#if k === 'json' || String(v ?? '').length > 60 || String(v ?? '').includes('\n')}
              <textarea use:focusEl class="ed mono selectable" rows="6" bind:value={text} onkeydown={(e) => onkey(e, c)} onblur={() => commit(c) || (editingCol = null)} spellcheck="false"></textarea>
            {:else}
              <input use:focusEl class="input mono selectable ed1" bind:value={text} onkeydown={(e) => onkey(e, c)} onblur={() => commit(c) || (editingCol = null)} spellcheck="false" />
            {/if}
            {#if err}<div class="err" role="alert">{err}</div>{/if}
          {:else}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="fv mono selectable {k}" class:editable ondblclick={() => begin(c)} title={editable ? 'Double-click to edit' : undefined}>
              {#if k === 'null' || k === 'default'}<span class="nul">{k === 'null' ? 'NULL' : 'DEFAULT'}</span>
              {:else if isTree(v)}
                <div class="tree">{@render tree('', v, 'f' + c, 0)}</div>
              {:else if k === 'binary'}{displayText(v, k)}
              {:else}{plainText(v)}{/if}
            </div>
          {/if}
        </section>
      {/each}
    {/if}
  </div>
</aside>

<style>
  .rd { position: relative; flex: none; display: flex; flex-direction: column; min-width: 0; background: var(--surface-1); border-left: 1px solid var(--line); animation: in var(--dur) var(--ease); }
  @keyframes in { from { opacity: 0; transform: translateX(8px); } }
  .grip { position: absolute; left: -3px; top: 0; bottom: 0; width: 6px; cursor: col-resize; z-index: 3; }
  .grip:hover { background: var(--accent); opacity: 0.5; }
  header { display: flex; align-items: center; gap: 4px; padding: 8px 8px 8px 12px; border-bottom: 1px solid var(--line); }
  .ttl { flex: 1; display: flex; align-items: center; gap: 8px; min-width: 0; font-size: var(--fs); }
  .tag-del { background: var(--danger-soft); color: var(--danger); }
  .seg { display: inline-flex; background: var(--hover); border-radius: var(--r); padding: 2px; }
  .seg button { border: 0; background: transparent; color: var(--muted); height: 22px; padding: 0 8px; border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--surface-3); color: var(--text); box-shadow: 0 0 0 1px var(--line-strong); }
  .scroll { flex: 1; overflow: auto; min-height: 0; padding: 4px 0 16px; user-select: text; }
  .pad { padding: 16px; }
  .f { padding: 8px 12px; border-bottom: 1px solid var(--line); }
  .f.dirty { background: var(--accent-soft); }
  .fh { display: flex; align-items: baseline; gap: 8px; margin-bottom: 4px; }
  .fn { display: inline-flex; align-items: center; gap: 4px; font-size: var(--fs-sm); font-weight: 500; color: var(--text-2); }
  .fn :global(svg) { color: var(--warning); }
  .ft { font-size: var(--fs-micro); color: var(--faint); flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fa { display: inline-flex; gap: 2px; opacity: 0; transition: opacity var(--dur-fast); }
  .f:hover .fa, .f:focus-within .fa { opacity: 1; }
  .ib { width: 22px; height: 22px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .ib:hover { background: var(--hover); color: var(--text); }
  .fv { white-space: pre-wrap; word-break: break-word; max-height: 220px; overflow: auto; color: var(--text); }
  .fv.editable { cursor: text; }
  .fv.number { color: var(--syn-num); font-variant-numeric: tabular-nums; }
  .nul { color: var(--faint); font-style: italic; }
  .ed { width: 100%; resize: vertical; background: var(--surface-2); border: 1px solid var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); border-radius: var(--r); color: var(--text); padding: 6px 8px; outline: none; user-select: text; }
  .ed1 { width: 100%; }
  .err { color: var(--danger); font-size: var(--fs-sm); margin-top: 4px; }
  .tree { font-size: var(--fs-mono); line-height: 1.6; white-space: normal; /* .fv is pre-wrap; inter-node whitespace would otherwise render as blank lines */ }
  .scroll > .tree { padding: 8px 12px; }
  .tn { display: flex; align-items: baseline; gap: 4px; white-space: nowrap; }
  .tg { width: 16px; height: 16px; padding: 0; border: 0; background: transparent; color: var(--muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; align-self: center; }
  .tk { color: var(--syn-fn); }
  .tp, .tm { color: var(--muted); }
  .tv { white-space: pre-wrap; word-break: break-word; color: var(--syn-str); }
  .tv.number { color: var(--syn-num); }
  .tv.bool { color: var(--syn-kw); }
  .tv.null { color: var(--faint); font-style: italic; }
</style>
