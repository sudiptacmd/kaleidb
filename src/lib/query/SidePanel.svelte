<script lang="ts">
  import { onMount } from 'svelte';
  import { History, BookMarked, Search, Play, Trash2, Pencil, FolderPlus, ChevronRight, ChevronDown, Save, X, RotateCw, Sparkles } from 'lucide-svelte';
  import { api, uid, type HistoryEntry, type SavedQuery } from '../api';
  import { toast } from '../state/commands.svelte';
  import { confirmAction } from '../state/dialogs.svelte';
  import { Spinner } from '../ui';

  interface Props {
    connectionId?: string;
    tab: 'history' | 'book';
    /** Bumps after each run so history refreshes. */
    refreshKey: number;
    currentText: string;
    suggestedName: string;
    /** Set when the editor holds a saved entry. */
    savedId?: string;
    /** Increment to open the inline save form. */
    saveRequest: number;
    onInsert: (text: string) => void;
    onRun: (text: string) => void;
    onOpenSaved: (q: SavedQuery) => void;
    onSaved: (q: SavedQuery) => void;
    onClose: () => void;
  }
  let { connectionId, tab = $bindable(), refreshKey, currentText, suggestedName, savedId, saveRequest, onInsert, onRun, onOpenSaved, onSaved, onClose }: Props = $props();

  // ---------- history ----------
  let entries = $state<HistoryEntry[]>([]);
  let loadingH = $state(false);
  let q = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function loadHistory() {
    loadingH = true;
    try { entries = await api.listHistory({ connectionId: connectionId ?? null, search: q.trim() || undefined, limit: 100 }); }
    catch { entries = []; }
    finally { loadingH = false; }
  }
  $effect(() => { void refreshKey; void connectionId; void tab; if (tab === 'history') loadHistory(); });
  function onSearch() { clearTimeout(timer); timer = setTimeout(loadHistory, 200); }

  function ago(iso: string): string {
    const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
    if (s < 45) return 'just now';
    if (s < 3600) return `${Math.round(s / 60)} min ago`;
    if (s < 86400) return `${Math.round(s / 3600)} h ago`;
    if (s < 86400 * 7) return `${Math.round(s / 86400)} d ago`;
    return new Date(iso).toLocaleDateString();
  }
  const dur = (ms: number) => (ms >= 1000 ? (ms / 1000).toFixed(1) + ' s' : Math.round(ms) + ' ms');
  const oneLine = (s: string) => s.replace(/\s+/g, ' ').trim();

  async function clearHistory() {
    if (!(await confirmAction({ title: 'Clear history for this connection?', body: 'Saved queries in the SQL book are not affected.', danger: true, confirmLabel: 'Clear history' }))) return;
    await api.clearHistory({ connectionId: connectionId ?? null });
    entries = [];
  }

  // ---------- SQL book ----------
  let saved = $state<SavedQuery[]>([]);
  let loadingB = $state(false);
  let bookQ = $state('');
  let collapsed = $state<Record<string, boolean>>({});
  let extraFolders = $state<string[]>([]);
  let saving = $state(false);
  let saveName = $state('');
  let saveFolder = $state('');
  let renaming = $state<string | null>(null);
  let renameText = $state('');
  let dragId = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);
  let newFolder = $state<string | null>(null);

  async function loadBook() {
    loadingB = true;
    try { saved = await api.listSaved(); } catch { saved = []; } finally { loadingB = false; }
  }
  $effect(() => { void tab; void refreshKey; if (tab === 'book') loadBook(); });
  $effect(() => { if (saveRequest > 0) { tab = 'book'; saving = true; saveName = suggestedName; } });

  const visible = $derived(saved.filter((s) => (!s.connectionId || s.connectionId === connectionId) && (!bookQ.trim() || (s.name + ' ' + s.query).toLowerCase().includes(bookQ.trim().toLowerCase()))));
  const folders = $derived([...new Set([...visible.map((s) => s.folder || ''), ...extraFolders, ''])].sort((a, b) => (a === '' ? 1 : b === '' ? -1 : a.localeCompare(b))));
  const inFolder = (f: string) => visible.filter((s) => (s.folder || '') === f);
  const knownFolders = $derived([...new Set([...saved.map((s) => s.folder).filter(Boolean) as string[], ...extraFolders])]);

  async function saveCurrent() {
    const name = saveName.trim();
    if (!name || !currentText.trim()) return;
    const existing = savedId ? saved.find((s) => s.id === savedId) : undefined;
    const rec = await api.saveQuery({ query: { id: existing?.id ?? uid('q'), connectionId: connectionId ?? null, name, query: currentText, folder: saveFolder || existing?.folder || null, updatedAt: new Date().toISOString() } });
    saving = false; saveFolder = '';
    toast('success', `Saved "${rec.name}" to the SQL book`);
    onSaved(rec);
    await loadBook();
  }
  async function rename(s: SavedQuery) {
    const name = renameText.trim();
    renaming = null;
    if (!name || name === s.name) return;
    await api.saveQuery({ query: { ...s, name, updatedAt: new Date().toISOString() } });
    await loadBook();
  }
  async function remove(s: SavedQuery) {
    if (!(await confirmAction({ title: `Delete "${s.name}"?`, body: 'This removes it from the SQL book.', danger: true, confirmLabel: 'Delete' }))) return;
    await api.deleteSaved({ id: s.id });
    await loadBook();
  }
  async function moveTo(id: string, folder: string) {
    const s = saved.find((x) => x.id === id);
    dragId = null; dropTarget = null;
    if (!s || (s.folder || '') === folder) return;
    await api.saveQuery({ query: { ...s, folder: folder || null, updatedAt: new Date().toISOString() } });
    await loadBook();
  }
  function commitFolder() {
    const n = (newFolder ?? '').trim();
    newFolder = null;
    if (n && !knownFolders.includes(n)) extraFolders = [...extraFolders, n];
  }
  onMount(() => () => clearTimeout(timer));
