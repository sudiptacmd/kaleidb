<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from 'svelte';
  import {
    Play, Square, Sparkles, Save, AlignLeft, Activity, History, PanelRight, PanelLeft, CircleAlert, Pin, ListEnd, PencilLine, MousePointerClick, Database, Lightbulb,
  } from 'lucide-svelte';
  import { api, uid, BackendError, PARADIGM, KIND_LABEL, type QueryResult, type TableInfo, type SavedQuery, type SafetyReport } from '../api';
  import { ws, type Tab } from '../state/workspace.svelte';
  import { toast, formatShortcut } from '../state/commands.svelte';
  import { confirmAction } from '../state/dialogs.svelte';
  import { Splitter, Segmented, Select, Spinner, DbIcon, EnvBadge, EmptyState } from '../ui';
  import ResultGrid from '../grid/ResultGrid.svelte';
  import Editor from './Editor.svelte';
  import QueryBuilder from './QueryBuilder.svelte';
  import SidePanel from './SidePanel.svelte';
  import AskAI from './AskAI.svelte';
  import ExplainView from './ExplainView.svelte';
  import './commands';
  import { controllers, resultMemo, type QueryController } from './controller';
  import { buildIndex, type SchemaIndex } from './editorSupport';
  import { loadSchema, listContexts, defaultContext, hasContext, schemaPathFor } from './schemaCache';
  import { dropTarget, formatSql, isDropOrTruncate, locateError, paradigmOf, verbOf } from './sqlutil';
  import { explainSql, explainSupported } from './explain';
  import { aiConfigured } from './ai';
  import { builderSupported, emptyBuilder, generate as generateBuilderSql, type BuilderState } from './builder';
  import { starterQueries } from './starters';
  import { pinToWorkbook } from './pin';

  let { tab }: { tab: Tab } = $props();

  // ---------- persisted per-tab state ----------
  tab.state.mode ??= 'write';
  tab.state.text ??= '';
  tab.state.builder ??= emptyBuilder();
  tab.state.panelSide ??= 'right';
  const memo = resultMemo.get(tab.id);

  const conn = $derived(ws.connection(tab.connectionId));
  const kind = $derived(conn?.kind);
  const paradigm = $derived(paradigmOf(kind));
  const isSql = $derived(paradigm === 'sql');
  const queryable = $derived(paradigm !== 'vector');
  const mode = $derived<'write' | 'build'>(tab.state.mode);
  const canBuild = $derived(builderSupported(kind));
  const connectable = $derived(ws.connections.filter((c) => PARADIGM[c.kind] !== 'vector'));

  // ---------- schema / context ----------
  let contexts = $state<string[]>([]);
  let tables = $state<TableInfo[] | null>(null);
  let schemaLoading = $state(false);
  const context = $derived<string>(tab.state.context ?? '');
  const index = $derived<SchemaIndex | null>(tables ? buildIndex(tables, context) : null);

  $effect(() => {
    const id = tab.connectionId, k = kind;
    contexts = [];
    if (!id || !k || !queryable) return;
    let stale = false;
    (async () => {
      if (!(await ws.connect(id))) return;
      if (!hasContext(k)) { tab.state.context = ''; return; }
      try {
        const list = await listContexts(id);
        if (stale) return;
        contexts = list;
        if (!tab.state.context || (list.length && !list.includes(tab.state.context))) tab.state.context = defaultContext(k, conn, list);
      } catch { if (!stale && tab.state.context === undefined) tab.state.context = defaultContext(k, conn, []); }
    })();
    return () => { stale = true; };
  });

  $effect(() => {
    const id = tab.connectionId, k = kind, ctx = tab.state.context as string | undefined;
    tables = null;
    if (!id || !k || (PARADIGM[k] !== 'sql' && PARADIGM[k] !== 'document')) return;
    if (hasContext(k) && ctx === undefined) return;
    let stale = false;
    schemaLoading = true;
    loadSchema(id, schemaPathFor(k, ctx ?? ''))
      .then((t) => { if (!stale) tables = t; })
      .catch(() => { if (!stale) tables = []; })
      .finally(() => { if (!stale) schemaLoading = false; });
    return () => { stale = true; };
  });

  function pickConnection(id: string) {
    tab.connectionId = id;
    tab.state.context = undefined;
    ws.activeConnectionId = id;
    const c = ws.connection(id);
    if (c && PARADIGM[c.kind] === 'keyvalue') tab.state.mode = 'write';
  }

  // ---------- editor ----------
  let editor = $state<Editor>();
  let dirtyTimer: ReturnType<typeof setTimeout> | undefined;
  function onEditorChange(text: string) {
    tab.state.text = text;
    clearTimeout(dirtyTimer);
    dirtyTimer = setTimeout(updateDirty, 250);
  }
  function updateDirty() {
    tab.dirty = !!tab.state.savedId && tab.state.text !== tab.state.savedText;
  }
  const text = $derived<string>(tab.state.text);

  function setText(t: string) {
    tab.state.text = t;
    editor?.setText(t);
    updateDirty();
  }
  function appendStatement(sql: string) {
    if (mode === 'build') tab.state.mode = 'write';
    if (editor) editor.appendStatement(sql);
    else tab.state.text = tab.state.text.trim() ? tab.state.text.replace(/\s*$/, '') + '\n\n' + sql : sql;
    tab.state.text = editor?.getText() ?? tab.state.text;
    updateDirty();
  }
  function format() {
    if (!isSql) return;
    const sel = editor?.getSelection();
    if (sel) { editor?.replaceRange(sel.from, sel.to, formatSql(sel.text).trimEnd()); return; }
    const cur = editor?.getText() ?? text;
    if (cur.trim()) setText(formatSql(cur));
  }

  // ---------- run state ----------
  let results = $state<QueryResult[]>(memo?.results ?? []);
  let plan = $state<QueryResult | null>(memo?.plan ?? null);
  let planAnalyze = $state(memo?.planAnalyze ?? false);
  let active = $state(memo?.active ?? 0); // -1 = plan
  let error = $state<{ message: string; range: { from: number; to: number } | null; sql: string } | null>(memo?.error ?? null);
  let running = $state(false);
  let startedAt = $state(0);
  let now = $state(Date.now());
  let currentQueryId = '';
  let historyKey = $state(0);
  let explainAnalyze = $state(false);
  let editorH = $state(280);
  let busyToken = 0;
  let ticker: ReturnType<typeof setInterval> | undefined;
  let lastRun = $state({ sql: "", offset: 0 });

  $effect(() => { resultMemo.set(tab.id, { results, plan, planAnalyze, active, error }); });

  const elapsed = $derived(running ? Math.max(0, now - startedAt) : 0);
  const fmtElapsed = (ms: number) => (ms >= 10000 ? (ms / 1000).toFixed(0) + ' s' : (ms / 1000).toFixed(1) + ' s');

  async function cancel() {
    if (!running) return;
    try { await api.cancel({ queryId: currentQueryId }); } catch {}
  }

  /** Safety flow. Returns null when the user backs out, otherwise whether destructive was confirmed. */
  async function guard(sql: string): Promise<{ confirmed: boolean } | null> {
    if (!conn) return null;
    let report: SafetyReport | null = null;
    try { report = await api.analyzeQuery({ connectionId: conn.id, query: sql }); } catch { report = null; }
    if (!report) return { confirmed: false };
    if (report.destructive) {
      const drop = isDropOrTruncate(sql) ? dropTarget(sql) : null;
      const ok = await confirmAction({
        title: drop ? `${verbOf(sql) === 'DROP' ? 'Drop' : 'Truncate'} ${drop}?` : 'Run a destructive statement?',
        body: (report.reasons.length ? report.reasons.join('. ') + '. ' : '') + (conn.env === 'prod' ? `This is ${conn.name}, a production connection. ` : '') + 'This cannot be undone.',
        code: sql, danger: true,
        confirmLabel: drop ? `${verbOf(sql) === 'DROP' ? 'Drop' : 'Truncate'} ${drop}` : 'Run anyway',
        typeToConfirm: drop ?? undefined,
      });
      return ok ? { confirmed: true } : null;
    }
    if (conn.env === 'prod' && report.writes && ws.settings.confirmWritesOnProd) {
      const ok = await confirmAction({ title: `Run this write on ${conn.name}?`, body: 'This connection is marked as production.', code: sql, danger: true, confirmLabel: 'Run on prod' });
      return ok ? { confirmed: false } : null;
    }
    return { confirmed: false };
  }

  async function exec(sql: string, confirmed: boolean, label = 'Running query'): Promise<QueryResult[]> {
    if (!conn) throw new Error('Pick a connection first.');
    const queryId = uid('q');
    currentQueryId = queryId;
    running = true; startedAt = Date.now(); now = startedAt;
    clearInterval(ticker);
    ticker = setInterval(() => (now = Date.now()), 100);
    const token = (busyToken = startedAt);
    ws.busy = { label, startedAt, cancel: () => void cancel() };
    try {
      const options = { queryId, limit: ws.settings.rowLimit, confirmedDestructive: confirmed || undefined, context: hasContext(conn.kind) && context ? context : undefined };
      try {
        return await api.execute({ connectionId: conn.id, query: sql, options });
      } catch (e) {
        if (e instanceof BackendError && e.code === 'needs_confirmation') {
          const ok = await confirmAction({ title: 'Run a destructive statement?', body: e.message, code: sql, danger: true, confirmLabel: 'Run anyway' });
          if (!ok) throw new BackendError('cancelled', 'Cancelled');
          return await api.execute({ connectionId: conn.id, query: sql, options: { ...options, confirmedDestructive: true } });
        }
        throw e;
      }
    } finally {
      running = false;
      clearInterval(ticker);
      if (ws.busy && ws.busy.startedAt === token && busyToken === token) ws.busy = null;
    }
  }

  function fail(e: any, sql: string, offset: number) {
    if (e instanceof BackendError && e.code === 'cancelled') { toast('info', 'Query cancelled'); return; }
    const message = e?.message ?? String(e);
    const range = locateError(message, sql, offset);
    error = { message, range, sql };
    results = []; plan = null;
    if (range && mode === 'write') editor?.markError(range);
  }

  async function runSql(sql: string, offset = 0): Promise<boolean> {
    sql = sql.trim();
    if (!sql) { toast('info', 'Nothing to run. Write a query first.'); return false; }
    if (!conn) { toast('info', 'Pick a connection to run this on.'); return false; }
    if (running) { toast('info', 'A query is already running.'); return false; }
    if (!(await ws.connect(conn.id))) { error = { message: ws.statusInfo[conn.id]?.error ?? 'Could not connect. Check the connection and try again.', range: null, sql }; results = []; return false; }
    const g = await guard(sql);
    if (!g) return false;
    lastRun = { sql, offset };
    error = null; editor?.markError(null);
    try {
      const res = await exec(sql, g.confirmed);
      results = res; plan = null; active = 0;
      const first = res[0];
      ws.statusText = first ? (first.columns.length ? `${first.rows.length.toLocaleString()} rows · ${Math.round(first.durationMs)} ms` : `${first.rowsAffected ?? 0} affected · ${Math.round(first.durationMs)} ms`) : 'Done';
      if (res.some((r) => !r.columns.length && (r.rowsAffected ?? 0) > 0) || /^\s*(create|drop|alter)\b/i.test(sql)) { /* schema may have changed */ }
      return true;
    } catch (e) {
      fail(e, sql, offset);
      return false;
    } finally { historyKey++; }
  }

  async function run() {
    if (mode === 'build') { runBuilder(); return; }
    const t = editor?.getRunTarget();
    if (!t) { toast('info', 'Nothing to run. Write a query first.'); return; }
    await runSql(t.text, t.from);
  }
  async function runAll() {
    if (mode === 'build') { runBuilder(); return; }
    const t = editor?.getAllTarget();
    if (!t) { toast('info', 'Nothing to run. Write a query first.'); return; }
    await runSql(t.text, t.from);
  }

  // ---------- explain ----------
  async function explain() {
    if (!conn) { toast('info', 'Pick a connection first.'); return; }
    if (!explainSupported(kind)) { toast('info', `Explain is not available for ${KIND_LABEL[conn.kind]}.`); return; }
    const target = mode === 'build' ? { text: builderSql, from: 0 } : editor?.getRunTarget();
    if (!target?.text.trim()) { toast('info', 'Write or select a query to explain.'); return; }
    if (running) return;
    if (!(await ws.connect(conn.id))) return;
    const analyze = explainAnalyze && kind !== 'sqlite';
    let confirmed = false;
    if (analyze) {
      let report: SafetyReport | null = null;
      try { report = await api.analyzeQuery({ connectionId: conn.id, query: target.text }); } catch {}
      if (report?.writes) {
        const ok = await confirmAction({ title: 'Explain with analyze runs this statement', body: 'ANALYZE executes the query for real, so its changes will be applied.', code: target.text, danger: true, confirmLabel: 'Run and explain' });
        if (!ok) return;
        confirmed = true;
      }
    }
    error = null;
    try {
      const res = await exec(explainSql(kind, target.text, analyze), confirmed, 'Explaining query');
      plan = res[0] ?? null; planAnalyze = analyze; active = -1;
    } catch (e) { fail(e, target.text, target.from); }
    finally { historyKey++; }
  }

  // ---------- builder ----------
  const builder = $derived<BuilderState>(tab.state.builder);
  const builderSql = $derived(canBuild && tables ? generateBuilderSql(kind, context, tables, builder) : '');
  function runBuilder() { void runSql(builderSql, 0); }
  function openBuilderInEditor(sql: string) { tab.state.mode = 'write'; appendStatement(sql); }
  function setMode(m: 'write' | 'build') { tab.state.mode = m; if (m === 'write') tick().then(() => editor?.focus()); }

  // ---------- panels ----------
  const panel = $derived<null | 'history' | 'book'>(tab.state.panel ?? null);
  let panelTab = $state<'history' | 'book'>(tab.state.panel ?? 'history');
  let saveRequest = $state(0);
  let askOpen = $state<boolean>(tab.state.askOpen ?? false);
  let ask = $state<AskAI>();

  function togglePanel(which?: 'history' | 'book') {
    if (which) { tab.state.panel = tab.state.panel === which ? null : which; if (tab.state.panel) panelTab = which; return; }
    tab.state.panel = tab.state.panel ? null : panelTab;
  }
  $effect(() => { if (tab.state.panel && tab.state.panel !== panelTab) tab.state.panel = panelTab; });
  function toggleAI() {
    askOpen = !askOpen; tab.state.askOpen = askOpen;
    if (askOpen) tick().then(() => ask?.focus());
  }
  function save() {
    if (tab.state.savedId && text.trim()) {
      const id = tab.state.savedId as string;
      api.saveQuery({ query: { id, connectionId: tab.connectionId ?? null, name: tab.title, query: text, updatedAt: new Date().toISOString() } })
        .then((q) => { tab.state.savedText = q.query; updateDirty(); toast('success', `Saved "${q.name}"`); historyKey++; })
        .catch((e) => toast('error', `Could not save: ${e?.message ?? e}`));
      return;
    }
    if (!text.trim()) { toast('info', 'Write a query to save first.'); return; }
    tab.state.panel = 'book'; panelTab = 'book'; saveRequest++;
  }
  function openSaved(q: SavedQuery) {
    if (q.connectionId && q.connectionId !== tab.connectionId) pickConnection(q.connectionId);
    tab.state.mode = 'write';
    tab.state.savedId = q.id; tab.state.savedText = q.query; tab.title = q.name;
    tab.state.text = q.query;
    editor?.setText(q.query);
    updateDirty();
  }
  function onSaved(q: SavedQuery) { tab.state.savedId = q.id; tab.state.savedText = q.query; tab.title = q.name; updateDirty(); }
  async function runText(sql: string) { appendStatement(sql); await runSql(sql, 0); }

  // ---------- results ----------
  const current = $derived(active >= 0 ? results[active] : undefined);
  function tabLabel(r: QueryResult, i: number): string {
    const ms = Math.round(r.durationMs);
    if (r.columns.length) return `Result ${i + 1} · ${r.rows.length.toLocaleString()}${r.truncated ? '+' : ''} rows · ${ms} ms`;
    return `${verbOf(r.statement ?? lastRun.sql)} · ${(r.rowsAffected ?? 0).toLocaleString()} rows`;
  }
  const lastQuery = $derived(current?.statement ?? lastRun.sql);
  const starters = $derived(kind ? starterQueries(kind, tables, context) : []);
  const showEmpty = $derived(!results.length && !plan && !error && !running);
  function goToError() { if (error?.range) { tab.state.mode = 'write'; tick().then(() => editor?.markError(error!.range)); } }

  // ---------- lifecycle ----------
  const ctl: QueryController = {
    run: () => void run(), runAll: () => void runAll(), format, explain: () => void explain(), save,
    toggleBuilder: () => { if (canBuild) setMode(mode === 'build' ? 'write' : 'build'); },
    toggleAI, toggleHistory: () => togglePanel(), focus: () => editor?.focus(),
  };
  onMount(() => { controllers.set(tab.id, ctl); if (mode === 'write') editor?.focus(); });
  onDestroy(() => { controllers.delete(tab.id); clearInterval(ticker); clearTimeout(dirtyTimer); updateDirty(); });

  const runKeys = formatShortcut('Mod+Enter').join('');
  const hasAi = $derived(aiConfigured());
  const placeholderText = $derived(kind === 'redis' ? 'GET user:42' : paradigm === 'document' ? 'db.users.find({ active: true }).limit(20)' : 'SELECT * FROM …');
  const suggestedName = $derived(tab.state.savedId ? tab.title : (text.replace(/--[^\n]*/g, '').trim().split(/\s+/).slice(0, 5).join(' ') || 'Untitled query'));
