<script lang="ts">
  /** Read-only result viewer: Table | Chart | JSON, copy/export menu, optional pin. */
  import { Check, Download, Pin, Table2, ChartColumn, Braces } from 'lucide-svelte';
  import type { DbKind, QueryResult, Value } from '../api';
  import { toast } from '../state/commands.svelte';
  import ChartView from '../viz/ChartView.svelte';
  import DataGrid from './DataGrid.svelte';
  import GridMenu from './GridMenu.svelte';
  import RowDetail from './RowDetail.svelte';
  import { copyText, exportToFile, FORMATS, formatRows, toJson, type ExportFormat } from './export';
  import { kindOfType } from './format';
  import { emptyLayout, type GridColumn, type MenuItem, type SelectionInfo, type SortSpec } from './types';

  let { result, onPin, dbKind, tablePath, name = 'result' }: {
    result: QueryResult;
    onPin?: () => void;
    dbKind?: DbKind;
    tablePath?: string[];
    /** Base file name for exports. */
    name?: string;
  } = $props();

  let view = $state<'table' | 'chart' | 'json'>('table');
  let sort = $state<SortSpec[]>([]);
  let layout = $state(emptyLayout());
  let sel = $state<SelectionInfo | null>(null);
  let detail = $state(false);
  let detailW = $state(380);
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let grid = $state<ReturnType<typeof DataGrid>>();

  const columns = $derived<GridColumn[]>(result.columns.map((c) => ({ name: c.name, dataType: c.dataType })));
  const names = $derived(result.columns.map((c) => c.name));

  // Sorting is local: a permutation of row indexes, never a copy of the rows.
  const order = $derived.by(() => {
    if (!sort.length) return null;
    const idx = result.rows.map((_, i) => i);
    const specs = sort.map((s) => ({ c: names.indexOf(s.column), d: s.dir === 'asc' ? 1 : -1, num: kindOfType(result.columns[names.indexOf(s.column)]?.dataType ?? '') === 'number' }))
      .filter((s) => s.c >= 0);
    const cmp = (a: Value, b: Value, num: boolean): number => {
      if (a === b) return 0;
      if (a === null || a === undefined) return 1;
      if (b === null || b === undefined) return -1;
      if (num || (typeof a === 'number' && typeof b === 'number')) {
        const x = Number(a), y = Number(b);
        if (!Number.isNaN(x) && !Number.isNaN(y)) return x < y ? -1 : x > y ? 1 : 0;
      }
      if (typeof a === 'object' || typeof b === 'object') return JSON.stringify(a) < JSON.stringify(b) ? -1 : 1;
      if (typeof a === 'string' && typeof b === 'string') return a < b ? -1 : a > b ? 1 : 0;
      return String(a) < String(b) ? -1 : 1;
    };
    idx.sort((i, j) => {
      for (const s of specs) {
        const a = result.rows[i][s.c], b = result.rows[j][s.c];
        // NULLs always last regardless of direction.
        if ((a === null) !== (b === null)) return a === null ? 1 : -1;
        const r = cmp(a, b, s.num) * s.d;
        if (r) return r;
      }
      return i - j;
    });
    return idx;
  });
  const getRow = (i: number) => (order ? result.rows[order[i]] : result.rows[i]);
  const sortedRows = () => (order ? order.map((i) => result.rows[i]) : result.rows);

  // New result: reset view state tied to the old columns.
  let lastCols = '';
  $effect(() => {
    const k = names.join('\u0000');
    if (k !== lastCols) { lastCols = k; sort = []; layout = emptyLayout(); detail = false; }
  });

  const JSON_CAP = 1000;
  const jsonText = $derived(view === 'json' ? toJson(names, sortedRows().slice(0, JSON_CAP)) : '');

  function rowsForSel() {
    if (!sel) return null;
    const c = sel.cols;
    const rs: Value[][] = [];
    for (let i = sel.r0; i <= sel.r1; i++) { const r = getRow(i); if (r) rs.push(c.map((x) => r[x])); }
    return { cols: c.map((x) => names[x]), rows: rs };
  }

  async function copyAll(fmt: ExportFormat) {
    const ok = await copyText(formatRows(fmt, names, sortedRows(), { dbKind, path: tablePath }));
    toast(ok ? 'success' : 'error', ok ? `Copied ${result.rows.length.toLocaleString()} rows as ${FORMATS.find((f) => f.id === fmt)!.label}` : 'Could not copy');
  }
  async function save(fmt: ExportFormat) {
    try {
      const p = await exportToFile(fmt, name, names, sortedRows(), { dbKind, path: tablePath });
      if (p) toast('success', `Saved ${result.rows.length.toLocaleString()} rows to ${p}`);
    } catch (e: any) { toast('error', e?.message ?? 'Export failed'); }
  }

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const copyFmts = FORMATS.filter((f) => f.id !== 'csv-excel' && f.id !== 'ndjson');
    menu = {
      x: r.left, y: r.bottom + 4,
      items: [
        { label: 'Copy all rows as', children: copyFmts.map((f) => ({ label: f.label, run: () => copyAll(f.id) })) },
        { separator: true },
        ...FORMATS.filter((f) => f.id !== 'sql-in').map((f) => ({ label: `Export ${f.label}`, run: () => save(f.id) })),
      ],
    };
  }

  const tabs = [
    { id: 'table', label: 'Table', icon: Table2 },
    { id: 'chart', label: 'Chart', icon: ChartColumn },
    { id: 'json', label: 'JSON', icon: Braces },
  ] as const;
  const selText = $derived(sel && sel.cells > 1 ? `${(sel.r1 - sel.r0 + 1).toLocaleString()} × ${sel.cols.length} selected` : '');
