<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { api, type Filter, type Value, type VectorCollectionInfo, type VectorPoint, type BrowseResult } from '../api';
  import { ws, type Tab } from '../state/workspace.svelte';
  import { toast } from '../state/commands.svelte';
  import ResultGrid from '../grid/ResultGrid.svelte';
  import JsonTree from './JsonTree.svelte';
  import VectorMap, { type MapPoint } from './VectorMap.svelte';
  import VectorStrip from './VectorStrip.svelte';
  import Skeleton from './parts/Skeleton.svelte';
  import ErrorState from './parts/ErrorState.svelte';
  import EmptyState from './parts/EmptyState.svelte';
  import { pca2 } from './pca';
  import { parseLoose } from './jsonutil';
  import { copyText, fmtNum, humanError } from './util';
  import { listen, registerNosqlCommands } from './bus';
  import { RefreshCw, Search, X, Sparkles, Copy, Plus, ChevronLeft, ChevronRight, Orbit } from 'lucide-svelte';

  let { tab }: { tab: Tab } = $props();
  registerNosqlCommands();

  const connectionId = $derived(tab.connectionId ?? '');
  const path = $derived(tab.path ?? []);
  const SAMPLE = 500;
  const HUES = [155, 255, 25, 320, 85, 205, 350, 285];

  let mode = $state<'map' | 'table'>(tab.state.mode ?? 'map');
  let colorBy = $state<string>(tab.state.colorBy ?? '');
  let filters = $state<{ key: string; value: Value }[]>(tab.state.filters ?? []);
  $effect(() => { tab.state.mode = mode; tab.state.colorBy = colorBy; tab.state.filters = $state.snapshot(filters); });

  let info = $state<VectorCollectionInfo | null>(null);
  let sample = $state<VectorPoint[]>([]);
  let coords = $state<Map<string, [number, number]>>(new Map());
  let loading = $state(true);
  let projecting = $state(false);
  let error = $state<string | null>(null);
  let seq = 0;
  let cancel = { cancelled: false };

  async function load() {
    const my = ++seq;
    cancel.cancelled = true; cancel = { cancelled: false };
    loading = true; error = null; selectedId = null; hits = []; results = []; queryId = null;
    try {
      const [i, s] = await Promise.all([
        api.vectorInfo({ connectionId, path }),
        api.vectorSample({ connectionId, path, limit: SAMPLE, withVectors: true }),
      ]);
      if (my !== seq) return;
      info = i; sample = s;
      loading = false;
      ws.statusText = `${fmtNum(i.count)} vectors · ${i.dimension} dims · ${i.distance}`;
      if (!colorBy || !candidates.includes(colorBy)) colorBy = candidates[0] ?? '';
      projecting = true;
      const withVec = s.filter((p) => p.vector && p.vector.length === i.dimension);
      const xy = await pca2(withVec.map((p) => p.vector!), { signal: cancel });
      if (my !== seq) return;
      coords = new Map(withVec.map((p, n) => [String(p.id), xy[n]] as [string, [number, number]]));
    } catch (e) {
      if (my === seq) error = humanError(e);
    } finally {
      if (my === seq) { loading = false; projecting = false; }
    }
  }
  $effect(() => { void [connectionId, JSON.stringify(path)]; untrack(load); });
  onDestroy(() => { cancel.cancelled = true; if (ws.activeTabId === tab.id) ws.statusText = ''; });

  // ---- coloring ----
  const candidates = $derived.by(() => {
    const stats = new Map<string, Set<string>>();
    for (const p of sample) for (const [k, v] of Object.entries(p.payload ?? {})) {
      if (v !== null && typeof v === 'object') continue;
      let s = stats.get(k); if (!s) stats.set(k, (s = new Set()));
      if (s.size <= 50) s.add(String(v));
    }
    return [...stats].filter(([, s]) => s.size >= 2 && s.size <= 50).sort((a, b) => a[1].size - b[1].size).map(([k]) => k);
  });
  const categories = $derived.by(() => {
    if (!colorBy) return { names: [] as string[], of: new Map<string, number>(), counts: [] as number[], other: 0 };
    const c = new Map<string, number>();
    for (const p of sample) { const v = p.payload?.[colorBy]; if (v !== undefined && v !== null) c.set(String(v), (c.get(String(v)) ?? 0) + 1); }
    const sorted = [...c].sort((a, b) => b[1] - a[1]);
    const top = sorted.slice(0, 8);
    return { names: top.map((t) => t[0]), counts: top.map((t) => t[1]), of: new Map(top.map((t, i) => [t[0], i])), other: sorted.slice(8).reduce((s, t) => s + t[1], 0) };
  });

  const matches = (p: VectorPoint) => filters.every((f) => String(p.payload?.[f.key]) === String(f.value));
  const mapPoints = $derived.by<MapPoint[]>(() =>
    sample.filter((p) => coords.has(String(p.id))).map((p) => {
      const [x, y] = coords.get(String(p.id))!;
      const v = colorBy ? p.payload?.[colorBy] : undefined;
      return { id: String(p.id), x, y, cat: v === undefined || v === null ? -1 : (categories.of.get(String(v)) ?? 7), dim: !matches(p) };
    }),
  );
  const missingVec = $derived(sample.length - coords.size);

  // ---- selection, hover ----
  let selectedId = $state<string | null>(null);
  const selected = $derived(selectedId ? sample.find((p) => String(p.id) === selectedId) ?? null : null);
  let hover = $state<{ id: string; x: number; y: number } | null>(null);
  const hoverPt = $derived(hover ? sample.find((p) => String(p.id) === hover!.id) : null);
  function title(p: VectorPoint): string {
    const pl = p.payload ?? {};
    for (const k of ['title', 'name', 'label', 'text', 'content', 'description']) if (typeof pl[k] === 'string') return (pl[k] as string).slice(0, 80);
    const first = Object.values(pl).find((v) => typeof v === 'string');
    return typeof first === 'string' ? first.slice(0, 80) : `#${p.id}`;
  }
  const filterRecord = $derived(Object.fromEntries(filters.map((f) => [f.key, f.value])) as Record<string, Value>);

  // ---- similarity ----
  let results = $state<VectorPoint[]>([]);
  let queryId = $state<string | null>(null);
  let searching = $state(false);
  let searchErr = $state<string | null>(null);
  let hits = $state<string[]>([]);
  let rawOpen = $state(false);
  let rawText = $state('');
  const rawParsed = $derived.by(() => {
    if (!rawText.trim()) return { ok: false as const, error: '' };
    try {
      const v = JSON.parse(rawText);
      if (!Array.isArray(v) || !v.every((x) => typeof x === 'number')) return { ok: false as const, error: 'Expected an array of numbers' };
      if (info && v.length !== info.dimension) return { ok: false as const, error: `Expected ${info.dimension} values, got ${v.length}` };
      return { ok: true as const, value: v as number[] };
    } catch (e: any) { return { ok: false as const, error: 'Not valid JSON' }; }
  });
  const maxScore = $derived(Math.max(1e-9, ...results.map((r) => Math.abs(r.score ?? 0))));

  async function search(by: { id?: string | number; vector?: number[] }) {
    searching = true; searchErr = null;
    try {
      const wantSelf = by.id !== undefined;
      const r = await api.vectorSearch({ connectionId, path, request: { byId: by.id, vector: by.vector, topK: wantSelf ? 11 : 10, filter: filters.length ? filterRecord : undefined } });
      results = r.filter((x) => !(wantSelf && String(x.id) === String(by.id))).slice(0, 10);
      queryId = wantSelf ? String(by.id) : null;
      hits = results.map((x) => String(x.id)).filter((id) => coords.has(id));
      mode = 'map';
    } catch (e) {
      searchErr = humanError(e);
    } finally { searching = false; }
  }
  function findSimilar() {
    if (!selected) { toast('info', 'Select a point on the map first.'); return; }
    search({ id: selected.id });
  }
  function clearSearch() { results = []; hits = []; queryId = null; searchErr = null; }

  // ---- filters ----
  let filterText = $state('');
  let filterErr = $state('');
  function addFilter() {
    const m = /^\s*([^=]+?)\s*=\s*(.+?)\s*$/.exec(filterText);
    if (!m) { filterErr = 'Use key = value, for example lang = "en"'; return; }
    filterErr = '';
    const v = parseLoose(m[2]) as Value;
    filters.push({ key: m[1], value: v });
    filterText = '';
    tablePage = 0;
  }
  const removeFilter = (i: number) => { filters.splice(i, 1); tablePage = 0; };

  // ---- table ----
  let table = $state<BrowseResult | null>(null);
  let tableLoading = $state(false);
  let tableErr = $state<string | null>(null);
  let tablePage = $state(0);
  const TPAGE = 100;
  let tseq = 0;
  async function loadTable() {
    const my = ++tseq;
    tableLoading = true; tableErr = null;
    const fs: Filter[] = filters.map((f) => ({ column: f.key, op: 'eq', value: f.value }));
    try {
      const r = await api.fetchRows({ connectionId, path, request: { offset: tablePage * TPAGE, limit: TPAGE, sort: [], filters: fs } });
      if (my === tseq) table = r;
    } catch (e) { if (my === tseq) tableErr = humanError(e); }
    finally { if (my === tseq) tableLoading = false; }
  }
  $effect(() => { if (mode === 'table') { void [connectionId, tablePage, JSON.stringify(filters)]; untrack(loadTable); } });

  onMount(() => listen(() => tab.id, (cmd) => {
    if (cmd === 'vector.similar') findSimilar();
    if (cmd === 'vector.refresh') load();
  }));