</script>

<div class="qv" class:left={tab.state.panelSide === 'left'}>
  <div class="main">
    <!-- toolbar -->
    <div class="bar" role="toolbar" aria-label="Query actions">
      <div class="ctx">
        {#if conn}
          <DbIcon kind={conn.kind} size={14} />
        {:else}
          <Database size={14} strokeWidth={1.75} />
        {/if}
        <Select label="Connection" size="md" value={tab.connectionId ?? ''} width="168px"
          options={[...(tab.connectionId ? [] : [{ value: '', label: 'Pick a connection' }]), ...connectable.map((c) => ({ value: c.id, label: c.name }))]}
          onchange={(v) => v && pickConnection(v)} />
        {#if conn}<EnvBadge env={conn.env} riskyOnly />{/if}
        {#if conn && hasContext(conn.kind) && contexts.length > 1}
          <Select label={paradigm === 'document' ? 'Database' : conn.kind === 'redis' ? 'Database index' : conn.kind === 'postgres' || conn.kind === 'mssql' ? 'Schema' : 'Database'}
            value={context} width="132px" options={contexts.map((c) => ({ value: c, label: conn.kind === 'redis' ? `db ${c}` : c }))}
            onchange={(v) => (tab.state.context = v)} />
        {/if}
      </div>

      {#if canBuild}
        <Segmented label="Query mode" size="sm" value={mode} onchange={setMode}
          options={[{ value: 'write', label: 'Write', icon: PencilLine }, { value: 'build', label: 'Build', icon: MousePointerClick, hint: 'Build a query by clicking' }]} />
      {/if}

      <span class="spacer"></span>

      <div class="acts">
        {#if running}
          <button class="btn btn-danger" onclick={cancel} aria-label="Cancel query"><Square size={12} strokeWidth={2} fill="currentColor" />Cancel<span class="num el">{fmtElapsed(elapsed)}</span></button>
        {:else}
          <button class="btn btn-primary" onclick={() => void run()} disabled={!conn || !queryable} title="Run {mode === 'write' ? 'the selection or statement at the cursor' : 'the built query'}">
            <Play size={13} strokeWidth={2} fill="currentColor" />Run <span class="kbd-on-accent">{runKeys}</span>
          </button>
        {/if}
        {#if mode === 'write'}
          <button class="btn btn-ghost" onclick={() => void runAll()} disabled={!conn || running} title="Run every statement ({formatShortcut('Mod+Shift+Enter').join('')})"><ListEnd size={14} strokeWidth={1.75} /><span class="lbl">Run all</span></button>
        {/if}
        {#if explainSupported(kind)}
          <span class="explain">
            <button class="btn btn-ghost" onclick={() => void explain()} disabled={running} title="Show the query plan ({formatShortcut('Mod+Shift+E').join('')})"><Activity size={14} strokeWidth={1.75} /><span class="lbl">Explain</span></button>
            {#if kind !== 'sqlite'}
              <label class="an" title="Also run the query and measure real timings"><input type="checkbox" bind:checked={explainAnalyze} />analyze</label>
            {/if}
          </span>
        {/if}
        {#if isSql && mode === 'write'}
          <button class="btn btn-ghost" onclick={format} title="Format SQL ({formatShortcut('Mod+Shift+F').join('')})" aria-label="Format SQL"><AlignLeft size={14} strokeWidth={1.75} /><span class="lbl">Format</span></button>
        {/if}
        <button class="btn btn-ghost" onclick={save} title="Save to SQL book ({formatShortcut('Mod+S').join('')})" aria-label="Save to SQL book"><Save size={14} strokeWidth={1.75} /><span class="lbl">Save</span></button>
        <button class="btn btn-ghost" class:on={askOpen} onclick={toggleAI} aria-pressed={askOpen} title="Ask AI ({formatShortcut('Mod+J').join('')})"><Sparkles size={14} strokeWidth={1.75} /><span class="lbl">Ask AI</span></button>
        <button class="btn btn-ghost btn-icon" class:on={!!panel} onclick={() => togglePanel()} aria-pressed={!!panel} aria-label="History and SQL book" title="History and SQL book ({formatShortcut('Mod+Shift+H').join('')})"><History size={14} strokeWidth={1.75} /></button>
      </div>
    </div>

    {#if askOpen && queryable}
      <AskAI bind:this={ask} {kind} tables={tables ?? []} {context}
        getText={() => editor?.getText() ?? text}
        onInsert={(s) => appendStatement(s)}
        onReplace={(s) => { tab.state.mode = 'write'; setText(s); }}
        onRun={(s) => void runText(s)}
        onClose={() => { askOpen = false; tab.state.askOpen = false; editor?.focus(); }} />
    {/if}

    {#if !queryable}
      <EmptyState icon={Database} title="Vector databases are browsed, not queried" text="Open a collection from the sidebar to search by vector or by id." />
    {:else if !conn}
      <EmptyState icon={Database} title="Pick a connection" text={connectable.length ? 'Choose where this query should run.' : 'Add a connection first, then come back to write queries.'}>
        {#snippet action()}
          {#if connectable.length}
            <Select label="Connection" value="" width="220px" options={[{ value: '', label: 'Choose connection' }, ...connectable.map((c) => ({ value: c.id, label: c.name }))]} onchange={(v) => v && pickConnection(v)} />
          {:else}
            <button class="btn btn-primary" onclick={() => (ws.connectionDialog = { open: true, editing: null })}>New connection</button>
          {/if}
        {/snippet}
      </EmptyState>
    {:else}
      <div class="work">
        <Splitter direction="vertical" bind:size={editorH} min={96} max={900} storageKey="query-editor" label="Resize editor and results">
          {#snippet first()}
            <div class="top">
              {#if mode === 'write'}
                <Editor bind:this={editor} value={text} {kind} {index} {placeholderText}
                  onChange={onEditorChange} onRun={() => void run()} onRunAll={() => void runAll()} onSave={save} onFormat={format} onAsk={toggleAI} />
              {:else}
                <QueryBuilder {kind} schema={context} {tables} loading={schemaLoading} bind:state={tab.state.builder} {running}
                  onRun={(s) => void runSql(s, 0)} onOpenEditor={openBuilderInEditor} />
              {/if}
            </div>
          {/snippet}
          {#snippet second()}
            <div class="results" aria-live="polite">
              {#if results.length + (plan ? 1 : 0) > 1 || (plan && results.length)}
                <div class="rtabs" role="tablist">
                  {#each results as r, i (i)}
                    <button role="tab" aria-selected={active === i} class:on={active === i} onclick={() => (active = i)}>{tabLabel(r, i)}</button>
                  {/each}
                  {#if plan}<button role="tab" aria-selected={active === -1} class:on={active === -1} onclick={() => (active = -1)}>Plan{planAnalyze ? ' · analyzed' : ''}</button>{/if}
                </div>
              {/if}

              {#if running}
                <div class="state"><Spinner size={16} /><span>Running for <span class="num">{fmtElapsed(elapsed)}</span></span><button class="btn" onclick={cancel}>Cancel</button></div>
              {:else if error}
                <div class="error" role="alert">
                  <div class="etitle"><CircleAlert size={15} strokeWidth={1.75} />Query failed</div>
                  <pre class="emsg mono selectable">{error.message}</pre>
                  <div class="eacts">
                    {#if error.range && mode === 'write'}<button class="btn" onclick={goToError}>Show in editor</button>{/if}
                    {#if hasAi}<button class="btn btn-primary" onclick={async () => { askOpen = true; tab.state.askOpen = true; await tick(); void ask?.fix(error!.message); }}><Sparkles size={13} strokeWidth={1.75} />Fix with AI</button>{/if}
                    <button class="btn btn-ghost" onclick={() => { error = null; editor?.markError(null); }}>Dismiss</button>
                  </div>
                </div>
              {:else if active === -1 && plan}
                <ExplainView result={plan} {kind} />
              {:else if current}
                {#if current.notices?.length}<div class="notices">{#each current.notices as n}<div>{n}</div>{/each}</div>{/if}
                {#if current.columns.length}
                  <div class="grid"><ResultGrid result={current} onPin={() => void pinToWorkbook(current, tab.connectionId, lastQuery, tab.title)} /></div>
                {:else}
                  <div class="done">
                    <div class="big num">{(current.rowsAffected ?? 0).toLocaleString()} {(current.rowsAffected ?? 0) === 1 ? 'row' : 'rows'} affected</div>
                    <div class="muted">{verbOf(current.statement ?? lastRun.sql)} finished in {Math.round(current.durationMs)} ms</div>
                    {#if current.statement}<pre class="mono stmt selectable">{current.statement}</pre>{/if}
                  </div>
                {/if}
                {#if current.truncated}<div class="foot muted">Showing the first {current.rows.length.toLocaleString()} rows. Add a LIMIT or raise the row limit in Settings to see more.</div>{/if}
              {:else if showEmpty}
                <div class="start">
                  <h2>{text.trim() ? 'Ready when you are' : 'Run your first query'}</h2>
                  <p class="muted">
                    {#if mode === 'build'}Pick a table, tick columns and add filters. Run it from the preview.{:else}Type SQL and press <span class="kbds">{#each formatShortcut('Mod+Enter') as k}<kbd>{k}</kbd>{/each}</span> to run the statement under the cursor.{/if}
                  </p>
                  {#if starters.length && mode === 'write' && !text.trim()}
                    <div class="starters">
                      {#each starters as s (s.title)}
                        <button class="starter" onclick={() => void runText(s.query)}>
                          <span class="st">{s.title}</span><span class="sh">{s.hint}</span>
                          <code class="mono sq">{s.query.replace(/\s+/g, ' ')}</code>
                        </button>
                      {/each}
                    </div>
                  {/if}
                  <ul class="tips">
                    <li><Lightbulb size={13} strokeWidth={1.75} /><span><kbd>{formatShortcut('Mod+Shift+Enter').join('')}</kbd> runs every statement in the editor. Statements are split on semicolons.</span></li>
                    <li><Sparkles size={13} strokeWidth={1.75} /><span><kbd>{formatShortcut('Mod+J').join('')}</kbd> asks AI to write a query from plain language.</span></li>
                    {#if canBuild}<li><MousePointerClick size={13} strokeWidth={1.75} /><span>Switch to <b>Build</b> to make a query by clicking tables, columns and filters.</span></li>{/if}
                  </ul>
                </div>
              {/if}
            </div>
          {/snippet}
        </Splitter>
      </div>
    {/if}
  </div>

  {#if panel}
    <div class="panel" style:order={tab.state.panelSide === 'left' ? -1 : 1}>
      <button class="swap btn btn-icon" aria-label="Move panel to the {tab.state.panelSide === 'left' ? 'right' : 'left'}" title="Move panel" onclick={() => (tab.state.panelSide = tab.state.panelSide === 'left' ? 'right' : 'left')}>
        {#if tab.state.panelSide === 'left'}<PanelRight size={13} strokeWidth={1.75} />{:else}<PanelLeft size={13} strokeWidth={1.75} />{/if}
      </button>
      <SidePanel connectionId={tab.connectionId} bind:tab={panelTab} refreshKey={historyKey} currentText={text} {suggestedName} savedId={tab.state.savedId} {saveRequest}
        onInsert={(s) => appendStatement(s)} onRun={(s) => void runText(s)} onOpenSaved={openSaved} {onSaved} onClose={() => (tab.state.panel = null)} />
    </div>
  {/if}
</div>

<style>
  .qv { display: flex; height: 100%; min-height: 0; background: var(--surface-2); }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .panel { width: 300px; flex: none; border-left: 1px solid var(--line); position: relative; min-height: 0; }
  .qv.left .panel { border-left: 0; border-right: 1px solid var(--line); }
  .swap { position: absolute; z-index: 2; top: 3px; right: 40px; width: 24px; height: 24px; }
  .bar { display: flex; align-items: center; gap: 12px; padding: 6px 12px; border-bottom: 1px solid var(--line); flex: none; container-type: inline-size; flex-wrap: wrap; }
  .ctx { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .spacer { flex: 1; }
  .acts { display: flex; align-items: center; gap: 4px; }
  .acts .btn.on { background: var(--accent-soft); color: var(--accent); }
  .kbd-on-accent { font-size: var(--fs-micro); opacity: 0.7; font-weight: 400; letter-spacing: 0.02em; }
  .el { font-weight: 400; opacity: 0.85; }
  .explain { display: inline-flex; align-items: center; gap: 2px; }
  .an { display: inline-flex; align-items: center; gap: 4px; font-size: var(--fs-micro); color: var(--muted); cursor: pointer; padding-right: 4px; }
  .an input { accent-color: var(--accent); margin: 0; }
  @container (max-width: 860px) { .lbl { display: none; } .acts .btn-ghost:not(.btn-icon) { width: var(--h-control); padding: 0; } }
  .work { flex: 1; min-height: 0; display: flex; }
  .top { flex: 1; min-height: 0; }
  .results { display: flex; flex-direction: column; flex: 1; min-height: 0; background: var(--surface-2); }
  .rtabs { display: flex; gap: 2px; padding: 4px 8px 0; border-bottom: 1px solid var(--line); overflow-x: auto; flex: none; }
  .rtabs button { height: 26px; padding: 0 10px; border: 0; background: none; color: var(--muted); font-size: var(--fs-sm); border-radius: var(--r-sm) var(--r-sm) 0 0; cursor: pointer; white-space: nowrap; font-variant-numeric: tabular-nums; border-bottom: 2px solid transparent; }
  .rtabs button:hover { color: var(--text); }
  .rtabs button.on { color: var(--text); border-bottom-color: var(--accent); }
  .grid { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .grid > :global(*) { flex: 1; min-height: 0; }
  .state { display: flex; align-items: center; gap: 10px; padding: 20px 16px; color: var(--text-2); }
  .error { margin: 12px; border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent); background: var(--danger-soft); border-radius: var(--r-lg); padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; overflow: auto; }
  .etitle { display: flex; align-items: center; gap: 6px; color: var(--danger); font-weight: 500; }
  .emsg { margin: 0; white-space: pre-wrap; word-break: break-word; color: var(--text); }
  .eacts { display: flex; gap: 6px; }
  .notices { padding: 6px 12px; background: var(--warning-soft); color: var(--text-2); font-size: var(--fs-sm); flex: none; }
  .done { padding: 24px 16px; display: flex; flex-direction: column; gap: 4px; }
  .done .big { font-size: var(--fs-hero); font-weight: 500; }
  .stmt { margin: 12px 0 0; padding: 8px 12px; background: var(--surface-1); border-radius: var(--r); color: var(--text-2); white-space: pre-wrap; max-width: 80ch; }
  .foot { padding: 4px 12px; border-top: 1px solid var(--line); font-size: var(--fs-sm); flex: none; }
  .start { padding: 24px 24px; overflow: auto; max-width: 880px; }
  .start h2 { margin: 0 0 4px; font-size: var(--fs-hero); font-weight: 500; }
  .start p { margin: 0 0 16px; }
  .kbds { display: inline-flex; gap: 2px; vertical-align: middle; }
  .starters { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 8px; margin-bottom: 20px; }
  .starter { text-align: left; display: flex; flex-direction: column; gap: 2px; padding: 10px 12px; border: 1px solid var(--line-strong); background: var(--surface-1); border-radius: var(--r-lg); cursor: pointer; min-width: 0; transition: border-color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease); }
  .starter:hover { border-color: var(--accent); background: var(--hover); }
  .st { font-weight: 500; }
  .sh { color: var(--muted); font-size: var(--fs-sm); }
  .sq { margin-top: 6px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-sm); }
  .tips { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }
  .tips li { display: flex; gap: 8px; align-items: flex-start; }
  .tips li :global(svg) { margin-top: 2px; color: var(--muted); flex: none; }
</style>