</script>

<div class="rg">
  <div class="bar">
    <span class="info">
      <strong>{result.rows.length.toLocaleString()}</strong> {result.rows.length === 1 ? 'row' : 'rows'}
      <span class="dot-sep">·</span> {result.durationMs < 1000 ? `${Math.round(result.durationMs)} ms` : `${(result.durationMs / 1000).toFixed(2)} s`}
      {#if result.truncated}<span class="trunc" title="The row limit was reached. Raise it in Settings or add a LIMIT.">Truncated</span>{/if}
      {#if selText}<span class="dot-sep">·</span> <span class="muted">{selText}</span>{/if}
    </span>
    <span class="sp"></span>
    <div class="seg" role="tablist" aria-label="Result view">
      {#each tabs as t}
        <button type="button" role="tab" aria-selected={view === t.id} class:on={view === t.id} onclick={() => (view = t.id)}><t.icon size={13} strokeWidth={1.75} /> {t.label}</button>
      {/each}
    </div>
    <button type="button" class="btn btn-ghost" onclick={openMenu} aria-haspopup="menu"><Download size={14} /> Copy / export</button>
    {#if onPin}<button type="button" class="btn btn-ghost" onclick={onPin}><Pin size={14} /> Pin</button>{/if}
  </div>

  <div class="main">
    <div class="pane">
      {#if view === 'table'}
        <DataGrid
          bind:this={grid} {columns} rowCount={result.rows.length} {getRow} {sort} onSort={(s) => (sort = s)} bind:layout
          {dbKind} {tablePath} onSelectionChange={(s) => (sel = s)} onOpenDetail={() => (detail = !detail)}
          onAction={(a) => { if (a === 'detail') detail = true; }}
        >
          {#snippet empty()}<div class="emp"><strong>No rows</strong><span class="muted">{result.rowsAffected != null ? `${result.rowsAffected.toLocaleString()} rows affected.` : 'This query returned no rows.'}</span></div>{/snippet}
        </DataGrid>
      {:else if view === 'chart'}
        <ChartView {result} />
      {:else}
        <pre class="json mono selectable" aria-label="Result as JSON">{jsonText}</pre>
        {#if result.rows.length > JSON_CAP}<div class="cap">Showing the first {JSON_CAP.toLocaleString()} of {result.rows.length.toLocaleString()} rows. Export to get all of them.</div>{/if}
      {/if}
    </div>
    {#if detail && view === 'table'}
      <RowDetail {columns} row={sel ? getRow(sel.active.r) : undefined} index={sel?.active.r ?? 0} onClose={() => { detail = false; grid?.focus(); }} bind:width={detailW} />
    {/if}
  </div>
</div>

{#if menu}<GridMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .rg { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); }
  .bar { display: flex; align-items: center; gap: 6px; height: 36px; padding: 0 8px 0 12px; border-bottom: 1px solid var(--line); flex: none; font-size: var(--fs-sm); color: var(--text-2); }
  .info { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .info strong { color: var(--text); font-weight: 500; font-variant-numeric: tabular-nums; }
  .dot-sep { color: var(--faint); }
  .trunc { background: var(--warning-soft); color: var(--warning); border-radius: var(--r-sm); padding: 0 6px; font-size: var(--fs-micro); height: 18px; line-height: 18px; font-weight: 500; }
  .sp { flex: 1; }
  .seg { display: inline-flex; background: var(--hover); border-radius: var(--r); padding: 2px; }
  .seg button { display: inline-flex; align-items: center; gap: 4px; border: 0; background: transparent; color: var(--muted); height: 22px; padding: 0 8px; border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--surface-3); color: var(--text); box-shadow: 0 0 0 1px var(--line-strong); }
  .main { flex: 1; display: flex; min-height: 0; }
  .pane { flex: 1; min-width: 0; position: relative; overflow: auto; }
  .json { margin: 0; padding: 12px 16px; white-space: pre; color: var(--text-2); font-size: var(--fs-mono); user-select: text; }
  .cap { position: sticky; bottom: 0; padding: 6px 16px; background: var(--warning-soft); color: var(--warning); font-size: var(--fs-sm); }
  .emp { display: flex; flex-direction: column; align-items: center; gap: 2px; }
</style>
