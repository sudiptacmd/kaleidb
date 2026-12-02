<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { api, uid, type BrowseResult, type Filter, type RowChange, type TableInfo, type Value } from '../api';
  import { ws, type Tab } from '../state/workspace.svelte';
  import { confirmAction } from '../state/dialogs.svelte';
  import { toast } from '../state/commands.svelte';
  import ResultGrid from '../grid/ResultGrid.svelte';
  import JsonTree from './JsonTree.svelte';
  import JsonEditor from './JsonEditor.svelte';
  import Skeleton from './parts/Skeleton.svelte';
  import ErrorState from './parts/ErrorState.svelte';
  import EmptyState from './parts/EmptyState.svelte';
  import { bsonKind, deepEqual, parseJsonText, typeName } from './jsonutil';
  import { copyText, fmtNum, humanError } from './util';
  import { listen, registerNosqlCommands } from './bus';
  import { Plus, RefreshCw, Trash2, Copy, ChevronLeft, ChevronRight, ArrowDownAZ, ArrowUpAZ, SquareTerminal, FileJson, Filter as FilterIcon, X } from 'lucide-svelte';

  let { tab }: { tab: Tab } = $props();
  registerNosqlCommands();

  type View = 'documents' | 'table' | 'schema';
  const PAGE_SIZES = [10, 25, 50, 100];

  const connId = $derived(tab.connectionId ?? '');
  const path = $derived(tab.path ?? []);
  const db = $derived(path[0] ?? '');
  const coll = $derived(path[1] ?? '');
  const conn = $derived(ws.connection(tab.connectionId));
  const readOnly = $derived(!!conn?.readOnly);
  const isProd = $derived(conn?.env === 'prod');

  // Persisted per tab so switching tabs keeps your place.
  let view = $state<View>(tab.state.view ?? 'documents');
  let page = $state<number>(tab.state.page ?? 0);
  let pageSize = $state<number>(tab.state.pageSize ?? 25);
  let filterDraft = $state<string>(tab.state.filterText ?? '');
  let filterApplied = $state<Record<string, any> | null>(tab.state.filter ?? null);
  let sortField = $state<string>(tab.state.sortField ?? '');
  let sortDir = $state<'asc' | 'desc'>(tab.state.sortDir ?? 'asc');
  $effect(() => {
    tab.state.view = view; tab.state.page = page; tab.state.pageSize = pageSize;
    tab.state.filterText = filterDraft; tab.state.filter = filterApplied;
    tab.state.sortField = sortField; tab.state.sortDir = sortDir;
  });

  let result = $state<BrowseResult | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let seq = 0;
  let drafts = $state<Record<number, any>>({});
  let expanded = $state<Record<number, boolean>>({});

  const filterCheck = $derived(filterDraft.trim() === '' ? null : parseJsonText(filterDraft));
  const filterInvalid = $derived(
    filterCheck !== null && (!filterCheck.ok || typeof filterCheck.value !== 'object' || Array.isArray(filterCheck.value) || filterCheck.value === null),
  );
  const filterError = $derived(
    filterCheck === null ? '' : !filterCheck.ok ? filterCheck.error : filterInvalid ? 'A filter must be a JSON object' : '',
  );

  async function load() {
    const my = ++seq;
    loading = true; error = null;
    const filters: Filter[] = filterApplied && Object.keys(filterApplied).length ? [{ column: '', op: 'raw', value: filterApplied as Value }] : [];
    try {
      const r = await api.fetchRows({
        connectionId: connId, path,
        request: { offset: page * pageSize, limit: pageSize, sort: sortField ? [{ column: sortField, dir: sortDir }] : [], filters },
      });
      if (my !== seq) return;
      result = r;
      drafts = {}; expanded = {};
      ws.statusText = `${fmtNum(r.rows.length)} documents${r.totalRows != null ? ` of ${fmtNum(r.totalRows)}` : ''} · ${Math.round(r.durationMs)} ms`;
    } catch (e) {
      if (my !== seq) return;
      error = humanError(e);
    } finally {
      if (my === seq) loading = false;
    }
  }

  // Reload whenever the query inputs change.
  $effect(() => {
    void [connId, coll, page, pageSize, sortField, sortDir, filterApplied];
    untrack(load);
  });
  onDestroy(() => { if (ws.activeTabId === tab.id) ws.statusText = ''; });

  const docs = $derived.by(() => {
    if (!result) return [] as Record<string, any>[];
    const cols = result.columns;
    return result.rows.map((row) => {
      const d: Record<string, any> = {};
      cols.forEach((c, i) => { if (row[i] !== null && row[i] !== undefined) d[c.name] = row[i]; });
      return d;
    });
  });
  const fieldNames = $derived(result ? result.columns.map((c) => c.name) : []);
  const total = $derived(result?.totalRows ?? null);
  const pageStart = $derived(page * pageSize + 1);
  const pageEnd = $derived(page * pageSize + (result?.rows.length ?? 0));
  const hasNext = $derived(total != null ? pageEnd < total : (result?.rows.length ?? 0) === pageSize);

  function applyFilter() {
    if (filterInvalid || (filterCheck && !filterCheck.ok)) return;
    page = 0;
    filterApplied = filterCheck && filterCheck.ok ? filterCheck.value : null;
  }
  function setFilter(obj: Record<string, any> | null) {
    filterDraft = obj ? JSON.stringify(obj) : '';
    page = 0;
    filterApplied = obj;
  }

  const chips = $derived.by(() => {
    const out: { label: string; filter: Record<string, any> }[] = [];
    const first = docs[0];
    if (!first) return out;
    const names = Object.keys(first).filter((k) => k !== '_id');
    for (const k of names.slice(0, 2)) out.push({ label: `${k} exists`, filter: { [k]: { $exists: true } } });
    for (const k of names) {
      const v = first[k];
      if (out.length >= 5) break;
      if ((typeof v === 'string' && v.length < 24) || typeof v === 'boolean') out.push({ label: `${k} = ${JSON.stringify(v)}`, filter: { [k]: v } });
    }
    return out;
  });

  function mongoCollRef() {
    return /^[A-Za-z_][A-Za-z0-9_]*$/.test(coll) ? `db.${coll}` : `db.getCollection(${JSON.stringify(coll)})`;
  }
  function openInQuery() {
    const f = filterApplied && Object.keys(filterApplied).length ? JSON.stringify(filterApplied) : '{}';
    const q = `${mongoCollRef()}.find(${f})${sortField ? `.sort({ ${JSON.stringify(sortField)}: ${sortDir === 'asc' ? 1 : -1} })` : ''}`;
    ws.newQueryTab(connId, q);
  }

  // ---- editing ----
  function idLabel(d: Record<string, any>): string {
    const id = d._id;
    const b = bsonKind(id);
    if (b) return b.inner;
    return id === undefined ? '(no _id)' : typeof id === 'string' ? id : JSON.stringify(id);
  }
  const dirty = (i: number) => drafts[i] !== undefined && !deepEqual(drafts[i], docs[i]);

  function change(i: number, next: any) { drafts[i] = next; }

  async function confirmAndApply(change: RowChange, title: string, body: string | undefined, label: string, danger: boolean): Promise<boolean> {
    try {
      const dry = await api.applyChanges({ connectionId: connId, path, changes: [change], dryRun: true });
      const ok = await confirmAction({ title: isProd ? `${title} on production?` : title, body, code: dry.statements.join('\n'), confirmLabel: label, danger: danger || isProd });
      if (!ok) return false;
      const res = await api.applyChanges({ connectionId: connId, path, changes: [change], dryRun: false });
      toast('success', res.applied === 1 ? 'Document updated' : `${res.applied} documents changed`);
      return true;
    } catch (e) {
      toast('error', humanError(e));
      return false;
    }
  }

  async function saveDoc(i: number) {
    const orig = docs[i], next = drafts[i];
    if (!next) return;
    if (!deepEqual(orig._id, next._id)) {
      toast('error', 'The _id field cannot be changed. Revert it or insert a new document.');
      return;
    }
    const set: Record<string, Value> = {};
    const removed: string[] = [];
    for (const k of Object.keys(next)) if (k !== '_id' && !deepEqual(next[k], orig[k])) set[k] = next[k];
    for (const k of Object.keys(orig)) if (k !== '_id' && !(k in next)) { set[k] = null; removed.push(k); }
    if (!Object.keys(set).length) { delete drafts[i]; return; }
    const body = removed.length ? `Removed fields (${removed.join(', ')}) are written as null; the contract has no unset operation yet.` : undefined;
    if (await confirmAndApply({ type: 'update', key: { _id: orig._id }, set }, 'Update 1 document?', body, 'Apply change', false)) load();
  }

  async function deleteDoc(i: number) {
    const d = docs[i];
    if (await confirmAndApply({ type: 'delete', key: { _id: d._id } }, 'Delete 1 document?', 'This cannot be undone.', 'Delete document', true)) load();
  }

  let inserting = $state(false);
  let insertText = $state('{\n  \n}');
  let insertValid = $state(false);
  function startInsert() { if (readOnly) { toast('warning', 'This connection is read-only.'); return; } inserting = true; view = 'documents'; }
  async function doInsert() {
    const r = parseJsonText(insertText);
    if (!r.ok) return;
    if (await confirmAndApply({ type: 'insert', values: r.value }, 'Insert 1 document?', undefined, 'Insert document', false)) {
      inserting = false; insertText = '{\n  \n}';
      load();
    }
  }

  // ---- schema ----
  interface FieldStat { name: string; declared?: string; types: { type: string; count: number }[]; missing: number; sample: number }
  let schema = $state<{ stats: FieldStat[]; info: TableInfo | null; n: number } | null>(null);
  let schemaLoading = $state(false);
  let schemaError = $state<string | null>(null);

  async function loadSchema() {
    schemaLoading = true; schemaError = null;
    try {
      const filters: Filter[] = filterApplied && Object.keys(filterApplied).length ? [{ column: '', op: 'raw', value: filterApplied as Value }] : [];
      const [info, sample] = await Promise.all([
        api.describe({ connectionId: connId, path }).catch(() => null),
        api.fetchRows({ connectionId: connId, path, request: { offset: 0, limit: 500, sort: [], filters } }),
      ]);
      const n = sample.rows.length;
      const stats: FieldStat[] = sample.columns.map((c, ci) => {
        const counts = new Map<string, number>();
        let missing = 0;
        for (const row of sample.rows) {
          const v = row[ci];
          if (v === null || v === undefined) missing++;
          else counts.set(typeName(v), (counts.get(typeName(v)) ?? 0) + 1);
        }
        const declared = info?.columns.find((x) => x.name === c.name)?.dataType;
        return { name: c.name, declared, missing, sample: n, types: [...counts].map(([type, count]) => ({ type, count })).sort((a, b) => b.count - a.count) };
      });
      // Fields the server knows about but the sample never showed.
      for (const c of info?.columns ?? []) if (!stats.find((s) => s.name === c.name)) stats.push({ name: c.name, declared: c.dataType, types: [], missing: n, sample: n });
      stats.sort((a, b) => (a.name === '_id' ? -1 : b.name === '_id' ? 1 : a.missing - b.missing || a.name.localeCompare(b.name)));
      schema = { stats, info, n };
    } catch (e) {
      schemaError = humanError(e);
    } finally {
      schemaLoading = false;
    }
  }
  $effect(() => {
    if (view === 'schema') { void [connId, coll, filterApplied]; untrack(loadSchema); }
  });

  const typeColor: Record<string, string> = {
    string: 'var(--syn-str)', int: 'var(--syn-num)', double: 'var(--syn-num)', Long: 'var(--syn-num)', Decimal: 'var(--syn-num)',
    boolean: 'var(--syn-kw)', ObjectId: 'var(--syn-fn)', Date: 'var(--info)', object: 'var(--text-2)', array: 'var(--muted)', Binary: 'var(--warning)', UUID: 'var(--syn-fn)',
  };
  const pct = (a: number, b: number) => (b ? Math.round((a / b) * 100) : 0);

  onMount(() => listen(() => tab.id, (cmd) => {
    if (cmd === 'mongo.insert') startInsert();
    if (cmd === 'mongo.refresh') load();
  }));
