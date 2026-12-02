<script module lang="ts">
  import { registerVizCommands } from './commands';
  registerVizCommands();
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import { api, uid, type QueryResult, type Workbook, type WorkbookCard } from '../api';
  import { ws, type Tab } from '../state/workspace.svelte';
  import { confirmAction } from '../state/dialogs.svelte';
  import { toast } from '../state/commands.svelte';
  import ResultGrid from '../grid/ResultGrid.svelte';
  import ChartView from './ChartView.svelte';
  import InlineEdit from './InlineEdit.svelte';
  import { newWorkbook } from './commands';
  import RefreshCw from 'lucide-svelte/icons/refresh-cw';
  import Pencil from 'lucide-svelte/icons/pencil';
  import CopyPlus from 'lucide-svelte/icons/copy-plus';
  import Trash2 from 'lucide-svelte/icons/trash-2';
  import GripVertical from 'lucide-svelte/icons/grip-vertical';
  import Plus from 'lucide-svelte/icons/plus';
  import ChevronDown from 'lucide-svelte/icons/chevron-down';
  import Folder from 'lucide-svelte/icons/folder';
  import Timer from 'lucide-svelte/icons/timer';

  let { tab }: { tab: Tab } = $props();

  type Run = { status: 'loading' | 'ok' | 'error'; result?: QueryResult; error?: string; at?: number };
  let all = $state<Workbook[]>([]);
  let loaded = $state(false);
  let runs = $state<Record<string, Run>>({});
  let editId = $state<string | null>(null);
  let menuOpen = $state(false);
  let auto = $state<string>(tab.state.autoRefresh ?? 'off');
  let ed = $state<{ title: string; connectionId: string; query: string; view: WorkbookCard['view']; x: string; y: string[]; w: 1 | 2 | 3; h: 1 | 2 } | null>(null);

  const wb = $derived(all.find((w) => w.id === tab.state.workbookId));
  const VIEWS: WorkbookCard['view'][] = ['table', 'bar', 'line', 'area', 'pie', 'scatter', 'metric'];

  async function init() {
    all = await api.listWorkbooks();
    if (!all.find((w) => w.id === tab.state.workbookId)) {
      const latest = [...all].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0];
      tab.state.workbookId = latest?.id;
    }
    loaded = true;
  }
  $effect(() => { void init(); });
  $effect(() => { if (wb) tab.title = wb.name; });
  // run every card of a workbook once when it becomes the current one
  let ranFor = '';
  $effect(() => { if (wb && ranFor !== wb.id) { ranFor = wb.id; wb.cards.forEach((c) => void run(c)); } });

  let saveT: ReturnType<typeof setTimeout> | undefined;
  function touch() {
    if (!wb) return;
    wb.updatedAt = new Date().toISOString();
    clearTimeout(saveT);
    const snap = $state.snapshot(wb) as Workbook;
    saveT = setTimeout(() => { api.saveWorkbook({ workbook: snap }).catch((e) => toast('error', `Could not save workbook: ${e?.message ?? e}`)); }, 450);
  }

  async function run(c: WorkbookCard) {
    runs[c.id] = { status: 'loading', result: runs[c.id]?.result, at: runs[c.id]?.at };
    try {
      if (!c.query.trim()) throw new Error('This card has no query. Edit it to add one.');
      await ws.connect(c.connectionId);
      const res = await api.execute({ connectionId: c.connectionId, query: c.query, options: { queryId: uid('q'), limit: 5000 } });
      const r = res.find((x) => x.columns.length) ?? res[0];
      runs[c.id] = r ? { status: 'ok', result: r, at: Date.now() } : { status: 'error', error: 'The query returned no result set.' };
    } catch (e: any) {
      runs[c.id] = { status: 'error', error: e?.message ?? String(e), result: undefined };
    }
  }
  const refreshAll = () => wb?.cards.forEach((c) => void run(c));

  $effect(() => {
    tab.state.autoRefresh = auto;
    const ms = auto === '30s' ? 30000 : auto === '1m' ? 60000 : auto === '5m' ? 300000 : 0;
    if (!ms) return;
    const t = setInterval(() => { if (ws.activeTabId === tab.id) refreshAll(); }, ms);
    return () => clearInterval(t);
  });

  // ---------- workbook actions ----------
  async function createWb() { menuOpen = false; await newWorkbook(); all = await api.listWorkbooks(); }
  async function deleteWb() {
    if (!wb) return;
    if (!(await confirmAction({ title: `Delete workbook "${wb.name}"?`, body: 'Its cards are removed. Saved queries and history stay.', danger: true, confirmLabel: 'Delete workbook' }))) return;
    const id = wb.id;
    await api.deleteWorkbook({ id });
    all = all.filter((w) => w.id !== id);
    tab.state.workbookId = all[0]?.id;
    menuOpen = false;
  }
  const folders = $derived.by(() => {
    const m = new Map<string, Workbook[]>();
    for (const w of [...all].sort((a, b) => a.name.localeCompare(b.name))) m.set(w.folder || '', [...(m.get(w.folder || '') ?? []), w]);
    return [...m.entries()].sort((a, b) => (a[0] === '' ? -1 : b[0] === '' ? 1 : a[0].localeCompare(b[0])));
  });

  // ---------- card actions ----------
  function addCard() {
    if (!wb) return;
    const c: WorkbookCard = { id: uid('c_'), title: 'New card', connectionId: ws.activeConnectionId ?? ws.connections[0]?.id ?? '', query: '', view: 'table', w: 1, h: 1 };
    wb.cards.push(c);
    touch();
    openEdit(c);
  }
  function dup(c: WorkbookCard) {
    if (!wb) return;
    const i = wb.cards.findIndex((x) => x.id === c.id);
    const copy = { ...$state.snapshot(c), id: uid('c_'), title: c.title + ' copy' } as WorkbookCard;
    wb.cards.splice(i + 1, 0, copy);
    touch();
    if (runs[c.id]) runs[copy.id] = runs[c.id];
  }
  async function del(c: WorkbookCard) {
    if (!wb) return;
    if (!(await confirmAction({ title: `Delete "${c.title}"?`, danger: true, confirmLabel: 'Delete card' }))) return;
    wb.cards = wb.cards.filter((x) => x.id !== c.id);
    delete runs[c.id];
    touch();
  }
  function openEdit(c: WorkbookCard) {
    editId = c.id;
    ed = { title: c.title, connectionId: c.connectionId, query: c.query, view: c.view, x: c.x ?? '', y: [...(c.y ?? [])], w: c.w, h: c.h };
  }
  function applyEdit(c: WorkbookCard) {
    if (!ed) return;
    const rerun = c.query !== ed.query || c.connectionId !== ed.connectionId;
    Object.assign(c, { title: ed.title || c.title, connectionId: ed.connectionId, query: ed.query, view: ed.view, x: ed.x || undefined, y: ed.y.length ? ed.y : undefined, w: ed.w, h: ed.h });
    editId = null; ed = null;
    touch();
    if (rerun || !runs[c.id]) void run(c);
  }
  const edCols = (id: string) => runs[id]?.result?.columns.map((c) => c.name) ?? [];

  // ---------- drag to reorder ----------
  let grid: HTMLDivElement | undefined = $state();
  let dragId = $state<string | null>(null);
  let g = { sx: 0, sy: 0, ox: 0, oy: 0, tx: 0, ty: 0, px: 0, py: 0 };
  const cardEl = (id: string) => grid?.querySelector<HTMLElement>(`[data-cid="${id}"]`) ?? null;

  function dstart(e: PointerEvent, id: string) {
    const el = cardEl(id);
    if (!el || e.button !== 0) return;
    const r = el.getBoundingClientRect();
    g = { sx: e.clientX, sy: e.clientY, ox: r.left, oy: r.top, tx: 0, ty: 0, px: e.clientX, py: e.clientY };
    dragId = id;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function place() {
    const el = dragId ? cardEl(dragId) : null;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const lx = r.left - g.tx, ly = r.top - g.ty;
    g.tx = g.ox + (g.px - g.sx) - lx; g.ty = g.oy + (g.py - g.sy) - ly;
    el.style.transform = `translate(${g.tx}px, ${g.ty}px)`;
  }
  async function dmove(e: PointerEvent) {
    if (!dragId || !wb) return;
    g.px = e.clientX; g.py = e.clientY;
    place();
    const over = document.elementsFromPoint(e.clientX, e.clientY).map((n) => (n as HTMLElement).closest?.('[data-cid]') as HTMLElement | null).find((n) => n && n.dataset.cid !== dragId);
    if (!over) return;
    const from = wb.cards.findIndex((c) => c.id === dragId), to = wb.cards.findIndex((c) => c.id === over.dataset.cid);
    if (from < 0 || to < 0 || from === to) return;
    const before = new Map<string, DOMRect>();
    grid!.querySelectorAll<HTMLElement>('[data-cid]').forEach((n) => { if (n.dataset.cid !== dragId) before.set(n.dataset.cid!, n.getBoundingClientRect()); });
    const [m] = wb.cards.splice(from, 1);
    wb.cards.splice(to, 0, m);
    await tick();
    grid!.querySelectorAll<HTMLElement>('[data-cid]').forEach((n) => {
      const b = before.get(n.dataset.cid!);
      if (!b) return;
      const a = n.getBoundingClientRect();
      const dx = b.left - a.left, dy = b.top - a.top;
      if (dx || dy) n.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration: 200, easing: 'cubic-bezier(.2,.8,.2,1)' });
    });
    place();
  }
  function dend() {
    if (!dragId) return;
    const el = cardEl(dragId);
    if (el) {
      const t = `translate(${g.tx}px, ${g.ty}px)`;
      el.animate([{ transform: t }, { transform: 'none' }], { duration: 180, easing: 'cubic-bezier(.2,.8,.2,1)' });
      el.style.transform = '';
    }
    dragId = null;
    touch();
  }

  const ago = (t?: number) => { if (!t) return ''; const s = Math.round((Date.now() - t) / 1000); return s < 5 ? 'just now' : s < 90 ? `${s}s ago` : `${Math.round(s / 60)}m ago`; };
