<script lang="ts">
  import { onMount } from 'svelte';
  import { X, Upload, Check } from 'lucide-svelte';
  import type { ObjectPath, Value } from '../api';
  import { displayText, cellKind, kindOfType } from './format';
  import { autoMap, buildInserts, parseFile, runImport, type ImportSummary } from './import';
  import type { GridColumn } from './types';

  let { file, connectionId, path, columns, onClose, onDone }: {
    file: { name: string; contents: string };
    connectionId: string;
    path: ObjectPath;
    columns: GridColumn[];
    onClose: () => void;
    onDone: (inserted: number) => void;
  } = $props();

  let header = $state(true);
  let emptyAsNull = $state(true);
  let parseError = $state('');
  let userMap = $state<Record<number, string | null>>({});

  const parsed = $derived.by(() => {
    try { parseError = ''; return parseFile(file.name, file.contents, { header }); }
    catch (e: any) { parseError = e?.message ?? 'Could not read this file'; return { headers: [] as string[], rows: [] as Value[][], format: 'csv' as const }; }
  });
  const mapping = $derived(parsed.headers.map((h, i) => (i in userMap ? userMap[i] : autoMap(parsed.headers, columns)[i])));
  const mappedCount = $derived(mapping.filter(Boolean).length);
  const dupes = $derived(mapping.filter((m, i) => m && mapping.indexOf(m) !== i));
  const preview = $derived(buildInserts({ columns, mapping, rows: parsed.rows, emptyAsNull }, 0, 20));
  const previewCols = $derived(columns.filter((c) => mapping.includes(c.name)));

  type Phase = 'map' | 'run' | 'done';
  let phase = $state<Phase>('map');
  let progress = $state({ done: 0, total: 0 });
  let cancelled = false;
  let summary = $state<ImportSummary | null>(null);
  let startedAt = $state(0);

  async function start() {
    phase = 'run';
    cancelled = false;
    startedAt = Date.now();
    progress = { done: 0, total: parsed.rows.length };
    summary = await runImport({
      connectionId, path, plan: { columns, mapping, rows: parsed.rows, emptyAsNull },
      onProgress: (done, total) => (progress = { done, total }),
      isCancelled: () => cancelled,
    });
    phase = 'done';
    if (summary.inserted) onDone(summary.inserted);
  }

  onMount(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape' && phase !== 'run') { e.stopPropagation(); onClose(); } };
    addEventListener('keydown', k, true);
    return () => removeEventListener('keydown', k, true);
  });
  const pct = $derived(progress.total ? Math.round((progress.done / progress.total) * 100) : 0);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={() => phase !== 'run' && onClose()}>
  <div class="dlg popover" role="dialog" aria-modal="true" aria-label="Import data" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <header>
      <div>
        <h2>Import into {path.join('.')}</h2>
        <p class="muted">{file.name} · {parsed.rows.length.toLocaleString()} {parsed.rows.length === 1 ? 'row' : 'rows'} · {parsed.format.toUpperCase()}</p>
      </div>
      <button type="button" class="btn btn-icon" aria-label="Close" onclick={onClose} disabled={phase === 'run'}><X size={16} /></button>
    </header>

    {#if phase === 'map'}
      <div class="body">
        {#if parseError}
          <p class="bad" role="alert">{parseError}. Check that the file is valid {file.name.split('.').pop()?.toUpperCase()}.</p>
        {:else}
          <div class="opts">
            {#if parsed.format === 'csv'}<label><input type="checkbox" bind:checked={header} /> First row is a header</label>{/if}
            <label><input type="checkbox" bind:checked={emptyAsNull} /> Treat empty values as NULL</label>
          </div>
          <h3>Column mapping</h3>
          <div class="map">
            {#each parsed.headers as h, i}
              <div class="mrow">
                <span class="src mono" title={h}>{h}</span>
                <span class="arrow">→</span>
                <select class="input" value={mapping[i] ?? ''} aria-label="Map {h} to" onchange={(e) => (userMap[i] = e.currentTarget.value || null)}>
                  <option value="">Skip this column</option>
                  {#each columns as c}<option value={c.name}>{c.name} ({c.dataType})</option>{/each}
                </select>
              </div>
            {/each}
          </div>
          {#if dupes.length}<p class="bad" role="alert">{dupes[0]} is mapped more than once. Skip one of them.</p>{/if}
          <h3>Preview <span class="muted">first {preview.length} {preview.length === 1 ? 'row' : 'rows'}</span></h3>
          <div class="pv">
            <table>
              <thead><tr>{#each previewCols as c}<th>{c.name}</th>{/each}</tr></thead>
              <tbody>
                {#each preview as p}
                  <tr>{#each previewCols as c}
                    {@const v = p.type === 'insert' ? p.values[c.name] : null}
                    {@const k = cellKind(v, kindOfType(c.dataType))}
                    <td class={k}>{displayText(v, k)}</td>
                  {/each}</tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>
      <footer>
        <span class="muted">{mappedCount} of {parsed.headers.length} columns mapped · batches of 500</span>
        <span class="sp"></span>
        <button type="button" class="btn" onclick={onClose}>Cancel</button>
        <button type="button" class="btn btn-primary" disabled={!mappedCount || !parsed.rows.length || dupes.length > 0 || !!parseError} onclick={start}><Upload size={14} /> Import {parsed.rows.length.toLocaleString()} rows</button>
      </footer>
    {:else if phase === 'run'}
      <div class="body center">
        <div class="bar" role="progressbar" aria-valuenow={pct} aria-valuemin="0" aria-valuemax="100"><i style:width="{pct}%"></i></div>
        <p>{progress.done.toLocaleString()} of {progress.total.toLocaleString()} rows · {Math.round((Date.now() - startedAt) / 1000)}s</p>
      </div>
      <footer><span class="sp"></span><button type="button" class="btn" onclick={() => (cancelled = true)}>Cancel after this batch</button></footer>
    {:else if summary}
      <div class="body center">
        {#if summary.error}
          <p class="bad" role="alert">Stopped at row {summary.failedAt?.toLocaleString()}. {summary.error}</p>
          <p class="muted">{summary.inserted.toLocaleString()} rows were inserted before the error. Batches that were inserted stay in the table.</p>
        {:else if summary.cancelled}
          <p>Cancelled. {summary.inserted.toLocaleString()} of {summary.total.toLocaleString()} rows were inserted.</p>
        {:else}
          <p class="okk"><Check size={16} /> Imported {summary.inserted.toLocaleString()} rows.</p>
        {/if}
      </div>
      <footer><span class="sp"></span><button type="button" class="btn btn-primary" onclick={onClose}>Done</button></footer>
    {/if}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 900; background: var(--scrim); display: flex; align-items: center; justify-content: center; padding: 24px; }
  .dlg { width: min(760px, 100%); max-height: 100%; display: flex; flex-direction: column; outline: none; animation: in var(--dur) var(--ease); }
  @keyframes in { from { opacity: 0; transform: translateY(6px) scale(0.99); } }
  header { display: flex; align-items: flex-start; justify-content: space-between; padding: 16px 16px 8px 20px; }
  h2 { margin: 0; font-size: var(--fs-title); font-weight: 500; }
  h3 { margin: 16px 0 8px; font-size: var(--fs-sm); font-weight: 500; color: var(--text-2); }
  p { margin: 2px 0 0; }
  .body { padding: 0 20px 8px; overflow: auto; min-height: 0; }
  .body.center { padding: 32px 20px; text-align: center; }
  .opts { display: flex; gap: 20px; font-size: var(--fs-sm); color: var(--text-2); margin-top: 4px; }
  .opts label { display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .map { display: grid; gap: 6px; max-height: 200px; overflow: auto; }
  .mrow { display: grid; grid-template-columns: minmax(0, 1fr) 20px minmax(0, 1.4fr); align-items: center; gap: 6px; }
  .src { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .arrow { color: var(--faint); text-align: center; }
  select.input { width: 100%; }
  .pv { overflow: auto; border: 1px solid var(--line); border-radius: var(--r); max-height: 220px; }
  table { border-collapse: collapse; font-family: var(--font-mono); font-size: var(--fs-mono); width: max-content; min-width: 100%; }
  th, td { padding: 3px 10px; border-bottom: 1px solid var(--line); text-align: left; white-space: nowrap; max-width: 260px; overflow: hidden; text-overflow: ellipsis; }
  th { position: sticky; top: 0; background: var(--surface-1); font-family: var(--font-ui); font-weight: 500; font-size: var(--fs-sm); }
  td.number { text-align: right; color: var(--syn-num); }
  td.null { color: var(--faint); font-style: italic; }
  footer { display: flex; align-items: center; gap: 8px; padding: 12px 16px 16px 20px; }
  .sp { flex: 1; }
  .bad { color: var(--danger); }
  .okk { display: inline-flex; align-items: center; gap: 6px; color: var(--accent); font-size: var(--fs-title); }
  .bar { height: 6px; background: var(--hover); border-radius: 3px; overflow: hidden; margin-bottom: 12px; }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width var(--dur) var(--ease); }
</style>