</script>

<div class="cv">
  <header class="top">
    <div class="seg" role="tablist" aria-label="View">
      {#each [['documents', 'Documents'], ['table', 'Table'], ['schema', 'Schema']] as [v, l]}
        <button role="tab" aria-selected={view === v} class:on={view === v} onclick={() => (view = v as View)}>{l}</button>
      {/each}
    </div>
    <span class="ctx mono muted">{db}.{coll}</span>
    {#if readOnly}<span class="badge badge-local" title="Writes are blocked on this connection">Read-only</span>{/if}
    <span class="sp"></span>
    <button class="btn btn-ghost btn-icon" aria-label="Refresh" title="Refresh" onclick={() => (view === 'schema' ? loadSchema() : load())}><RefreshCw size={14} strokeWidth={1.75} /></button>
    <button class="btn btn-primary" onclick={startInsert} disabled={readOnly}><Plus size={14} strokeWidth={1.75} />Insert document</button>
  </header>

  <div class="fbar">
    <FilterIcon size={14} strokeWidth={1.75} class="fi" />
    <div class="fin">
      <input
        class="input mono" class:bad={!!filterError} spellcheck="false" autocomplete="off"
        placeholder={'Filter, e.g. { "status": "active", "age": { "$gt": 30 } }'}
        bind:value={filterDraft}
        onkeydown={(e) => { if (e.key === 'Enter') applyFilter(); }}
        aria-label="Mongo filter" aria-invalid={!!filterError}
      />
      {#if filterError}<span class="ferr" role="alert">{filterError}</span>{/if}
    </div>
    <button class="btn" onclick={applyFilter} disabled={!!filterError}>Apply</button>
    {#if filterApplied}<button class="btn btn-ghost" onclick={() => setFilter(null)}><X size={14} />Clear</button>{/if}
    <span class="vsep"></span>
    <select class="input" bind:value={sortField} aria-label="Sort by" onchange={() => (page = 0)}>
      <option value="">Natural order</option>
      {#each fieldNames as f}<option value={f}>{f}</option>{/each}
    </select>
    <button class="btn btn-icon" aria-label={sortDir === 'asc' ? 'Ascending' : 'Descending'} title={sortDir === 'asc' ? 'Ascending' : 'Descending'} disabled={!sortField} onclick={() => (sortDir = sortDir === 'asc' ? 'desc' : 'asc')}>
      {#if sortDir === 'asc'}<ArrowDownAZ size={14} />{:else}<ArrowUpAZ size={14} />{/if}
    </button>
    <button class="btn" onclick={openInQuery} title="Open as a find() in a query tab"><SquareTerminal size={14} strokeWidth={1.75} />Open in query</button>
  </div>
  {#if chips.length && view !== 'schema'}
    <div class="chips">
      {#each chips as c}
        <button class="chip qc" onclick={() => setFilter(c.filter)}>{c.label}</button>
      {/each}
    </div>
  {/if}

  <div class="content" class:stale={loading && !!result}>
    {#if view === 'schema'}
      {#if schemaError}
        <ErrorState message={schemaError} onretry={loadSchema} />
      {:else if schemaLoading && !schema}
        <Skeleton rows={8} height={22} />
      {:else if schema && schema.stats.length === 0}
        <EmptyState title="No fields to show" hint="This collection has no documents yet. Insert one and its fields will appear here." action="Insert document" onaction={startInsert}>
          {#snippet icon()}<FileJson size={28} strokeWidth={1.5} />{/snippet}
        </EmptyState>
      {:else if schema}
        <div class="schema">
          <p class="sub muted">Inferred from a sample of {fmtNum(schema.n)} document{schema.n === 1 ? '' : 's'}. A field counts as missing when it is absent or null.</p>
          <ul>
            {#each schema.stats as f (f.name)}
              {@const present = f.sample - f.missing}
              <li>
                <div class="fl">
                  <span class="fname mono">{f.name}</span>
                  <span class="fdesc num">
                    {#if f.types.length}
                      {#each f.types as t, i}{i ? ', ' : ''}{t.type} {pct(t.count, f.sample)}%{/each}
                    {:else}no values{/if}
                    · missing {pct(f.missing, f.sample)}%
                  </span>
                </div>
                <div class="dist" role="img" aria-label={`${f.name}: ${f.types.map((t) => `${t.type} ${pct(t.count, f.sample)}%`).join(', ')}, missing ${pct(f.missing, f.sample)}%`}>
                  {#each f.types as t}
                    <span class="seg-b" style:flex={t.count} style:background={typeColor[t.type] ?? 'var(--muted)'} title={`${t.type}: ${t.count}`}></span>
                  {/each}
                  {#if f.missing}<span class="seg-b miss" style:flex={f.missing} title={`missing: ${f.missing}`}></span>{/if}
                </div>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {:else if error}
      <ErrorState message={error} onretry={load} />
    {:else if loading && !result}
      <Skeleton rows={7} height={18} />
    {:else if view === 'table' && result}
      {#if result.rows.length === 0}
        {@render empty()}
      {:else}
        <div class="grid"><ResultGrid {result} /></div>
      {/if}
    {:else if view === 'documents'}
      {#if inserting}
        <section class="ins panel">
          <div class="ih"><h3>Insert document</h3><button class="btn btn-ghost btn-icon" aria-label="Close" onclick={() => (inserting = false)}><X size={14} /></button></div>
          <JsonEditor bind:text={insertText} rows={10} onvalid={(v) => (insertValid = v)} label="New document" />
          <div class="ia">
            <span class="muted hint">You will see the generated command before anything is written.</span>
            <button class="btn btn-ghost" onclick={() => (inserting = false)}>Cancel</button>
            <button class="btn btn-primary" disabled={!insertValid} onclick={doInsert}>Review insert</button>
          </div>
        </section>
      {/if}
      {#if docs.length === 0}
        {@render empty()}
      {:else}
        <ul class="docs">
          {#each docs as d, i (i + ':' + idLabel(d))}
            <li class="card panel" class:dirty={dirty(i)}>
              <div class="ch">
                <span class="id mono" title="_id">{idLabel(d)}</span>
                <span class="sp"></span>
                <button class="btn btn-ghost btn-icon sm" aria-label="Copy document as JSON" title="Copy JSON" onclick={() => copyText(JSON.stringify(drafts[i] ?? d, null, 2), 'Document copied')}><Copy size={13} /></button>
                <button class="btn btn-ghost btn-icon sm del" aria-label="Delete document" title="Delete document" disabled={readOnly} onclick={() => deleteDoc(i)}><Trash2 size={13} /></button>
              </div>
              <JsonTree value={drafts[i] ?? d} editable={!readOnly} onchange={(n) => change(i, n)} expandDepth={expanded[i] ? 9 : 1} toolbar={false} breadcrumb={false} />
              {#if dirty(i)}
                <div class="save">
                  <span>Unsaved changes</span><span class="sp"></span>
                  <button class="btn btn-ghost" onclick={() => delete drafts[i]}>Discard</button>
                  <button class="btn btn-primary" onclick={() => saveDoc(i)}>Review and save</button>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>

  {#if view !== 'schema' && result && result.rows.length > 0}
    <footer class="pager">
      <span class="num muted">{fmtNum(pageStart)}–{fmtNum(pageEnd)}{total != null ? ` of ${fmtNum(total)}` : ''}</span>
      <span class="sp"></span>
      <label class="muted ps">Per page
        <select class="input" bind:value={pageSize} onchange={() => (page = 0)} aria-label="Documents per page">
          {#each PAGE_SIZES as s}<option value={s}>{s}</option>{/each}
        </select>
      </label>
      <button class="btn btn-icon" aria-label="Previous page" disabled={page === 0 || loading} onclick={() => page--}><ChevronLeft size={14} /></button>
      <button class="btn btn-icon" aria-label="Next page" disabled={!hasNext || loading} onclick={() => page++}><ChevronRight size={14} /></button>
    </footer>
  {/if}
</div>

{#snippet empty()}
  {#if filterApplied}
    <EmptyState title="No documents match" hint="Nothing in this collection satisfies the current filter. Loosen it or clear it to see everything." action="Clear filter" onaction={() => setFilter(null)}>
      {#snippet icon()}<FilterIcon size={28} strokeWidth={1.5} />{/snippet}
    </EmptyState>
  {:else}
    <EmptyState title="This collection is empty" hint="Insert a document to start. Its fields become the schema." action="Insert document" onaction={startInsert}>
      {#snippet icon()}<FileJson size={28} strokeWidth={1.5} />{/snippet}
    </EmptyState>
  {/if}
{/snippet}

<style>
  .cv { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); }
  .top { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line); }
  .sp { flex: 1; }
  .ctx { font-size: var(--fs-sm); }
  .seg { display: inline-flex; padding: 2px; border-radius: var(--r); background: var(--surface-1); border: 1px solid var(--line); }
  .seg button { height: 22px; padding: 0 10px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--text-2); cursor: pointer; font-size: var(--fs-sm); transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease); }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--accent-soft); color: var(--accent); font-weight: 500; }
  .fbar { display: flex; align-items: flex-start; gap: 8px; padding: 8px 12px 0; }
  .fbar :global(.fi) { margin-top: 7px; color: var(--muted); flex: none; }
  .fin { flex: 1; min-width: 160px; display: flex; flex-direction: column; gap: 2px; }
  .fin .input { width: 100%; }
  .input.bad { border-color: var(--danger); }
  .ferr { color: var(--danger); font-size: var(--fs-sm); }
  .vsep { width: 1px; align-self: stretch; background: var(--line); margin: 2px 0; }
  .chips { display: flex; gap: 6px; padding: 8px 12px 0; flex-wrap: wrap; }
  .qc { border: 0; cursor: pointer; font-family: var(--font-mono); font-size: var(--fs-micro); }
  .qc:hover { background: var(--accent-soft); color: var(--accent); }
  .content { flex: 1; min-height: 0; overflow: auto; padding: 12px; transition: opacity var(--dur) var(--ease); }
  .content.stale { opacity: 0.55; }
  .grid { height: 100%; min-height: 240px; }
  .docs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .card { overflow: hidden; }
  .card.dirty { border-color: var(--accent); }
  .ch { display: flex; align-items: center; gap: 4px; padding: 4px 8px 4px 12px; border-bottom: 1px solid var(--line); background: var(--surface-1); }
  .id { color: var(--syn-fn); font-size: var(--fs-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .btn.sm { width: 24px; height: 24px; }
  .btn.del:hover:not([disabled]) { color: var(--danger); }
  .save { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-top: 1px solid var(--line); background: var(--accent-soft); color: var(--accent); font-size: var(--fs-sm); }
  .ins { padding: 12px; margin-bottom: 12px; display: flex; flex-direction: column; gap: 8px; }
  .ih { display: flex; align-items: center; }
  .ih h3 { margin: 0; flex: 1; font-size: var(--fs-title); font-weight: 500; }
  .ia { display: flex; align-items: center; gap: 8px; }
  .hint { flex: 1; font-size: var(--fs-sm); }
  .pager { display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-top: 1px solid var(--line); font-size: var(--fs-sm); }
  .ps { display: inline-flex; align-items: center; gap: 6px; }
  .ps .input { height: 24px; }
  .schema ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; max-width: 880px; }
  .sub { margin: 0 0 12px; font-size: var(--fs-sm); }
  .fl { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; margin-bottom: 4px; }
  .fname { color: var(--text); }
  .fdesc { color: var(--muted); font-size: var(--fs-sm); text-align: right; }
  .dist { display: flex; gap: 2px; height: 8px; border-radius: var(--r-sm); overflow: hidden; background: var(--hover); }
  .seg-b { min-width: 2px; height: 100%; border-radius: 1px; }
  .seg-b.miss { background: repeating-linear-gradient(135deg, var(--line-strong) 0 3px, transparent 3px 6px); }
</style>