</script>

<div class="vv">
  <header class="top">
    <h2 class="nm">{path[0]}</h2>
    {#if info}
      <span class="chip num">{info.dimension} dims</span>
      <span class="chip">{info.distance}</span>
      <span class="chip num">{fmtNum(info.count)} vectors</span>
    {/if}
    <span class="sp"></span>
    <div class="seg" role="tablist" aria-label="View">
      <button role="tab" aria-selected={mode === 'map'} class:on={mode === 'map'} onclick={() => (mode = 'map')}>Map</button>
      <button role="tab" aria-selected={mode === 'table'} class:on={mode === 'table'} onclick={() => (mode = 'table')}>Table</button>
    </div>
    <button class="btn btn-ghost btn-icon" aria-label="Resample" title="Resample" onclick={load}><RefreshCw size={14} /></button>
  </header>

  <div class="fbar">
    <div class="fadd">
      <Search size={13} class="fi" />
      <input class="input mono" placeholder='Payload filter: key = value' bind:value={filterText} onkeydown={(e) => e.key === 'Enter' && addFilter()} aria-label="Payload filter" aria-invalid={!!filterErr} />
      <button class="btn" onclick={addFilter} disabled={!filterText.trim()}><Plus size={14} />Add</button>
    </div>
    {#each filters as f, i}
      <span class="chip chip-accent mono">{f.key} = {JSON.stringify(f.value)}<button class="cx" aria-label={`Remove filter ${f.key}`} onclick={() => removeFilter(i)}><X size={11} /></button></span>
    {/each}
    {#if filterErr}<span class="err">{filterErr}</span>{/if}
    <span class="sp"></span>
    {#if mode === 'map' && candidates.length}
      <label class="muted cb">Color by
        <select class="input" bind:value={colorBy} aria-label="Color by payload field">
          {#each candidates as c}<option value={c}>{c}</option>{/each}
        </select>
      </label>
    {/if}
    <button class="btn" class:chip-accent={rawOpen} onclick={() => (rawOpen = !rawOpen)}><Sparkles size={14} />Search by vector</button>
  </div>
  {#if rawOpen}
    <div class="raw">
      <textarea class="mono" rows="2" placeholder={`Paste a JSON array of ${info?.dimension ?? 'N'} numbers`} bind:value={rawText} spellcheck="false" aria-label="Raw query vector"></textarea>
      <div class="rc">
        <button class="btn btn-primary" disabled={!rawParsed.ok || searching} onclick={() => rawParsed.ok && search({ vector: rawParsed.value })}>Find nearest</button>
        <span class="err">{rawText.trim() && !rawParsed.ok ? rawParsed.error : ''}</span>
      </div>
    </div>
  {/if}

  <div class="body">
    {#if error}
      <ErrorState message={error} onretry={load} />
    {:else if loading}
      <Skeleton rows={9} height={20} />
    {:else if mode === 'table'}
      {#if tableErr}<ErrorState message={tableErr} onretry={loadTable} />
      {:else if tableLoading && !table}<Skeleton rows={8} height={18} />
      {:else if table && table.rows.length === 0}
        <EmptyState title={filters.length ? 'No points match' : 'This collection is empty'} hint={filters.length ? 'No payload matches every filter. Remove one to widen the search.' : 'Upsert some vectors and they will show up here.'} action={filters.length ? 'Clear filters' : undefined} onaction={() => (filters = [])} />
      {:else if table}
        <div class="tbl" class:stale={tableLoading}>
          <div class="gr"><ResultGrid result={table} /></div>
          <footer class="pg">
            <span class="muted num">{fmtNum(tablePage * TPAGE + 1)}–{fmtNum(tablePage * TPAGE + table.rows.length)}{table.totalRows != null ? ` of ${fmtNum(table.totalRows)}` : ''}</span>
            <span class="sp"></span>
            <button class="btn btn-icon" aria-label="Previous page" disabled={tablePage === 0} onclick={() => tablePage--}><ChevronLeft size={14} /></button>
            <button class="btn btn-icon" aria-label="Next page" disabled={table.rows.length < TPAGE || (table.totalRows != null && (tablePage + 1) * TPAGE >= table.totalRows)} onclick={() => tablePage++}><ChevronRight size={14} /></button>
          </footer>
        </div>
      {/if}
    {:else if sample.length === 0}
      <EmptyState title="Nothing to plot yet" hint="This collection has no points. Upsert some vectors and resample.">
        {#snippet icon()}<Orbit size={28} strokeWidth={1.5} />{/snippet}
      </EmptyState>
    {:else if !projecting && mapPoints.length === 0}
      <EmptyState title="No vectors in the sample" hint="The server returned payloads without vector values, so there is nothing to project. Use the Table view instead." action="Open table" onaction={() => (mode = 'table')} />
    {:else}
      <div class="split">
        <div class="mapwrap">
          {#if projecting}<div class="proj" role="status">Projecting {sample.length} vectors…</div>{/if}
          <VectorMap
            points={mapPoints} {selectedId} {queryId} {hits}
            onselect={(id) => (selectedId = id)}
            onclear={() => (selectedId = null)}
            onhover={(id, x, y) => (hover = id ? { id, x, y } : null)}
          />
          {#if hover && hoverPt}
            <div class="tip popover" style:left="{Math.min(hover.x + 14, 9999)}px" style:top="{hover.y + 14}px">
              <div class="tt">{title(hoverPt)}</div>
              {#each Object.entries(hoverPt.payload ?? {}).filter(([, v]) => v === null || typeof v !== 'object').slice(0, 4) as [k, v]}
                <div class="tr"><span class="muted">{k}</span><span class="mono">{String(v).slice(0, 40)}</span></div>
              {/each}
            </div>
          {/if}
          {#if colorBy && categories.names.length}
            <ul class="legend" aria-label={`Colors by ${colorBy}`}>
              {#each categories.names as n, i}
                <li><span class="sw" style:background="oklch(var(--pl) 0.14 {HUES[i]})"></span><span class="ln">{n}</span><span class="num muted">{categories.counts[i]}</span></li>
              {/each}
              {#if categories.other}<li><span class="sw" style:background="oklch(var(--pl) 0.14 {HUES[7]})"></span><span class="ln">other</span><span class="num muted">{categories.other}</span></li>{/if}
            </ul>
          {/if}
          <div class="note muted">Sample of {sample.length}{info ? ` of ${fmtNum(info.count)}` : ''} · PCA projection{missingVec ? ` · ${missingVec} without vectors` : ''}</div>
        </div>

        <aside class="side">
          {#if selected}
            <div class="sh">
              <div class="st">
                <div class="stt">{title(selected)}</div>
                <div class="mono muted id selectable">id {selected.id}</div>
              </div>
              <button class="btn btn-ghost btn-icon" aria-label="Close details" onclick={() => (selectedId = null)}><X size={14} /></button>
            </div>
            <div class="sa">
              <button class="btn btn-primary" disabled={searching} onclick={findSimilar}><Sparkles size={14} />Find similar</button>
              {#if selected.vector}<button class="btn" onclick={() => copyText(JSON.stringify(selected.vector), 'Vector copied')}><Copy size={14} />Copy vector</button>{/if}
            </div>
            {#if selected.vector}<div class="sec"><div class="lb">Vector</div><VectorStrip vector={selected.vector} /></div>{/if}
            <div class="sec grow"><div class="lb">Payload</div>
              <div class="panel pj"><JsonTree value={selected.payload ?? {}} expandDepth={2} toolbar={false} breadcrumb={false} /></div>
            </div>
          {/if}
          {#if searching || searchErr || results.length}
            <div class="sec res">
              <div class="rh"><div class="lb">{queryId ? 'Similar to selection' : 'Nearest to pasted vector'}</div><button class="btn btn-ghost" style="height:22px" onclick={clearSearch}>Clear</button></div>
              {#if searching}<Skeleton rows={4} height={16} />
              {:else if searchErr}<ErrorState message={searchErr} compact onretry={() => (selected ? findSimilar() : rawParsed.ok && search({ vector: rawParsed.value }))} />
              {:else}
                <ol>
                  {#each results as r (r.id)}
                    <li>
                      <button class="rb" onclick={() => { if (coords.has(String(r.id))) selectedId = String(r.id); }} disabled={!coords.has(String(r.id))} title={coords.has(String(r.id)) ? 'Show on map' : 'Not in the sampled map'}>
                        <span class="rt">{title(r)}</span>
                        <span class="num mono sc">{(r.score ?? 0).toFixed(4)}</span>
                        <span class="bar"><span style:width="{Math.max(4, (Math.abs(r.score ?? 0) / maxScore) * 100)}%"></span></span>
                      </button>
                    </li>
                  {/each}
                </ol>
                {#if results.length > hits.length}<div class="muted small">{results.length - hits.length} result{results.length - hits.length === 1 ? '' : 's'} outside the sampled map.</div>{/if}
                {#if results.length === 0}<div class="muted small">No matches under the current filters.</div>{/if}
              {/if}
            </div>
          {/if}
          {#if !selected && !searching && !searchErr && !results.length}
            <EmptyState title="Select a point" hint="Click a point to see its payload and vector, then find its nearest neighbours.">
              {#snippet icon()}<Orbit size={26} strokeWidth={1.5} />{/snippet}
            </EmptyState>
          {/if}
        </aside>
      </div>
    {/if}
  </div>
</div>

<style>
  .vv { --pl: 0.74; display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); }
  :global([data-theme='light']) .vv { --pl: 0.56; }
  .top { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line); }
  .nm { margin: 0; font-size: var(--fs-title); font-weight: 500; }
  .sp { flex: 1; }
  .seg { display: inline-flex; padding: 2px; border-radius: var(--r); background: var(--surface-1); border: 1px solid var(--line); }
  .seg button { height: 22px; padding: 0 10px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--text-2); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--accent-soft); color: var(--accent); font-weight: 500; }
  .fbar { display: flex; align-items: center; gap: 8px; padding: 8px 12px; flex-wrap: wrap; }
  .fadd { display: flex; align-items: center; gap: 6px; position: relative; }
  .fadd :global(.fi) { position: absolute; left: 8px; color: var(--muted); }
  .fadd .input { padding-left: 26px; width: 240px; }
  .cx { display: inline-flex; border: 0; background: transparent; color: inherit; cursor: pointer; padding: 1px; border-radius: var(--r-sm); }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .cb { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-sm); }
  .cb .input { height: 24px; }
  .raw { padding: 0 12px 8px; display: flex; flex-direction: column; gap: 6px; }
  .raw textarea { width: 100%; resize: vertical; background: var(--surface-1); border: 1px solid var(--line-strong); border-radius: var(--r); padding: 6px 8px; color: var(--text); outline: none; user-select: text; }
  .raw textarea:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .rc { display: flex; align-items: center; gap: 10px; }
  .body { flex: 1; min-height: 0; border-top: 1px solid var(--line); }
  .split { display: flex; height: 100%; min-height: 0; }
  .mapwrap { position: relative; flex: 1; min-width: 0; }
  .proj { position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 2; padding: 4px 10px; border-radius: var(--r); background: var(--surface-3); border: 1px solid var(--line-strong); font-size: var(--fs-sm); color: var(--text-2); }
  .tip { position: absolute; z-index: 3; pointer-events: none; padding: 6px 8px; max-width: 280px; font-size: var(--fs-sm); }
  .tt { font-weight: 500; margin-bottom: 2px; }
  .tr { display: flex; justify-content: space-between; gap: 12px; }
  .legend { position: absolute; left: 10px; bottom: 28px; margin: 0; padding: 6px 8px; list-style: none; background: color-mix(in srgb, var(--surface-3) 90%, transparent); border: 1px solid var(--line); border-radius: var(--r-lg); display: flex; flex-direction: column; gap: 2px; max-height: 50%; overflow: auto; font-size: var(--fs-sm); }
  .legend li { display: flex; align-items: center; gap: 8px; }
  .sw { width: 9px; height: 9px; border-radius: 50%; flex: none; }
  .ln { flex: 1; max-width: 160px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .note { position: absolute; left: 10px; bottom: 6px; font-size: var(--fs-micro); pointer-events: none; }
  .side { width: 330px; flex: none; border-left: 1px solid var(--line); display: flex; flex-direction: column; min-height: 0; overflow: auto; }
  .sh { display: flex; align-items: flex-start; gap: 8px; padding: 10px 12px 4px; }
  .st { flex: 1; min-width: 0; }
  .stt { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .id { font-size: var(--fs-micro); user-select: text; }
  .sa { display: flex; gap: 6px; padding: 6px 12px; }
  .sec { padding: 8px 12px; }
  .sec.grow { flex: 1; min-height: 160px; display: flex; flex-direction: column; }
  .lb { font-size: var(--fs-sm); color: var(--muted); margin-bottom: 4px; }
  .pj { flex: 1; min-height: 0; overflow: hidden; display: flex; flex-direction: column; }
  .rh { display: flex; align-items: center; justify-content: space-between; }
  .res ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .rb { display: grid; grid-template-columns: 1fr auto; gap: 2px 8px; width: 100%; text-align: left; padding: 5px 6px; border: 0; border-radius: var(--r); background: transparent; color: var(--text); cursor: pointer; }
  .rb:hover:not([disabled]) { background: var(--hover); }
  .rb[disabled] { cursor: default; opacity: 0.7; }
  .rt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sc { color: var(--syn-num); font-size: var(--fs-sm); }
  .bar { grid-column: 1 / -1; height: 3px; border-radius: 2px; background: var(--hover); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); }
  .small { font-size: var(--fs-sm); padding-top: 6px; }
  .tbl { display: flex; flex-direction: column; height: 100%; transition: opacity var(--dur) var(--ease); }
  .tbl.stale { opacity: 0.6; }
  .gr { flex: 1; min-height: 0; }
  .pg { display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-top: 1px solid var(--line); font-size: var(--fs-sm); }
</style>
