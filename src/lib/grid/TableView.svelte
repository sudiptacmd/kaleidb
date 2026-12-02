<script lang="ts" module>
  import { registerCommand } from '../state/commands.svelte';
  import { ws } from '../state/workspace.svelte';

  /** What the commands below can drive on the active table tab. */
  export interface TableController {
    refresh(): void; apply(): void; addRow(): void; exportMenu(): void; focusFilter(): void; discard(): void; undo(): void; redo(): void;
  }
  const controllers = new Map<string, TableController>();
  const active = () => (ws.activeTab?.kind === 'table' ? controllers.get(ws.activeTab.id) : undefined);
  const cmd = (id: string, title: string, run: (c: TableController) => void, shortcut?: string) =>
    registerCommand({ id: `grid.${id}`, title, group: 'Data', shortcut, when: () => !!active(), run: () => { const c = active(); if (c) run(c); } });
  cmd('refresh', 'Refresh table', (c) => c.refresh(), 'Mod+R');
  cmd('apply', 'Apply pending changes', (c) => c.apply(), 'Mod+S');
  cmd('addRow', 'Add row', (c) => c.addRow(), 'Mod+I');
  cmd('export', 'Export table data', (c) => c.exportMenu(), 'Mod+E');
  cmd('filter', 'Filter table', (c) => c.focusFilter(), 'Mod+F');
  cmd('discard', 'Discard pending changes', (c) => c.discard());
  cmd('undo', 'Undo edit', (c) => c.undo());
  cmd('redo', 'Redo edit', (c) => c.redo());
</script>