</script>

<svelte:window onpointerdown={(e) => { if (menuOpen && !(e.target as Element).closest?.('.wsw')) menuOpen = false; }} />

<div class="wbv">
  {#if !loaded}
    <div class="msg muted">Loading workbooks…</div>
  {:else if !wb}
    <div class="msg">
      <div class="hero">No workbooks yet</div>
      <div class="muted">A workbook is a dashboard of saved queries, charts and tables.</div>
      <button class="btn btn-primary" onclick={createWb}><Plus size={14} />New workbook</button>
    </div>
  {:else}
    <div class="top">
      <div class="wsw">
        <button class="btn btn-ghost sw" aria-haspopup="menu" aria-expanded={menuOpen} aria-label="Switch workbook" onclick={() => (menuOpen = !menuOpen)}><ChevronDown size={14} /></button>
        {#if menuOpen}
          <div class="popover menu" role="menu">
            {#each folders as [folder, list] (folder)}
              {#if folder}<div class="fold"><Folder size={12} />{folder}</div>{/if}
              {#each list as w (w.id)}
                <button class="mi" class:cur={w.id === wb.id} role="menuitem" onclick={() => { tab.state.workbookId = w.id; menuOpen = false; }}>
                  <span class="mn">{w.name}</span><span class="muted num">{w.cards.length}</span>
                </button>
              {/each}
            {/each}
            <hr class="divider" />
            <button class="mi" role="menuitem" onclick={createWb}><Plus size={14} />New workbook</button>
            <label class="mi fl"><Folder size={14} /><input class="input" placeholder="Folder for this workbook" aria-label="Folder for this workbook" value={wb.folder ?? ''}
              onchange={(e) => { wb.folder = e.currentTarget.value.trim() || null; touch(); }} /></label>
            <button class="mi danger" role="menuitem" onclick={deleteWb}><Trash2 size={14} />Delete workbook</button>
          </div>
        {/if}
      </div>
      <InlineEdit class="wname" value={wb.name} label="Rename workbook" onsave={(v) => { wb.name = v; touch(); }} />
      <span class="muted num cnt">{wb.cards.length} {wb.cards.length === 1 ? 'card' : 'cards'}</span>
      <span class="sp"></span>
      <label class="auto" title="Auto-refresh"><Timer size={14} />
        <select class="input" bind:value={auto} aria-label="Auto-refresh interval">
          <option value="off">Auto-refresh off</option><option value="30s">Every 30 s</option><option value="1m">Every minute</option><option value="5m">Every 5 minutes</option>
        </select>
      </label>
      <button class="btn" onclick={refreshAll}><RefreshCw size={14} />Refresh all</button>
      <button class="btn btn-primary" onclick={addCard}><Plus size={14} />Add card</button>
    </div>

    {#if !wb.cards.length}
      <div class="msg">
        <div class="hero">Pin results from any query to build a dashboard</div>
        <div class="muted">Run a query, then pin its table or chart here. Cards refresh whenever you open the workbook.</div>
        <button class="btn btn-primary" onclick={() => ws.newQueryTab()}>New query</button>
      </div>
    {:else}
      <div class="scroll">
        <div class="grid" bind:this={grid}>
          {#each wb.cards as c (c.id)}
            {@const r = runs[c.id]}
            <section class="wc" class:drag={dragId === c.id} data-cid={c.id} data-w={c.w} style:grid-column="span {c.w}" style:grid-row="span {c.h}" aria-label={c.title}>
              <header class="ch">
                <button class="btn btn-icon grip" aria-label="Drag to reorder" title="Drag to reorder" onpointerdown={(e) => dstart(e, c.id)} onpointermove={dmove} onpointerup={dend} onpointercancel={dend}><GripVertical size={14} /></button>
                <InlineEdit class="ct" value={c.title} label="Rename card" onsave={(v) => { c.title = v; touch(); }} />
                {#if r?.status === 'ok' && r.result}<span class="meta muted num">{r.result.rows.length.toLocaleString()} rows{r.result.truncated ? '+' : ''} · {ago(r.at)}</span>{/if}
                <button class="btn btn-icon" aria-label="Refresh card" title="Refresh" onclick={() => run(c)}><span class:spin={r?.status === 'loading'} class="ri"><RefreshCw size={14} /></span></button>
                <button class="btn btn-icon" aria-label="Edit card" title="Edit" onclick={() => openEdit(c)}><Pencil size={14} /></button>
                <button class="btn btn-icon" aria-label="Duplicate card" title="Duplicate" onclick={() => dup(c)}><CopyPlus size={14} /></button>
                <button class="btn btn-icon" aria-label="Delete card" title="Delete" onclick={() => del(c)}><Trash2 size={14} /></button>
              </header>
              <div class="cb">
                {#if editId === c.id && ed}
                  <form class="edit" onsubmit={(e) => { e.preventDefault(); applyEdit(c); }}>
                    <label class="f"><span class="label">Connection</span>
                      <select class="input" bind:value={ed.connectionId}>{#each ws.connections as cn}<option value={cn.id}>{cn.name}</option>{/each}</select></label>
                    <label class="f grow"><span class="label">Query</span>
                      <textarea class="input mono q" spellcheck="false" bind:value={ed.query} placeholder="SELECT …"></textarea></label>
                    <div class="f"><span class="label">Show as</span>
                      <div class="seg">{#each VIEWS as v}<button type="button" class="seg-b" class:on={ed.view === v} aria-pressed={ed.view === v} onclick={() => (ed!.view = v)}>{v}</button>{/each}</div></div>
                    {#if ed.view !== 'table'}
                      {@const cols = edCols(c.id)}
                      <div class="row2">
                        <label class="f"><span class="label">X</span>
                          <select class="input" bind:value={ed.x}><option value="">Auto</option>{#each cols as n}<option value={n}>{n}</option>{/each}</select></label>
                        <label class="f"><span class="label">Y (comma separated)</span>
                          <input class="input" value={ed.y.join(', ')} placeholder="Auto" list="cols-{c.id}" onchange={(e) => (ed!.y = e.currentTarget.value.split(',').map((s) => s.trim()).filter(Boolean))} /></label>
                        <datalist id="cols-{c.id}">{#each cols as n}<option value={n}></option>{/each}</datalist>
                      </div>
                    {/if}
                    <div class="row2">
                      <div class="f"><span class="label">Width</span>
                        <div class="seg">{#each [1, 2, 3] as n}<button type="button" class="seg-b" class:on={ed.w === n} aria-pressed={ed.w === n} onclick={() => (ed!.w = n as 1 | 2 | 3)}>{n}</button>{/each}</div></div>
                      <div class="f"><span class="label">Height</span>
                        <div class="seg">{#each [1, 2] as n}<button type="button" class="seg-b" class:on={ed.h === n} aria-pressed={ed.h === n} onclick={() => (ed!.h = n as 1 | 2)}>{n}</button>{/each}</div></div>
                      <span class="sp"></span>
                      <button type="button" class="btn" onclick={() => { editId = null; ed = null; }}>Cancel</button>
                      <button type="submit" class="btn btn-primary">Apply</button>
                    </div>
                  </form>
                {:else if !r || (r.status === 'loading' && !r.result)}
                  <div class="state muted">Running query…</div>
                {:else if r.status === 'error'}
                  <div class="state"><div>Query failed</div><div class="muted selectable err">{r.error}</div><button class="btn" onclick={() => run(c)}>Retry</button></div>
                {:else if r.result}
                  {#if c.view === 'table'}
                    <ResultGrid result={r.result} />
                  {:else}
                    <ChartView result={r.result} x={c.x} y={c.y} kind={c.view} controls={false} />
                  {/if}
                {/if}
              </div>
            </section>
          {/each}
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .wbv { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--bg); }
  .msg { flex: 1; display: grid; place-content: center; gap: 10px; text-align: center; justify-items: center; padding: 24px; }
  .hero { font-size: var(--fs-hero); color: var(--text); }
  .top { display: flex; align-items: center; gap: 8px; padding: 8px 16px; border-bottom: 1px solid var(--line); background: var(--surface-2); flex: none; flex-wrap: wrap; }
  :global(.wname) { font-size: var(--fs-title); font-weight: 500; max-width: 340px; height: 28px !important; }
  .cnt { font-size: var(--fs-sm); }
  .sp { flex: 1; }
  .wsw { position: relative; }
  .sw { width: 28px; padding: 0; }
  .menu { position: absolute; top: calc(100% + 4px); left: 0; z-index: 30; width: 260px; max-height: 70vh; overflow: auto; padding: 4px; }
  .fold { display: flex; align-items: center; gap: 6px; padding: 8px 8px 2px; color: var(--muted); font-size: var(--fs-micro); }
  .mi { display: flex; align-items: center; gap: 8px; width: 100%; min-height: 28px; padding: 0 8px; border: 0; background: transparent; border-radius: var(--r-sm); cursor: pointer; text-align: left; }
  .mi:hover { background: var(--hover); }
  .mi.cur { background: var(--accent-soft); color: var(--accent); }
  .mi.danger { color: var(--danger); }
  .mn { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fl { padding: 2px 8px; } .fl .input { flex: 1; height: 24px; }
  .auto { display: inline-flex; align-items: center; gap: 6px; color: var(--muted); }
  .scroll { flex: 1; overflow: auto; padding: 16px; container-type: inline-size; }
  .grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); grid-auto-rows: 300px; gap: 12px; grid-auto-flow: dense; }
  @container (max-width: 880px) { .grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } .wc[data-w='3'] { grid-column: span 2 !important; } }
  @container (max-width: 560px) { .grid { grid-template-columns: minmax(0, 1fr); } .wc { grid-column: span 1 !important; } }
  .wc { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--surface-2); border: 1px solid var(--line); border-radius: var(--r-lg); overflow: hidden; }
  .wc.drag { position: relative; z-index: 10; box-shadow: var(--shadow-pop); border-color: var(--accent); }
  .ch { display: flex; align-items: center; gap: 2px; height: 36px; padding: 0 4px 0 2px; border-bottom: 1px solid var(--line); flex: none; }
  .grip { cursor: grab; touch-action: none; width: 24px; color: var(--faint); }
  .wc.drag .grip { cursor: grabbing; }
  :global(.ct) { flex: 1; font-weight: 500; min-width: 0; }
  .ch :global(.btn-icon) { width: 26px; height: 26px; }
  .meta { font-size: var(--fs-micro); margin: 0 6px; white-space: nowrap; }
  .ri { display: inline-flex; }
  .spin { animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .cb { flex: 1; min-height: 0; position: relative; overflow: hidden; }
  .state { height: 100%; display: grid; place-content: center; justify-items: center; gap: 8px; text-align: center; padding: 16px; }
  .err { max-width: 100%; font-size: var(--fs-sm); overflow-wrap: anywhere; }
  .edit { height: 100%; overflow: auto; display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; }
  .f { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .f.grow { flex: 1; min-height: 70px; }
  .q { flex: 1; height: auto; min-height: 60px; padding: 6px 8px; resize: none; line-height: 1.5; }
  .row2 { display: flex; gap: 8px; align-items: flex-end; }
  .row2 .f { flex: 1; }
  .seg { display: inline-flex; border: 1px solid var(--line-strong); border-radius: var(--r); padding: 2px; gap: 2px; flex-wrap: wrap; }
  .seg-b { height: 22px; padding: 0 8px; border: 0; background: transparent; color: var(--muted); border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); text-transform: capitalize; }
  .seg-b:hover { color: var(--text); background: var(--hover); }
  .seg-b.on { background: var(--accent-soft); color: var(--accent); }
</style>
