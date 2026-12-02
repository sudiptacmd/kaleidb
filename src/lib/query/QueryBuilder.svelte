<script lang="ts">
  import { Table2, Plus, X, Play, CodeXml, Link2, Search, ArrowUpDown } from 'lucide-svelte';
  import type { DbKind, TableInfo } from '../api';
  import { PARADIGM } from '../api';
  import {
    AGGS, OPS, colKey, columnsOf, generate, suggestJoins, emptyBuilder, type BuilderState, type BFilter, type Agg, type BOp,
  } from './builder';
  import { formatCount } from './schemaCache';
  import { uid } from '../api';

  interface Props {
    kind?: DbKind;
    schema: string;
    tables: TableInfo[] | null;
    loading?: boolean;
    state: BuilderState;
    running?: boolean;
    onRun: (sql: string) => void;
    onOpenEditor: (sql: string) => void;
  }
  let { kind, schema, tables, loading = false, state: st = $bindable(), running = false, onRun, onOpenEditor }: Props = $props();

  const isDoc = $derived(!!kind && PARADIGM[kind] === 'document');
  const list = $derived(tables ?? []);
  const tname = (t: TableInfo) => t.path[t.path.length - 1];

  let pickerOpen = $state(false);
  let pickerQuery = $state('');
  const pickerItems = $derived(list.filter((t) => tname(t).toLowerCase().includes(pickerQuery.trim().toLowerCase())).slice(0, 200));
  let colFilter = $state('');

  const groups = $derived(columnsOf(list, st));
  const suggestions = $derived(isDoc ? [] : suggestJoins(list, st));
  const allKeys = $derived(groups.flatMap((g) => g.cols.map((c) => colKey(g.table, c.name))));
  const sql = $derived(generate(kind, schema, list, st));
  const filterReady = $derived(st.filters.length);

  function pickTable(name: string) {
    const keep = { limit: st.limit, match: st.match };
    Object.assign(st, emptyBuilder(), keep, { table: name });
    pickerOpen = false; pickerQuery = '';
  }
  function toggleCol(key: string, on: boolean) {
    if (on) st.selected[key] = st.selected[key] ?? '';
    else delete st.selected[key];
  }
  function setAgg(key: string, a: Agg) {
    st.selected[key] = a;
  }
  function toggleGroup(key: string) {
    st.groupBy = st.groupBy.includes(key) ? st.groupBy.filter((k) => k !== key) : [...st.groupBy, key];
  }
  function addJoin(s: { table: string; left: string; right: string }) {
    st.joins.push({ id: uid('j'), table: s.table, kind: 'INNER', left: s.left, right: s.right });
  }
  function removeJoin(id: string) {
    const j = st.joins.find((x) => x.id === id);
    st.joins = st.joins.filter((x) => x.id !== id);
    if (!j) return;
    const gone = (k: string) => k.startsWith(j.table + '.');
    for (const k of Object.keys(st.selected)) if (gone(k)) delete st.selected[k];
    st.filters = st.filters.filter((f) => !gone(f.col));
    st.orderBy = st.orderBy.filter((o) => !gone(o.col));
    st.groupBy = st.groupBy.filter((k) => !gone(k));
  }
  function addFilter() {
    st.filters.push({ id: uid('f'), col: allKeys[0] ?? '', op: 'eq', value: '' });
  }
  function addOrder() {
    st.orderBy.push({ col: allKeys[0] ?? '', dir: 'asc' });
  }
  const noValue = (op: BOp) => !!OPS.find((o) => o.id === op)?.noValue;
  const colLabel = (key: string) => (st.joins.length ? key : key.slice(key.indexOf('.') + 1));
  const selectedCount = $derived(Object.keys(st.selected).length);

  const KW = new Set('SELECT DISTINCT TOP FROM WHERE GROUP ORDER BY LIMIT LEFT JOIN ON AS AND OR IN IS NOT NULL LIKE ILIKE DESC COUNT SUM AVG MIN MAX'.split(' '));
  function highlight(src: string): string {
    const esc = src.replace(/&/g, '&amp;').replace(/</g, '&lt;');
    if (isDoc) {
      return esc.replace(/("(?:[^"\\]|\\.)*")(\s*:)?/g, (_m, s, c) => (c ? `<span class="k-fn">${s}</span>${c}` : `<span class="k-str">${s}</span>`))
        .replace(/(\$\w+)/g, '<span class="k-kw">$1</span>');
    }
    return esc.replace(/('(?:[^']|'')*')|\b(\d+(?:\.\d+)?)\b|\b([A-Z]+)\b/g, (m, s, n, w) => {
      if (s) return `<span class="k-str">${s}</span>`;
      if (n) return `<span class="k-num">${n}</span>`;
      return w && KW.has(w) ? `<span class="k-kw">${m}</span>` : m;
    });
  }