<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import {
    ChartColumn, ChevronRight, Download, Info, PanelRight, Play, Plus, RefreshCw, Table2, Trash2, TableProperties, Upload, KeyRound, TriangleAlert,
  } from 'lucide-svelte';
  import { api, type Filter, type QueryResult, type RowChange, type TableInfo, type Value } from '../api';
  import { confirmAction } from '../state/dialogs.svelte';
  import { formatShortcut, toast } from '../state/commands.svelte';
  import type { Tab } from '../state/workspace.svelte';
  import ChartView from '../viz/ChartView.svelte';
  import { PageCache } from './cache';
  import { ChangeSet } from './changes.svelte';
  import DataGrid from './DataGrid.svelte';
  import { exportToFile, FORMATS, type ExportFormat } from './export';
  import FilterBar from './FilterBar.svelte';
  import GridMenu from './GridMenu.svelte';
  import ImportDialog from './ImportDialog.svelte';
  import PendingTray from './PendingTray.svelte';
  import RowDetail from './RowDetail.svelte';
  import { selectSql } from './sqlgen';
  import { emptyLayout, type ActionCtx, type CellEdit, type FilterItem, type GridAction, type GridColumn, type MenuItem, type SelectionInfo } from './types';

  let { tab }: { tab: Tab } = $props();

  // ---- persistent per-tab state (survives tab switches) ------------------------------
  const S = tab.state;
  S.filters ??= [];
  S.where ??= '';
  S.fmode ??= 'chips';
  S.sort ??= [];
  S.layout ??= emptyLayout();
  S.view ??= 'data';
  S.detail ??= false;
  S.detailW ??= 380;
  S.scroll ??= { top: 0, left: 0 };
  S.changes ??= new ChangeSet();
  S.cache ??= new PageCache();
  const initialScroll = { ...S.scroll };
  const cs: ChangeSet = S.changes;
  const cache: PageCache = S.cache;

  const conn = $derived(ws.connection(tab.connectionId));
  const path = $derived(tab.path ?? []);
  const connectionId = $derived(tab.connectionId ?? '');

  // ---- schema ------------------------------------------------------------------------
  let info = $state<TableInfo | null>(null);
  let infoError = $state('');
  let cols = $state.raw<{ name: string; dataType: string }[]>(cache.columns);
  let version = $state(0);
  let loading = $state(false);
  let loadError = $state('');

  const pkNames = $derived(info?.primaryKey?.length ? info.primaryKey : (info?.columns.filter((c) => c.isPrimaryKey).map((c) => c.name) ?? []));
  const gridCols = $derived<GridColumn[]>(
    (cols.length ? cols : (info?.columns ?? [])).map((c) => {
      const ic = info?.columns.find((x) => x.name === c.name);
      return { name: c.name, dataType: c.dataType || ic?.dataType || '', pk: pkNames.includes(c.name), nullable: ic?.nullable };
    }),
  );
  const pkIdx = $derived(pkNames.map((n) => gridCols.findIndex((c) => c.name === n)));

  const readOnlyReason = $derived.by(() => {
    if (!info) return 'Loading table definition…';
    if (info.kind === 'view' || info.kind === 'materialized_view') return 'Views are read-only.';
    if (!pkNames.length) return 'This table has no primary key, so rows cannot be identified. It is read-only.';
    if (pkIdx.some((i) => i < 0)) return 'The primary key column is not in the result. It is read-only.';
    if (conn?.readOnly) return 'This connection is read-only. Turn off read-only in the connection settings to edit.';
    return '';
  });
  const editable = $derived(!readOnlyReason);

  // ---- loading rows (infinite scroll with a page cache) ------------------------------
  const activeFilters = $derived<Filter[]>(
    S.fmode === 'sql'
      ? (S.where ? [{ column: '', op: 'raw', value: S.where }] : [])
      : (S.filters as FilterItem[]).map(({ column, op, value }) => ({ column, op, ...(value === undefined ? {} : { value }) })),
  );
  const limit = $derived(Math.max(50, ws.settings.rowLimit || 500));
  const queryKey = $derived(JSON.stringify({ s: S.sort, f: activeFilters, l: limit, p: path, c: connectionId }));

  let ready = $state(false);
  async function init() {
    if (!tab.connectionId) return;
    const ok = await ws.connect(tab.connectionId);
    if (!ok) { loadError = ws.statusInfo[tab.connectionId]?.error ?? 'Could not connect.'; return; }
    try { info = await api.describe({ connectionId, path }); }
    catch (e: any) { infoError = e?.message ?? String(e); }
    ready = true;
  }
  onMount(() => { void init(); });

  let range = { first: 0, last: 40 };
  const nNew = $derived(cs.state.inserts.length);

  async function fetchPage(p: number) {
    if (cache.pages.has(p) || cache.inflight.has(p) || (cache.total !== null && p * cache.limit >= cache.total)) return;
    const gen = cache.gen;
    cache.inflight.add(p);
    loading = true;
    try {
      const res = await api.fetchRows({ connectionId, path, request: { offset: p * cache.limit, limit: cache.limit, sort: S.sort, filters: activeFilters } });
      if (gen !== cache.gen) return;
      cache.pages.set(p, res.rows);
      if (p === 0 || !cache.columns.length) { cache.columns = res.columns; cols = res.columns; }
      cache.durationMs = res.durationMs;
      if (res.totalRows != null) cache.total = res.totalRows;
      else if (res.rows.length < cache.limit) cache.total = p * cache.limit + res.rows.length;
      loadError = '';
      version++;
    } catch (e: any) {
      if (gen === cache.gen) loadError = e?.message ?? String(e);
    } finally {
      if (gen === cache.gen) { cache.inflight.delete(p); loading = cache.inflight.size > 0; }
    }
  }

  function ensureRange(first: number, last: number) {
    const j0 = first - nNew, j1 = last - nNew;
    if (j1 < 0) { void fetchPage(0); return; }
    const p0 = Math.floor(Math.max(0, j0) / cache.limit);
    let p1 = Math.floor(j1 / cache.limit);
    if (j1 % cache.limit > cache.limit * 0.6) p1++;
    for (let p = p0; p <= p1; p++) void fetchPage(p);
  }

  function onRange(first: number, last: number) {
    range = { first, last };
    if (ready) ensureRange(first, last);
  }

  let grid = $state<ReturnType<typeof DataGrid>>();

  // Query changed (sort, filter, page size) or first load.
  $effect(() => {
    const k = queryKey;
    if (!ready) return;
    untrack(() => {
      if (cache.key !== k) {
        cache.reset(k, limit);
        version++;
        grid?.scrollToRow(0);
        S.scroll = { top: 0, left: 0 };
      }
      ensureRange(range.first, range.last);
    });
  });

  function refresh() {
    if (!ready) return;
    const total = cache.total;
    cache.reset(cache.key, limit);
    cache.total = total; // keeps the scrollbar stable until the new count arrives
    version++;
    ensureRange(range.first, range.last);
    void fetchPage(0);
  }

  const baseCount = $derived.by(() => { version; return cache.rowCount(); });
  const rowCount = $derived(baseCount + nNew);
  const totalKnown = $derived.by(() => { version; return cache.total; });

  // ---- rows with pending edits applied -------------------------------------------------
  const keyOf = (row: Value[]) => JSON.stringify(pkIdx.map((i) => row[i]));
  const keyRec = (row: Value[]) => Object.fromEntries(pkNames.map((n, k) => [n, row[pkIdx[k]]])) as Record<string, Value>;
  const rawRow = (j: number): Value[] | undefined => { version; return cache.row(j); };

  function getRow(i: number): Value[] | undefined {
    const st = cs.state;
    if (i < nNew) {
      const ins = st.inserts[nNew - 1 - i];
      return gridCols.map((c) => ins[c.name] as Value);
    }
    const raw = rawRow(i - nNew);
    if (!raw || !editable) return raw;
    if (!Object.keys(st.updates).length) return raw;
    const u = st.updates[keyOf(raw)];
    if (!u) return raw;
    return raw.map((v, c) => (gridCols[c].name in u.set ? u.set[gridCols[c].name] : v));
  }
  function rowFlag(i: number) {
    if (i < nNew) return 'new' as const;
    if (!editable) return undefined;
    if (!Object.keys(cs.state.deletes).length) return undefined;
    const raw = rawRow(i - nNew);
    return raw && cs.state.deletes[keyOf(raw)] ? ('deleted' as const) : undefined;
  }
  function cellDirty(i: number, c: number) {
    if (i < nNew) return cs.state.inserts[nNew - 1 - i][gridCols[c].name] !== undefined;
    if (!Object.keys(cs.state.updates).length) return false;
    const raw = rawRow(i - nNew);
    return !!raw && gridCols[c].name in (cs.state.updates[keyOf(raw)]?.set ?? {});
  }
  const rowLabel = (i: number) => String(i - nNew + 1);

  // ---- editing -------------------------------------------------------------------------
  function handleEdits(edits: CellEdit[]) {
    if (!editable) return;
    const cells: Parameters<ChangeSet['setCells']>[0] = [];
    const fresh: Parameters<ChangeSet['setCells']>[1] = [];
    for (const e of edits) {
      if (e.r < nNew) { fresh.push({ index: nNew - 1 - e.r, col: e.column.name, value: e.value }); continue; }
      const raw = rawRow(e.r - nNew);
      if (!raw) continue;
      cells.push({ keyStr: keyOf(raw), key: keyRec(raw), col: e.column.name, value: e.value, orig: raw[e.c] });
    }
    cs.setCells(cells, fresh);
  }

  function rowsFromCtx(rows: number[]) {
    const out: { keyStr: string; key: Record<string, Value> }[] = [];
    const fresh: number[] = [];
    for (const r of rows) {
      if (r < nNew) { fresh.push(nNew - 1 - r); continue; }
      const raw = rawRow(r - nNew);
      if (raw) out.push({ keyStr: keyOf(raw), key: keyRec(raw) });
    }
    return { existing: out, fresh };
  }

  function addFilter(column: string, op: 'eq' | 'neq', value: Value | undefined) {
    const f: FilterItem = value === null || value === undefined
      ? { id: crypto.randomUUID(), column, op: op === 'eq' ? 'is_null' : 'not_null' }
      : { id: crypto.randomUUID(), column, op, value };
    S.fmode = 'chips';
    S.filters = [...S.filters, f];
  }

  function onAction(a: GridAction, ctx: ActionCtx) {
    switch (a) {
      case 'filter-eq': return addFilter(ctx.column.name, 'eq', ctx.value);
      case 'filter-neq': return addFilter(ctx.column.name, 'neq', ctx.value);
      case 'detail': S.detail = true; return;
      case 'delete': {
        if (!editable) return;
        const { existing, fresh } = rowsFromCtx(ctx.rows);
        if (existing.length) cs.markDelete(existing);
        for (const idx of fresh.sort((x, y) => y - x)) cs.removeInsert(idx);
        return;
      }
      case 'restore': {
        const { existing } = rowsFromCtx(ctx.rows);
        cs.unmarkDelete(existing.map((x) => x.keyStr));
        return;
      }
      case 'duplicate': {
        if (!editable) return;
        const copies: Record<string, Value>[] = [];
        for (const r of ctx.rows) {
          const row = getRow(r);
          if (!row) continue;
          const rec: Record<string, Value> = {};
          gridCols.forEach((c, i) => { if (!c.pk && row[i] !== undefined) rec[c.name] = row[i]; });
          copies.push(rec);
        }
        for (const rec of copies) cs.addInsert(rec);
        void tick().then(() => { grid?.scrollToRow(0); grid?.selectCell(0, 0); });
        return;
      }
    }
  }

  function addRow() {
    if (!editable) { toast('info', readOnlyReason || 'This table is read-only.'); return; }
    S.view = 'data';
    cs.addInsert({});
    void tick().then(() => {
      grid?.scrollToRow(0);
      const p = Math.max(0, (grid?.visibleColumns() ?? []).findIndex((d) => !gridCols[d]?.pk));
      grid?.selectCell(0, p);
      grid?.startEdit(0, p);
    });
  }

  let sel = $state<SelectionInfo | null>(null);
  function deleteSelected() {
    if (!sel || !editable) return;
    const rows: number[] = [];
    for (let r = sel.r0; r <= sel.r1; r++) rows.push(r);
    onAction('delete', { rows, r: sel.active.r, c: sel.active.c, column: gridCols[sel.active.c], value: undefined });
  }

  // ---- pending changes tray ----------------------------------------------------------
  let expanded = $state(false);
  let sqlLines = $state<string[] | null>(null);
  let sqlError = $state('');
  let sqlLoading = $state(false);
  let applying = $state(false);
  let applyError = $state('');

  $effect(() => {
    const open = expanded && cs.count > 0;
    const changes = open ? cs.toChanges() : [];
    if (!open) { sqlLines = null; sqlError = ''; return; }
    sqlLoading = true;
    const t = setTimeout(async () => {
      try {
        const r = await api.applyChanges({ connectionId, path, changes, dryRun: true });
        sqlLines = r.statements; sqlError = '';
      } catch (e: any) { sqlError = e?.message ?? String(e); sqlLines = null; }
      sqlLoading = false;
    }, 150);
    return () => clearTimeout(t);
  });

  $effect(() => { tab.dirty = cs.count > 0; });

  async function apply() {
    if (applying) return;
    if (!cs.count) { toast('info', 'No pending changes'); return; }
    if (readOnlyReason) { toast('error', readOnlyReason); return; }
    const changes: RowChange[] = cs.toChanges();
    applyError = '';
    applying = true;
    try {
      let statements: string[] = [];
      try { statements = (await api.applyChanges({ connectionId, path, changes, dryRun: true })).statements; }
      catch (e: any) { applyError = e?.message ?? String(e); return; }
      const prod = conn?.env === 'prod';
      const nDel = cs.nDeletes;
      if (prod && (ws.settings.confirmWritesOnProd || nDel > 0)) {
        const ok = await confirmAction({
          title: `Apply ${changes.length} ${changes.length === 1 ? 'change' : 'changes'} to ${conn?.name ?? 'prod'}?`,
          body: `This connection is marked prod. These statements will run on ${path.join('.')}${nDel ? ` and delete ${nDel} ${nDel === 1 ? 'row' : 'rows'}` : ''}.`,
          code: statements.join('\n'), danger: true, confirmLabel: 'Apply changes',
        });
        if (!ok) return;
      }
      await api.applyChanges({ connectionId, path, changes, dryRun: false });
      cs.clear();
      expanded = false;
      toast('success', `Applied ${changes.length} ${changes.length === 1 ? 'change' : 'changes'}`);
      refresh();
    } catch (e: any) {
      applyError = e?.message ?? String(e);
      toast('error', `Changes were not applied. ${applyError}`);
    } finally {
      applying = false;
    }
  }

  async function discard() {
    if (!cs.count) return;
    if (cs.count > 3 && !(await confirmAction({ title: `Discard ${cs.count} changes?`, body: 'Your edits will be lost.', danger: true, confirmLabel: 'Discard' }))) return;
    cs.clear();
    expanded = false;
    applyError = '';
  }

  // ---- toolbar actions ---------------------------------------------------------------
  let filterBar = $state<{ focusFilter: () => void }>();
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let exportBtn = $state<HTMLButtonElement>();
  let importFile = $state<{ name: string; contents: string } | null>(null);

  function openInQuery() {
    const sql = selectSql({ path, kind: conn?.kind, filters: activeFilters, sort: S.sort, limit: ws.settings.rowLimit });
    ws.newQueryTab(connectionId, sql);
  }

  function loadedRowsMerged(): Value[][] {
    const out: Value[][] = [];
    for (let i = 0; i < rowCount; i++) { const r = getRow(i); if (r) out.push(r.map((v) => (v === undefined ? null : v))); }
    return out;
  }

  async function fetchAll(): Promise<Value[][] | null> {
    const rows: Value[][] = [];
    let cancelled = false;
    ws.busy = { label: 'Exporting rows', startedAt: Date.now(), cancel: () => { cancelled = true; } };
    try {
      const size = 5000;
      for (let off = 0; ; off += size) {
        if (cancelled) return null;
        const res = await api.fetchRows({ connectionId, path, request: { offset: off, limit: size, sort: S.sort, filters: activeFilters } });
        rows.push(...res.rows);
        ws.busy = { ...ws.busy!, label: `Exporting rows (${rows.length.toLocaleString()}${totalKnown ? ' of ' + totalKnown.toLocaleString() : ''})` };
        if (res.rows.length < size) break;
      }
      return rows;
    } catch (e: any) {
      toast('error', `Export failed. ${e?.message ?? e}`);
      return null;
    } finally { ws.busy = null; }
  }

  async function doExport(scope: 'loaded' | 'all' | 'selection', fmt: ExportFormat) {
    const names = gridCols.map((c) => c.name);
    let rows: Value[][] | null;
    let colNames = names;
    if (scope === 'selection' && sel) {
      colNames = sel.cols.map((c) => names[c]);
      rows = [];
      for (let r = sel.r0; r <= sel.r1; r++) { const row = getRow(r); if (row) rows.push(sel.cols.map((c) => row[c] ?? null)); }
    } else rows = scope === 'all' ? await fetchAll() : loadedRowsMerged();
    if (!rows) return;
    try {
      const p = await exportToFile(fmt, path.at(-1) ?? 'table', colNames, rows, { path, dbKind: conn?.kind });
      if (p) toast('success', `Exported ${rows.length.toLocaleString()} rows to ${p}`);
    } catch (e: any) { toast('error', `Export failed. ${e?.message ?? e}`); }
  }

  function exportMenu() {
    const r = exportBtn?.getBoundingClientRect();
    const fm = (scope: 'loaded' | 'all' | 'selection') => FORMATS.map((f) => ({ label: f.label, run: () => doExport(scope, f.id) }));
    const loaded = loadedRowsLen();
    menu = {
      x: r?.left ?? 100, y: (r?.bottom ?? 60) + 4,
      items: [
        { label: `Loaded rows (${loaded.toLocaleString()})`, children: fm('loaded') },
        { label: totalKnown != null ? `All matching rows (${totalKnown.toLocaleString()})` : 'All matching rows', children: fm('all') },
        ...(sel && sel.cells > 1 ? [{ label: `Selection (${(sel.r1 - sel.r0 + 1).toLocaleString()} rows)`, children: fm('selection') }] : []),
      ],
    };
  }
  const loadedRowsLen = () => { let n = 0; for (const p of cache.pages.values()) n += p.length; return n + nNew; };

  async function startImport() {
    if (!editable) { toast('info', readOnlyReason); return; }
    try {
      const f = await api.openFile({ extensions: ['csv', 'tsv', 'json', 'ndjson', 'jsonl'] });
      if (f) importFile = f;
    } catch (e: any) { toast('error', e?.message ?? 'Could not open the file'); }
  }

  // ---- controller + shortcuts ----------------------------------------------------------
  const ctl: TableController = {
    refresh, apply: () => void apply(), addRow, exportMenu, discard: () => void discard(),
    focusFilter: () => { S.view = 'data'; filterBar?.focusFilter(); },
    undo: () => { cs.undo(); }, redo: () => { cs.redo(); },
  };
  $effect(() => {
    controllers.set(tab.id, ctl);
    return () => { if (controllers.get(tab.id) === ctl) controllers.delete(tab.id); };
  });

  function onkeydown(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t.matches('input, textarea, select, [contenteditable]')) return;
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'z') { e.preventDefault(); if (e.shiftKey) cs.redo(); else cs.undo(); }
    else if (mod && e.key.toLowerCase() === 'y') { e.preventDefault(); cs.redo(); }
  }

  // Status bar text for the active tab.
  let visFirst = $state(0);
  let visLast = $state(40);
  $effect(() => {
    if (ws.activeTabId === tab.id) ws.statusText = `${totalKnown != null ? totalKnown.toLocaleString() + ' rows' : rowCount.toLocaleString() + '+ rows'}${cache.durationMs ? ` · ${Math.round(cache.durationMs)} ms` : ''}`;
  });
  const countLabel = $derived.by(() => {
    version;
    if (!baseCount && !nNew) return loading ? 'Loading…' : '0 rows';
    const f = Math.max(1, visFirst - nNew + 1);
    const l = Math.max(f, Math.min(baseCount, visLast - nNew + 1));
    return totalKnown != null ? `${f.toLocaleString()}–${Math.min(l, totalKnown).toLocaleString()} of ${totalKnown.toLocaleString()}` : `${f.toLocaleString()}–${l.toLocaleString()}+`;
  });

  const chartResult = $derived.by<QueryResult | null>(() => {
    if (S.view !== 'chart') return null;
    version;
    return { columns: cols, rows: cache.loadedRows(5000), durationMs: cache.durationMs, truncated: (totalKnown ?? 0) > 5000 };
  });

  const detailRow = $derived(sel ? getRow(sel.active.r) : undefined);
  const crumbs = $derived([conn?.name ?? 'Connection', ...path]);
  const hasFilters = $derived(activeFilters.length > 0);
  const viewTabs = [
    { id: 'data', label: 'Data', icon: Table2 },
    { id: 'structure', label: 'Structure', icon: TableProperties },
    { id: 'chart', label: 'Chart', icon: ChartColumn },
  ] as const;
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="tv" {onkeydown}>
  <div class="bar1">
    <nav class="crumbs" aria-label="Location">
      {#each crumbs as c, i}
        {#if i > 0}<ChevronRight size={12} class="sep" />{/if}
        <span class:last={i === crumbs.length - 1}>{c}</span>
      {/each}
      {#if conn}<span class="badge badge-{conn.env}">{conn.env}</span>{/if}
    </nav>
    <span class="sp"></span>
    <div class="seg" role="tablist" aria-label="View">
      {#each viewTabs as t}
        <button type="button" role="tab" aria-selected={S.view === t.id} class:on={S.view === t.id} onclick={() => (S.view = t.id)}><t.icon size={13} strokeWidth={1.75} /> {t.label}</button>
      {/each}
    </div>
  </div>

  {#if S.view === 'data'}
    <div class="bar2">
      <FilterBar
        bind:this={filterBar} columns={gridCols} filters={S.filters} where={S.where} mode={S.fmode}
        onChange={(n) => { S.filters = n.filters; S.where = n.where; S.fmode = n.mode; }}
      />
    </div>
    <div class="bar3">
      <button type="button" class="btn btn-ghost" onclick={refresh} title="Refresh ({formatShortcut('Mod+R').join('+')})"><RefreshCw size={14} class={loading ? 'spin' : ''} /> Refresh</button>
      <span class="count num" aria-live="polite">{countLabel}</span>
      <span class="sp"></span>
      <button type="button" class="btn" onclick={addRow} disabled={!editable} title={readOnlyReason || `Add row (${formatShortcut('Mod+I').join('+')})`}><Plus size={14} /> Add row</button>
      <button type="button" class="btn" onclick={deleteSelected} disabled={!editable || !sel} title={readOnlyReason || 'Delete selected rows (Delete)'}><Trash2 size={14} /> Delete{sel && sel.r1 > sel.r0 ? ` ${sel.r1 - sel.r0 + 1} rows` : ''}</button>
      <span class="vr"></span>
      <button bind:this={exportBtn} type="button" class="btn btn-ghost" onclick={exportMenu} aria-haspopup="menu" title="Export ({formatShortcut('Mod+E').join('+')})"><Download size={14} /> Export</button>
      <button type="button" class="btn btn-ghost" onclick={startImport} disabled={!editable} title={readOnlyReason || 'Import CSV or JSON'}><Upload size={14} /> Import</button>
      <button type="button" class="btn btn-ghost" onclick={openInQuery} title="Open the equivalent SELECT in a query tab"><Play size={14} /> Open in query</button>
      <button type="button" class="btn btn-icon" class:on={S.detail} onclick={() => (S.detail = !S.detail)} aria-pressed={S.detail} aria-label="Toggle row detail" title="Row detail (Space)"><PanelRight size={15} /></button>
    </div>
    {#if info && readOnlyReason}
      <div class="hint" role="note"><Info size={13} /> {readOnlyReason}</div>
    {/if}
    {#if loadError || infoError}
      <div class="errbar" role="alert">
        <TriangleAlert size={14} /> <span class="et">{loadError || infoError}</span>
        <button type="button" class="btn" onclick={() => { loadError = ''; if (!info) void init(); else refresh(); }}>Retry</button>
      </div>
    {/if}

    <div class="main">
      <div class="gridpane">
        <DataGrid
          bind:this={grid} columns={gridCols} {rowCount} {getRow} {editable} {rowFlag} {cellDirty} {rowLabel}
          sort={S.sort} onSort={(s) => (S.sort = s)} bind:layout={S.layout}
          onSelectionChange={(s) => (sel = s)} onEdit={handleEdits} {onAction}
          onRange={(f, l) => { visFirst = f; visLast = l; onRange(f, l); }}
          onOpenDetail={() => (S.detail = !S.detail)}
          scroll={initialScroll} onScroll={(top, left) => { S.scroll = { top, left }; }}
          dbKind={conn?.kind} tablePath={path} loading={loading || !ready}
        >
          {#snippet empty()}
            <div class="emp">
              {#if hasFilters}
                <strong>No rows match these filters</strong>
                <span class="muted">Loosen a filter or clear them to see every row.</span>
                <button type="button" class="btn" onclick={() => { S.filters = []; S.where = ''; }}>Clear filters</button>
              {:else}
                <strong>This table is empty</strong>
                <span class="muted">Add the first row, or import a CSV or JSON file.</span>
                <button type="button" class="btn btn-primary" onclick={addRow} disabled={!editable}><Plus size={14} /> Add row</button>
              {/if}
            </div>
          {/snippet}
        </DataGrid>
      </div>
      {#if S.detail}
        <RowDetail
          columns={gridCols} row={detailRow} index={sel ? Math.max(0, sel.active.r - nNew) : 0} label={sel ? `Row ${(sel.active.r - nNew + 1).toLocaleString()}` : 'Row'}
          flag={sel ? rowFlag(sel.active.r) : undefined} {editable}
          dirty={(c) => (sel ? cellDirty(sel.active.r, c) : false)}
          onEdit={(c, value) => { if (sel) handleEdits([{ r: sel.active.r, c, column: gridCols[c], value, old: detailRow?.[c] }]); }}
          onClose={() => { S.detail = false; grid?.focus(); }} bind:width={S.detailW}
        />
      {/if}
    </div>
  {:else if S.view === 'structure'}
    <div class="struct">
      {#if !info}
        <p class="muted pad">{infoError || 'Loading structure…'}</p>
      {:else}
        <table class="st">
          <thead><tr><th>Column</th><th>Type</th><th>Null</th><th>Default</th><th>Key</th><th>References</th><th>Comment</th></tr></thead>
          <tbody>
            {#each info.columns as c}
              <tr>
                <td class="mono strong">{c.name}</td><td class="mono type">{c.dataType}</td>
                <td>{c.nullable ? 'yes' : 'no'}</td>
                <td class="mono">{c.defaultValue ?? ''}</td>
                <td>{#if pkNames.includes(c.name)}<span class="chip chip-accent"><KeyRound size={11} /> PK</span>{/if}</td>
                <td class="mono">{c.foreignKey ? `${c.foreignKey.path.join('.')}.${c.foreignKey.column}` : ''}</td>
                <td class="muted">{c.comment ?? ''}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if info.indexes.length}
          <h3>Indexes</h3>
          <table class="st">
            <thead><tr><th>Name</th><th>Columns</th><th>Unique</th></tr></thead>
            <tbody>{#each info.indexes as ix}<tr><td class="mono strong">{ix.name}</td><td class="mono">{ix.columns.join(', ')}</td><td>{ix.unique || ix.primary ? 'yes' : ''}</td></tr>{/each}</tbody>
          </table>
        {/if}
        {#if info.ddl}<h3>Definition</h3><pre class="ddl mono selectable">{info.ddl}</pre>{/if}
      {/if}
    </div>
  {:else}
    <div class="chartpane">
      {#if chartResult && chartResult.rows.length}
        {#if chartResult.truncated}<div class="hint"><Info size={13} /> Charting the first 5,000 loaded rows.</div>{/if}
        <ChartView result={chartResult} />
      {:else}
        <p class="muted pad">Load some rows in the Data view first, then come back to chart them.</p>
      {/if}
    </div>
  {/if}

  {#if cs.count > 0}
    <PendingTray
      changes={cs} sql={sqlLines} {sqlError} loading={sqlLoading} {applying} error={applyError} {readOnlyReason}
      onApply={apply} onDiscard={discard} bind:expanded
    />
  {/if}
</div>

{#if menu}<GridMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}
{#if importFile && conn}
  <ImportDialog
    file={importFile} connectionId={connectionId} {path} columns={gridCols}
    onClose={() => (importFile = null)} onDone={(n) => { toast('success', `Imported ${n.toLocaleString()} rows`); refresh(); }}
  />
{/if}

<style>
  .tv { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); outline: none; }
  .bar1 { display: flex; align-items: center; gap: 8px; padding: 6px 12px; min-height: 40px; }
  .crumbs { display: flex; align-items: center; gap: 4px; min-width: 0; color: var(--muted); font-size: var(--fs); white-space: nowrap; overflow: hidden; }
  .crumbs :global(.sep) { color: var(--faint); flex: none; }
  .crumbs .last { color: var(--text); font-weight: 500; }
  .crumbs .badge { margin-left: 6px; }
  .sp { flex: 1; }
  .seg { display: inline-flex; background: var(--hover); border-radius: var(--r); padding: 2px; flex: none; }
  .seg button { display: inline-flex; align-items: center; gap: 4px; border: 0; background: transparent; color: var(--muted); height: 22px; padding: 0 9px; border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--surface-3); color: var(--text); box-shadow: 0 0 0 1px var(--line-strong); }
  .bar2 { display: flex; align-items: center; padding: 0 12px 6px; min-height: 30px; }
  .bar3 { display: flex; align-items: center; gap: 4px; padding: 4px 8px 4px 12px; border-top: 1px solid var(--line); border-bottom: 1px solid var(--line); flex-wrap: wrap; background: var(--surface-1); }
  .bar3 .btn { height: 26px; }
  .count { color: var(--text-2); font-size: var(--fs-sm); margin-left: 8px; }
  .vr { width: 1px; height: 16px; background: var(--line-strong); margin: 0 4px; }
  .btn-icon.on { color: var(--accent); background: var(--accent-soft); }
  .bar3 :global(.spin) { animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .hint { display: flex; align-items: center; gap: 6px; padding: 5px 12px; font-size: var(--fs-sm); color: var(--muted); background: var(--surface-1); border-bottom: 1px solid var(--line); }
  .errbar { display: flex; align-items: center; gap: 8px; padding: 6px 12px; background: var(--danger-soft); color: var(--danger); font-size: var(--fs-sm); }
  .et { flex: 1; min-width: 0; user-select: text; }
  .errbar .btn { height: 24px; }
  .main { flex: 1; display: flex; min-height: 0; }
  .gridpane { flex: 1; min-width: 0; min-height: 0; position: relative; }
  .emp { display: flex; flex-direction: column; align-items: center; gap: 6px; text-align: center; padding: 24px; }
  .emp strong { font-size: var(--fs-title); font-weight: 500; }
  .emp .btn { margin-top: 6px; }
  .struct, .chartpane { flex: 1; overflow: auto; min-height: 0; padding: 12px 16px; position: relative; }
  .chartpane { padding: 0; }
  .pad { padding: 16px; }
  .st { border-collapse: collapse; width: 100%; font-size: var(--fs-sm); }
  .st th { text-align: left; font-weight: 500; color: var(--muted); padding: 6px 12px 6px 0; border-bottom: 1px solid var(--line-strong); position: sticky; top: 0; background: var(--surface-2); }
  .st td { padding: 6px 12px 6px 0; border-bottom: 1px solid var(--line); vertical-align: middle; }
  .st .strong { font-weight: 500; }
  .st .type { color: var(--syn-kw); }
  h3 { font-size: var(--fs-sm); font-weight: 500; color: var(--text-2); margin: 20px 0 8px; }
  .ddl { background: var(--surface-1); border: 1px solid var(--line); border-radius: var(--r); padding: 10px 12px; overflow: auto; user-select: text; white-space: pre; color: var(--text-2); }
</style>