</script>

<aside class="side" aria-label="Query history and SQL book">
  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === 'history'} class:on={tab === 'history'} onclick={() => (tab = 'history')}><History size={14} strokeWidth={1.75} />History</button>
    <button role="tab" aria-selected={tab === 'book'} class:on={tab === 'book'} onclick={() => (tab = 'book')}><BookMarked size={14} strokeWidth={1.75} />SQL book</button>
    <span class="spacer"></span>
    <button class="btn btn-icon" aria-label="Close panel" onclick={onClose}><X size={14} strokeWidth={1.75} /></button>
  </div>

  {#if tab === 'history'}
    <div class="searchrow">
      <Search size={13} strokeWidth={1.75} />
      <input class="bare" placeholder="Search history" bind:value={q} oninput={onSearch} aria-label="Search history" />
      {#if entries.length}<button class="link" onclick={clearHistory}>Clear</button>{/if}
    </div>
    <div class="list">
      {#if loadingH && !entries.length}<div class="note"><Spinner size={14} /></div>{/if}
      {#each entries as e (e.id)}
        <div class="item" class:err={!!e.error} role="button" tabindex="0" title="Click to insert, double-click to run"
          onclick={() => onInsert(e.query)} ondblclick={() => onRun(e.query)}
          onkeydown={(ev) => { if (ev.key === 'Enter') onInsert(e.query); }}>
          <div class="q mono">{oneLine(e.query)}</div>
          <div class="meta">
            {#if e.source === 'mcp'}<span class="badge ai"><Sparkles size={10} strokeWidth={2} />AI</span>{/if}
            <span>{ago(e.ranAt)}</span>
            <span class="num">{dur(e.durationMs)}</span>
            {#if e.error}<span class="bad" title={e.error}>failed</span>{:else if e.rowCount != null}<span class="num">{e.rowCount.toLocaleString()} rows</span>{/if}
            <span class="spacer"></span>
            <button class="rerun" aria-label="Run again" title="Run again" onclick={(ev) => { ev.stopPropagation(); onRun(e.query); }}><RotateCw size={12} strokeWidth={1.75} /></button>
          </div>
        </div>
      {:else}
        {#if !loadingH}<div class="note">{q ? 'No queries match that search.' : 'Queries you run on this connection show up here.'}</div>{/if}
      {/each}
    </div>
  {:else}
    <div class="searchrow">
      <Search size={13} strokeWidth={1.75} />
      <input class="bare" placeholder="Search saved queries" bind:value={bookQ} aria-label="Search saved queries" />
      <button class="link" onclick={() => (newFolder = '')} aria-label="New folder" title="New folder"><FolderPlus size={14} strokeWidth={1.75} /></button>
    </div>
    {#if saving}
      <form class="saveform" onsubmit={(e) => { e.preventDefault(); void saveCurrent(); }}>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="input" autofocus placeholder="Name this query" bind:value={saveName} aria-label="Query name" onkeydown={(e) => { if (e.key === 'Escape') saving = false; }} />
        {#if knownFolders.length}
          <select class="input" bind:value={saveFolder} aria-label="Folder">
            <option value="">No folder</option>
            {#each knownFolders as f}<option value={f}>{f}</option>{/each}
          </select>
        {/if}
        <div class="row">
          <button class="btn btn-primary" type="submit" disabled={!saveName.trim() || !currentText.trim()}><Save size={13} strokeWidth={1.75} />{savedId ? 'Update' : 'Save'}</button>
          <button class="btn btn-ghost" type="button" onclick={() => (saving = false)}>Cancel</button>
        </div>
      </form>
    {:else}
      <div class="saverow"><button class="btn" disabled={!currentText.trim()} onclick={() => { saving = true; saveName = suggestedName; }}><Save size={13} strokeWidth={1.75} />Save current query</button></div>
    {/if}
    {#if newFolder !== null}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input folderin" autofocus placeholder="Folder name" bind:value={newFolder} onkeydown={(e) => { if (e.key === 'Enter') commitFolder(); if (e.key === 'Escape') newFolder = null; }} onblur={commitFolder} aria-label="Folder name" />
    {/if}
    <div class="list">
      {#if loadingB && !saved.length}<div class="note"><Spinner size={14} /></div>{/if}
      {#each folders as f (f)}
        {@const items = inFolder(f)}
        {#if f !== '' || items.length || dragId}
          <div class="folder" class:drop={dropTarget === f && dragId}
            role="group" aria-label={f || 'No folder'}
            ondragover={(e) => { if (dragId) { e.preventDefault(); dropTarget = f; } }}
            ondragleave={() => { if (dropTarget === f) dropTarget = null; }}
            ondrop={(e) => { e.preventDefault(); if (dragId) void moveTo(dragId, f); }}>
            {#if f !== '' || (folders.length > 1)}
              <button class="fhead" onclick={() => (collapsed[f] = !collapsed[f])} aria-expanded={!collapsed[f]}>
                {#if collapsed[f]}<ChevronRight size={13} strokeWidth={1.75} />{:else}<ChevronDown size={13} strokeWidth={1.75} />{/if}
                {f || 'No folder'}<span class="faint num">{items.length}</span>
              </button>
            {/if}
            {#if !collapsed[f]}
              {#each items as s (s.id)}
                <div class="item" class:active={s.id === savedId} draggable="true" role="button" tabindex="0"
                  ondragstart={(e) => { dragId = s.id; e.dataTransfer?.setData('text/plain', s.id); }} ondragend={() => { dragId = null; dropTarget = null; }}
                  onclick={() => onOpenSaved(s)} ondblclick={() => onRun(s.query)}
                  onkeydown={(ev) => { if (ev.key === 'Enter') onOpenSaved(s); }} title="Click to open, double-click to run">
                  {#if renaming === s.id}
                    <!-- svelte-ignore a11y_autofocus -->
                    <input class="input" autofocus bind:value={renameText} onclick={(e) => e.stopPropagation()} onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Enter') void rename(s); if (e.key === 'Escape') renaming = null; }} onblur={() => rename(s)} aria-label="New name" />
                  {:else}
                    <div class="name">{s.name}</div>
                    <div class="q mono">{oneLine(s.query)}</div>
                    <div class="acts">
                      <button aria-label="Run" title="Run" onclick={(e) => { e.stopPropagation(); onRun(s.query); }}><Play size={12} strokeWidth={1.75} /></button>
                      <button aria-label="Rename" title="Rename" onclick={(e) => { e.stopPropagation(); renaming = s.id; renameText = s.name; }}><Pencil size={12} strokeWidth={1.75} /></button>
                      <button aria-label="Delete" title="Delete" onclick={(e) => { e.stopPropagation(); void remove(s); }}><Trash2 size={12} strokeWidth={1.75} /></button>
                    </div>
                  {/if}
                </div>
              {/each}
            {/if}
          </div>
        {/if}
      {/each}
      {#if !loadingB && !visible.length && !extraFolders.length}
        <div class="note">{bookQ ? 'No saved queries match.' : 'Save queries you want to keep. They stay across sessions.'}</div>
      {/if}
    </div>
  {/if}
</aside>

<style>
  .side { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-1); min-width: 0; }
  .tabs { display: flex; align-items: center; gap: 2px; padding: 4px 6px; border-bottom: 1px solid var(--line); }
  .tabs [role='tab'] { display: inline-flex; align-items: center; gap: 6px; height: 24px; padding: 0 8px; border: 0; background: none; color: var(--muted); border-radius: var(--r-sm); font-size: var(--fs-sm); cursor: pointer; }
  .tabs [role='tab']:hover { color: var(--text); }
  .tabs [role='tab'].on { background: var(--accent-soft); color: var(--accent); }
  .spacer { flex: 1; }
  .searchrow { display: flex; align-items: center; gap: 6px; padding: 6px 10px; color: var(--muted); border-bottom: 1px solid var(--line); }
  .bare { flex: 1; min-width: 0; background: none; border: 0; outline: none; color: var(--text); user-select: text; }
  .bare::placeholder { color: var(--faint); }
  .link { background: none; border: 0; color: var(--muted); font-size: var(--fs-sm); cursor: pointer; padding: 2px 4px; border-radius: var(--r-sm); display: inline-flex; }
  .link:hover { color: var(--text); background: var(--hover); }
  .list { flex: 1; overflow: auto; padding: 4px; }
  .note { padding: 16px 12px; color: var(--faint); font-size: var(--fs-sm); display: flex; justify-content: center; text-align: center; }
  .item { position: relative; padding: 6px 8px; border-radius: var(--r); cursor: pointer; display: flex; flex-direction: column; gap: 2px; }
  .item:hover { background: var(--hover); }
  .item.active { background: var(--accent-soft); }
  .q { color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-sm); }
  .name { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { display: flex; align-items: center; gap: 8px; font-size: var(--fs-micro); color: var(--muted); }
  .item.err .q { color: var(--danger); }
  .bad { color: var(--danger); }
  .badge.ai { background: var(--accent-soft); color: var(--accent); gap: 3px; }
  .rerun, .acts button { opacity: 0; border: 0; background: none; color: var(--muted); padding: 2px; border-radius: var(--r-sm); cursor: pointer; display: inline-flex; }
  .item:hover .rerun, .item:hover .acts button, .rerun:focus-visible, .acts button:focus-visible { opacity: 1; }
  .rerun:hover, .acts button:hover { color: var(--text); background: var(--line); }
  .acts { position: absolute; right: 6px; top: 4px; display: flex; gap: 2px; background: var(--hover); border-radius: var(--r-sm); }
  .fhead { display: flex; align-items: center; gap: 4px; width: 100%; height: 24px; border: 0; background: none; color: var(--text-2); font-size: var(--fs-sm); cursor: pointer; padding: 0 4px; border-radius: var(--r-sm); }
  .fhead:hover { background: var(--hover); }
  .fhead .faint { margin-left: auto; color: var(--faint); font-size: var(--fs-micro); }
  .folder { border-radius: var(--r); padding-bottom: 4px; }
  .folder.drop { background: var(--accent-soft); outline: 1px dashed var(--accent); }
  .saveform { display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; border-bottom: 1px solid var(--line); }
  .saveform .row { display: flex; gap: 6px; }
  .saverow { padding: 8px 10px; border-bottom: 1px solid var(--line); }
  .saverow .btn { width: 100%; }
  .folderin { margin: 6px 10px 0; width: calc(100% - 20px); }
</style>