</script>

<div class="qb">
  <div class="config">
    <section>
      <h4>{isDoc ? 'Collection' : 'Table'}</h4>
      <div class="picker">
        <button class="input pick-btn" onclick={() => (pickerOpen = !pickerOpen)} aria-haspopup="listbox" aria-expanded={pickerOpen}>
          <Table2 size={14} strokeWidth={1.75} />
          {#if st.table}<span class="mono">{st.table}</span>{:else}<span class="faint">{loading ? 'Loading schema…' : `Pick a ${isDoc ? 'collection' : 'table'}`}</span>{/if}
        </button>
        {#if pickerOpen}
          <div class="popover pick-pop">
            <div class="search"><Search size={13} strokeWidth={1.75} /><!-- svelte-ignore a11y_autofocus --><input autofocus class="bare" placeholder="Search tables" bind:value={pickerQuery} onkeydown={(e) => { if (e.key === 'Escape') pickerOpen = false; if (e.key === 'Enter' && pickerItems[0]) pickTable(tname(pickerItems[0])); }} /></div>
            <ul role="listbox">
              {#each pickerItems as t (t.path.join('/'))}
                <li><button role="option" aria-selected={tname(t) === st.table} onclick={() => pickTable(tname(t))}>
                  <span class="mono">{tname(t)}</span><span class="faint num">{formatCount(t.rowEstimate)}</span>
                </button></li>
              {:else}
                <li class="empty">{list.length ? 'No match' : 'No tables found in this schema'}</li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    </section>

    {#if st.table}
      <section>
        <h4>Columns
          <span class="muted count">{selectedCount ? `${selectedCount} selected` : 'all'}</span>
          <span class="spacer"></span>
          <button class="link" onclick={() => { for (const k of allKeys) st.selected[k] = st.selected[k] ?? ''; }}>All</button>
          <button class="link" onclick={() => { st.selected = {}; st.groupBy = []; }}>None</button>
        </h4>
        {#if allKeys.length > 12}
          <input class="input" placeholder="Filter columns" bind:value={colFilter} aria-label="Filter columns" />
        {/if}
        <div class="cols">
          {#each groups as g (g.table)}
            {#if groups.length > 1}<div class="grp mono">{g.table}</div>{/if}
            {#each g.cols.filter((c) => !colFilter || c.name.toLowerCase().includes(colFilter.toLowerCase())) as c (c.name)}
              {@const key = colKey(g.table, c.name)}
              {@const on = key in st.selected}
              <div class="col" class:on>
                <label class="ck">
                  <input type="checkbox" checked={on} onchange={(e) => toggleCol(key, e.currentTarget.checked)} />
                  <span class="mono name">{c.name}</span>
                  {#if c.isPrimaryKey}<span class="chip pk">pk</span>{/if}
                  <span class="type faint">{c.dataType}</span>
                </label>
                {#if on}
                  <select class="input mini" value={st.selected[key]} onchange={(e) => setAgg(key, e.currentTarget.value as Agg)} aria-label="Aggregate for {c.name}">
                    {#each AGGS as a}<option value={a}>{a || 'value'}</option>{/each}
                  </select>
                {/if}
                <button class="grp-btn" class:active={st.groupBy.includes(key)} title="Group by {c.name}" aria-pressed={st.groupBy.includes(key)}
                  onclick={() => toggleGroup(key)}>group</button>
              </div>
            {/each}
          {/each}
        </div>
      </section>

      {#if !isDoc}
        <section>
          <h4>Joins</h4>
          {#each st.joins as j (j.id)}
            <div class="row">
              <button class="chip toggle" onclick={() => (j.kind = j.kind === 'INNER' ? 'LEFT' : 'INNER')} title="Switch join type">{j.kind === 'LEFT' ? 'Left join' : 'Join'}</button>
              <span class="mono grow">{j.table} <span class="faint">on</span> {j.left} = {j.right}</span>
              <button class="btn btn-icon" aria-label="Remove join" onclick={() => removeJoin(j.id)}><X size={14} strokeWidth={1.75} /></button>
            </div>
          {/each}
          {#if suggestions.length}
            <div class="sugs">
              {#each suggestions.slice(0, 8) as s (s.label)}
                <button class="chip sug" onclick={() => addJoin(s)}><Link2 size={12} strokeWidth={1.75} />Join {s.table} on {s.left} = {s.right}</button>
              {/each}
            </div>
          {:else if !st.joins.length}
            <p class="hint">No foreign keys link this table to another one.</p>
          {/if}
        </section>
      {/if}

      <section>
        <h4>Filters
          {#if st.filters.length > 1}
            <span class="seg small" role="group" aria-label="Match">
              <button class:on={st.match === 'AND'} onclick={() => (st.match = 'AND')}>All</button>
              <button class:on={st.match === 'OR'} onclick={() => (st.match = 'OR')}>Any</button>
            </span>
          {/if}
          <span class="spacer"></span>
          <button class="link" onclick={addFilter}><Plus size={12} strokeWidth={2} /> Add filter</button>
        </h4>
        {#each st.filters as f (f.id)}
          <div class="row filter">
            <select class="input" bind:value={f.col} aria-label="Filter column">
              {#each allKeys as k}<option value={k}>{colLabel(k)}</option>{/each}
            </select>
            <select class="input" bind:value={f.op} aria-label="Operator">
              {#each OPS as o}<option value={o.id}>{o.label}</option>{/each}
            </select>
            {#if !noValue(f.op)}
              <input class="input grow" bind:value={f.value} placeholder={f.op === 'in' ? 'a, b, c' : 'value'} aria-label="Value" />
            {:else}<span class="grow"></span>{/if}
            <button class="btn btn-icon" aria-label="Remove filter" onclick={() => (st.filters = st.filters.filter((x) => x.id !== f.id))}><X size={14} strokeWidth={1.75} /></button>
          </div>
        {/each}
        {#if !filterReady}<p class="hint">No filters. Every row is included.</p>{/if}
      </section>

      <section>
        <h4>Sort and limit
          <span class="spacer"></span>
          <button class="link" onclick={addOrder}><ArrowUpDown size={12} strokeWidth={2} /> Add sort</button>
        </h4>
        {#each st.orderBy as o, i (i)}
          <div class="row">
            <select class="input grow" bind:value={o.col} aria-label="Sort column">
              {#each allKeys as k}<option value={k}>{colLabel(k)}</option>{/each}
            </select>
            <select class="input" bind:value={o.dir} aria-label="Direction">
              <option value="asc">ascending</option><option value="desc">descending</option>
            </select>
            <button class="btn btn-icon" aria-label="Remove sort" onclick={() => st.orderBy.splice(i, 1)}><X size={14} strokeWidth={1.75} /></button>
          </div>
        {/each}
        <div class="row">
          <label class="label" for="qb-limit">Limit</label>
          <input id="qb-limit" class="input num lim" type="number" min="1" placeholder="none" value={st.limit ?? ''}
            oninput={(e) => { const v = parseInt(e.currentTarget.value); st.limit = Number.isFinite(v) && v > 0 ? v : null; }} />
          {#if !isDoc}
            <label class="ck inline"><input type="checkbox" bind:checked={st.distinct} /> <span>Distinct rows</span></label>
          {/if}
        </div>
      </section>
    {/if}
  </div>

  <div class="preview">
    <div class="phead">
      <span class="muted">{isDoc ? 'Generated query' : 'Generated SQL'}</span>
      <span class="spacer"></span>
      <button class="btn" disabled={!sql} onclick={() => onOpenEditor(sql)}><CodeXml size={14} strokeWidth={1.75} />Open in editor</button>
      <button class="btn btn-primary" disabled={!sql || running} onclick={() => onRun(sql)}><Play size={13} strokeWidth={2} />Run</button>
    </div>
    {#if sql}
      <pre class="mono code selectable" aria-label="Generated query">{@html highlight(sql)}</pre>
    {:else}
      <div class="blank">
        <p>Pick a {isDoc ? 'collection' : 'table'} to start. The query appears here as you click.</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .qb { display: flex; height: 100%; min-height: 0; flex-wrap: wrap; overflow: auto; background: var(--surface-2); }
  .config { flex: 1 1 380px; min-width: 0; padding: 12px 16px 16px; display: flex; flex-direction: column; gap: 16px; overflow: auto; }
  .preview { flex: 1 1 320px; min-width: 0; display: flex; flex-direction: column; border-left: 1px solid var(--line); background: var(--surface-1); }
  .phead { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line); font-size: var(--fs-sm); }
  .spacer { flex: 1; }
  h4 { display: flex; align-items: center; gap: 8px; margin: 0 0 8px; font-size: var(--fs-sm); font-weight: 500; color: var(--text-2); }
  .count { font-weight: 400; font-size: var(--fs-micro); }
  section { display: flex; flex-direction: column; gap: 6px; }
  .link { background: none; border: 0; color: var(--muted); font-size: var(--fs-sm); cursor: pointer; display: inline-flex; align-items: center; gap: 4px; padding: 2px 4px; border-radius: var(--r-sm); }
  .link:hover { color: var(--text); background: var(--hover); }
  .faint { color: var(--faint); }
  .hint { margin: 0; color: var(--faint); font-size: var(--fs-sm); }
  .picker { position: relative; }
  .pick-btn { width: 100%; display: flex; align-items: center; gap: 8px; text-align: left; cursor: pointer; }
  .pick-pop { position: absolute; z-index: 20; top: calc(100% + 4px); left: 0; right: 0; max-height: 320px; display: flex; flex-direction: column; overflow: hidden; }
  .search { display: flex; align-items: center; gap: 6px; padding: 6px 10px; border-bottom: 1px solid var(--line); color: var(--muted); }
  .bare { flex: 1; background: none; border: 0; outline: none; color: var(--text); }
  .pick-pop ul { list-style: none; margin: 0; padding: 4px; overflow: auto; }
  .pick-pop li button { display: flex; width: 100%; justify-content: space-between; align-items: center; padding: 4px 8px; border: 0; background: none; border-radius: var(--r-sm); cursor: pointer; text-align: left; }
  .pick-pop li button:hover, .pick-pop li button[aria-selected='true'] { background: var(--hover); }
  .pick-pop li button[aria-selected='true'] { color: var(--accent); }
  .empty { padding: 8px; color: var(--faint); font-size: var(--fs-sm); }
  .cols { display: flex; flex-direction: column; max-height: 280px; overflow: auto; border: 1px solid var(--line); border-radius: var(--r); padding: 4px; }
  .grp { padding: 6px 6px 2px; font-size: var(--fs-micro); color: var(--muted); }
  .col { display: flex; align-items: center; gap: 6px; padding: 2px 6px; border-radius: var(--r-sm); min-height: 28px; }
  .col:hover { background: var(--hover); }
  .col.on { background: var(--accent-soft); }
  .ck { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; cursor: pointer; }
  .ck.inline { flex: none; margin-left: 12px; color: var(--text-2); }
  .ck input { accent-color: var(--accent); margin: 0; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .type { font-size: var(--fs-micro); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pk { height: 16px; font-size: var(--fs-micro); padding: 0 4px; color: var(--warning); background: var(--warning-soft); }
  .mini { height: 22px; width: auto; padding: 0 4px; font-size: var(--fs-sm); }
  .grp-btn { opacity: 0; height: 20px; padding: 0 6px; border: 1px solid var(--line-strong); border-radius: var(--r-sm); background: none; color: var(--muted); font-size: var(--fs-micro); cursor: pointer; }
  .col:hover .grp-btn, .grp-btn:focus-visible, .grp-btn.active { opacity: 1; }
  .grp-btn.active { color: var(--accent); border-color: var(--accent); }
  .row { display: flex; align-items: center; gap: 6px; }
  .row.filter .input:not(.grow) { flex: 0 1 auto; max-width: 40%; }
  .grow { flex: 1; min-width: 0; }
  .lim { width: 88px; }
  .toggle { cursor: pointer; border: 0; }
  .sugs { display: flex; flex-wrap: wrap; gap: 6px; }
  .sug { height: auto; min-height: 24px; padding: 2px 8px; border: 1px dashed var(--line-strong); background: none; cursor: pointer; font-family: var(--font-mono); font-size: var(--fs-micro); white-space: normal; text-align: left; }
  .sug:hover { border-color: var(--accent); color: var(--accent); }
  .seg { display: inline-flex; border: 1px solid var(--line-strong); border-radius: var(--r); overflow: hidden; }
  .seg button { height: 20px; padding: 0 8px; border: 0; background: none; color: var(--muted); font-size: var(--fs-micro); cursor: pointer; }
  .seg button.on { background: var(--accent-soft); color: var(--accent); }
  .code { margin: 0; padding: 12px 16px; flex: 1; overflow: auto; white-space: pre-wrap; word-break: break-word; line-height: 1.65; }
  .code :global(.k-kw) { color: var(--syn-kw); }
  .code :global(.k-str) { color: var(--syn-str); }
  .code :global(.k-num) { color: var(--syn-num); }
  .code :global(.k-fn) { color: var(--syn-fn); }
  .blank { flex: 1; display: grid; place-items: center; padding: 24px; color: var(--faint); text-align: center; }
  .blank p { margin: 0; max-width: 28ch; }
</style>
