<script lang="ts">
  import {
    ChevronRight, Search, Plus, Settings, PanelLeftClose, Table2, Eye, Braces, KeyRound, Folder, Database,
    Layers, ListTree, Sigma, MoreHorizontal, SquareTerminal, Workflow, RefreshCw, Pencil, Copy, Unplug, Trash2,
    Bot, X, FileText, Columns3, Network, Clipboard,
  } from 'lucide-svelte';
  import { PARADIGM, KIND_LABEL, type ConnectionConfig, type SchemaNode } from '../api';
  import { ws } from '../state/workspace.svelte';
  import { DbIcon, EnvBadge, IconButton, Menu, Spinner, EmptyState, tooltip, type MenuItem, type IconComponent } from '../ui';
  import { fuzzy, segments } from './fuzzy';
  import { mcp } from './mcp.svelte';
  import { collapse, expand, loadChildren, nodeKey, refresh, shellUi, tree } from './tree.svelte';
  import {
    copyText, duplicateConnection, defaultSchemaPath, newQuery, openEr, openMcp, openObject, openSettings,
    openStructure, qualifiedName, reconnect, removeConnection, selectFor, tabKindFor, toggleConnection,
  } from './actions';

  const ROW = 26;

  type Row =
    | { t: 'folder'; key: string; name: string; count: number; closed: boolean }
    | { t: 'conn'; key: string; c: ConnectionConfig; open: boolean }
    | { t: 'node'; key: string; cid: string; node: SchemaNode; depth: number; open: boolean; expandable: boolean }
    | { t: 'skeleton'; key: string; depth: number; w: number }
    | { t: 'msg'; key: string; depth: number; text: string; error?: boolean; retry?: () => void };

  let filter = $state('');
  let filterEl = $state<HTMLInputElement>();
  let list = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewH = $state(600);
  let focusKey = $state<string | null>(null);
  let closedFolders = $state<Record<string, boolean>>({});
  let menu = $state<{ x: number; y: number; items: MenuItem[]; anchor?: HTMLElement | null } | null>(null);

  const q = $derived(filter.trim());

  const NODE_ICON: Partial<Record<SchemaNode['kind'], IconComponent>> = {
    database: Database, schema: Layers, table: Table2, view: Eye, materialized_view: Eye, collection: Braces,
    keyspace: Database, key: KeyRound, keygroup: Folder, folder: Folder, index: ListTree, column: Columns3, function: Sigma,
  };

  function walk(cid: string, path: string[], depth: number, out: Row[]): boolean {
    const k = nodeKey(cid, path);
    const nodes = tree.children[k];
    if (!nodes) {
      if (q) return false;
      if (tree.errors[k]) out.push({ t: 'msg', key: 'e' + k, depth, text: tree.errors[k], error: true, retry: () => loadChildren(cid, path, true) });
      else if (tree.loading[k] || path.length === 0) for (let i = 0; i < 3; i++) out.push({ t: 'skeleton', key: `s${i}${k}`, depth, w: 50 + ((i * 23) % 35) });
      return false;
    }
    let any = false;
    for (const n of nodes) {
      const nk = nodeKey(cid, n.path);
      const open = !!tree.expanded[nk];
      const sub: Row[] = [];
      const childMatch = n.hasChildren && (open || q) ? walk(cid, n.path, depth + 1, sub) : false;
      if (!q || fuzzy(q, n.name) || childMatch) {
        const shown = open || (!!q && childMatch);
        out.push({ t: 'node', key: nk, cid, node: n, depth, open: shown, expandable: n.hasChildren });
        if (shown) out.push(...sub);
        any = true;
      }
    }
    if (!q && !nodes.length) out.push({ t: 'msg', key: 'm' + k, depth, text: 'Nothing here yet' });
    return any;
  }

  const rows = $derived.by(() => {
    const out: Row[] = [];
    const groups = new Map<string, ConnectionConfig[]>();
    for (const c of ws.connections) {
      const f = c.folder?.trim() ?? '';
      groups.set(f, [...(groups.get(f) ?? []), c]);
    }
    const names = [...groups.keys()].sort((a, b) => (a === '' ? -1 : b === '' ? 1 : a.localeCompare(b)));
    const grouped = names.some((n) => n !== '');
    for (const f of names) {
      const conns: Row[] = [];
      for (const c of groups.get(f)!) {
        const ck = nodeKey(c.id, []);
        const open = !!tree.expanded[ck];
        const sub: Row[] = [];
        const childMatch = open || q ? walk(c.id, [], 1, sub) : false;
        if (!q || fuzzy(q, c.name) || childMatch) {
          const shown = (open && (ws.status[c.id] === 'connected' || ws.status[c.id] === 'connecting')) || (!!q && childMatch);
          conns.push({ t: 'conn', key: 'c' + c.id, c, open: shown });
          if (shown) conns.push(...sub);
        }
      }
      if (!conns.length) continue;
      if (grouped && f !== '') {
        const closed = !q && !!closedFolders[f];
        out.push({ t: 'folder', key: 'f' + f, name: f, count: groups.get(f)!.length, closed });
        if (!closed) out.push(...conns);
      } else out.push(...conns);
    }
    return out;
  });

  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 8));
  const end = $derived(Math.min(rows.length, Math.ceil((scrollTop + viewH) / ROW) + 8));
  const visible = $derived(rows.slice(start, end));
  const focusIdx = $derived(rows.findIndex((r) => r.key === focusKey));

  $effect(() => {
    // Keep keyboard focus valid as rows change.
    if (focusKey && focusIdx < 0) focusKey = rows[0]?.key ?? null;
    if (!focusKey && rows.length) focusKey = rows[0].key;
  });
  $effect(() => { if (shellUi.filterFocus) { filterEl?.focus(); filterEl?.select(); } });

  // Load the root of connections that were expanded but not yet loaded (e.g. via palette).
  $effect(() => {
    for (const c of ws.connections) {
      if (tree.expanded[nodeKey(c.id, [])] && ws.status[c.id] === 'connected') void loadChildren(c.id, []);
    }
  });

  function reveal(i: number) {
    if (!list || i < 0) return;
    const top = i * ROW;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + ROW > list.scrollTop + list.clientHeight) list.scrollTop = top + ROW - list.clientHeight;
  }

  function status(id: string) { return ws.status[id] ?? 'idle'; }

  // ----- actions -----
  function activate(r: Row, how: 'click' | 'dbl' | 'enter') {
    focusKey = r.key;
    if (r.t === 'folder') { closedFolders[r.name] = !closedFolders[r.name]; return; }
    if (r.t === 'conn') {
      if (how === 'click' || how === 'enter') void toggleConnection(r.c.id);
      return;
    }
    if (r.t !== 'node') return;
    ws.activeConnectionId = r.cid;
    const opens = tabKindFor(r.cid, r.node) !== null;
    if (opens) void openObject(r.cid, r.node, how !== 'click');
    else if (r.expandable && how !== 'dbl') toggleNode(r);
  }

  async function toggleNode(r: Extract<Row, { t: 'node' }>) {
    if (r.open) collapse(r.cid, r.node.path);
    else await expand(r.cid, r.node.path);
  }

  function onkeydown(e: KeyboardEvent) {
    const i = focusIdx;
    const r = rows[i];
    const go = (n: number) => {
      const t = Math.max(0, Math.min(rows.length - 1, n));
      focusKey = rows[t]?.key ?? null;
      reveal(t);
    };
    switch (e.key) {
      case 'ArrowDown': e.preventDefault(); go(i + 1); break;
      case 'ArrowUp': e.preventDefault(); go(i - 1); break;
      case 'Home': e.preventDefault(); go(0); break;
      case 'End': e.preventDefault(); go(rows.length - 1); break;
      case 'PageDown': e.preventDefault(); go(i + Math.floor(viewH / ROW)); break;
      case 'PageUp': e.preventDefault(); go(i - Math.floor(viewH / ROW)); break;
      case 'Enter': if (r) { e.preventDefault(); activate(r, 'enter'); } break;
      case 'ArrowRight':
        if (!r) break;
        e.preventDefault();
        if (r.t === 'conn' && !r.open) void toggleConnection(r.c.id);
        else if (r.t === 'node' && r.expandable && !r.open) void toggleNode(r);
        else if (r.t === 'folder' && r.closed) closedFolders[r.name] = false;
        else go(i + 1);
        break;
      case 'ArrowLeft':
        if (!r) break;
        e.preventDefault();
        if (r.t === 'conn' && r.open) void toggleConnection(r.c.id);
        else if (r.t === 'node' && r.open) void toggleNode(r);
        else if (r.t === 'folder' && !r.closed) closedFolders[r.name] = true;
        else if (r.t === 'node') {
          const parentKey = r.node.path.length > 1 ? nodeKey(r.cid, r.node.path.slice(0, -1)) : 'c' + r.cid;
          const pi = rows.findIndex((x) => x.key === parentKey);
          if (pi >= 0) go(pi);
        } else if (r.t === 'conn' && r.c.folder) {
          const pi = rows.findIndex((x) => x.t === 'folder' && x.name === r.c.folder);
          if (pi >= 0) go(pi);
        }
        break;
      case 'F10': case 'ContextMenu':
        if (r && (e.key === 'ContextMenu' || e.shiftKey)) {
          e.preventDefault();
          const el = list?.querySelector<HTMLElement>(`[data-key="${CSS.escape(r.key)}"]`);
          if (el) { const b = el.getBoundingClientRect(); openMenu(r, b.left + 24, b.bottom); }
        }
        break;
      case 'Escape': if (filter) { filter = ''; e.preventDefault(); } break;
    }
  }

  // ----- context menus -----
  const isSql = (cid: string) => { const k = ws.connection(cid)?.kind; return !!k && PARADIGM[k] === 'sql'; };

  function connItems(c: ConnectionConfig): MenuItem[] {
    const connected = status(c.id) === 'connected';
    const sql = PARADIGM[c.kind] === 'sql';
    return [
      ...(sql ? [{ label: 'New query', icon: SquareTerminal, shortcut: 'Mod+T', run: () => newQuery(c.id) }] : []),
      ...(sql ? [{ label: 'ER diagram', icon: Workflow, run: async () => { await toggleIfClosed(c.id); openEr(c.id, defaultSchemaPath(c.id), c.name); } }] : []),
      ...(sql ? [{ separator: true }] : []),
      { label: 'Refresh', icon: RefreshCw, disabled: !connected, run: () => refresh(c.id) },
      { label: 'Reconnect', icon: Unplug, run: () => reconnect(c.id) },
      { label: 'Edit connection', icon: Pencil, run: () => { ws.connectionDialog = { open: true, editing: c }; } },
      { label: 'Duplicate', icon: Copy, run: () => duplicateConnection(c) },
      { separator: true },
      { label: 'Disconnect', icon: Unplug, disabled: !connected, run: () => ws.disconnect(c.id) },
      { label: 'Delete connection', icon: Trash2, danger: true, run: () => removeConnection(c) },
    ];
  }

  async function toggleIfClosed(id: string) {
    if (!tree.expanded[nodeKey(id, [])] || status(id) !== 'connected') await toggleConnection(id);
  }

  function nodeItems(r: Extract<Row, { t: 'node' }>): MenuItem[] {
    const { cid, node } = r;
    const conn = ws.connection(cid)!;
    const sql = isSql(cid);
    const openable = tabKindFor(cid, node) !== null;
    const items: MenuItem[] = [];
    if (openable) {
      items.push({ label: node.kind === 'key' ? 'Open key' : 'Open data', icon: Table2, shortcut: 'Enter', run: () => openObject(cid, node, true) });
      if (sql) items.push({ label: 'View structure', icon: ListTree, run: () => openStructure(cid, node) });
      if (sql) items.push({ label: 'New query with SELECT', icon: SquareTerminal, run: () => newQuery(cid, selectFor(cid, node.path)) });
      items.push({ separator: true });
      items.push({ label: 'Copy name', icon: Clipboard, run: () => copyText(sql ? qualifiedName(conn.kind, node.path) : node.name, 'Name copied') });
      if (sql) items.push({ label: 'Copy SELECT', icon: Copy, run: () => copyText(selectFor(cid, node.path, 100), 'SELECT copied') });
      if (sql && node.path.length > 1) {
        items.push({ separator: true });
        items.push({ label: 'ER diagram for schema', icon: Workflow, run: () => openEr(cid, node.path.slice(0, -1)) });
      }
    } else {
      if (sql && (node.kind === 'schema' || node.kind === 'database')) items.push({ label: 'ER diagram', icon: Workflow, run: () => openEr(cid, node.path) });
      if (node.hasChildren) items.push({ label: 'Refresh', icon: RefreshCw, run: () => refresh(cid, node.path) });
    }
    return items;
  }

  function openMenu(r: Row, x: number, y: number, anchor?: HTMLElement | null) {
    let items: MenuItem[] = [];
    if (r.t === 'conn') items = connItems(r.c);
    else if (r.t === 'node') items = nodeItems(r);
    if (items.length) menu = { x, y, items, anchor };
  }

  function ctx(e: MouseEvent, r: Row) {
    e.preventDefault();
    focusKey = r.key;
    openMenu(r, e.clientX, e.clientY);
  }

  const aiOn = $derived(ws.connections.some((c) => c.aiAccess !== 'off'));
</script>

<aside class="sb" aria-label="Connections and objects">
  <header>
    <div class="brand"><span class="mark"></span><span class="word">kaleidb</span></div>
    <IconButton icon={PanelLeftClose} label="Hide sidebar" shortcut="Mod+B" onclick={() => (ws.sidebarCollapsed = true)} />
  </header>

  <div class="search">
    <Search size={13} strokeWidth={1.75} />
    <input
      bind:this={filterEl} bind:value={filter} class="field" placeholder="Filter connections and tables" aria-label="Filter connections and tables"
      spellcheck="false" autocomplete="off"
      onkeydown={(e) => { if (e.key === 'Escape') { filter = ''; (e.currentTarget as HTMLElement).blur(); } else if (e.key === 'ArrowDown' || e.key === 'Enter') { e.preventDefault(); list?.focus(); } }}
    />
    {#if filter}<button class="clear" aria-label="Clear filter" onclick={() => { filter = ''; filterEl?.focus(); }}><X size={12} strokeWidth={2} /></button>{/if}
  </div>

  <button class="new" onclick={() => (ws.connectionDialog = { open: true, editing: null })}>
    <Plus size={14} strokeWidth={1.75} /> New connection
  </button>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    bind:this={list} class="list" role="tree" tabindex="0" aria-label="Connections" aria-activedescendant={focusKey ? 'sb-' + focusIdx : undefined}
    bind:clientHeight={viewH} onscroll={() => (scrollTop = list?.scrollTop ?? 0)} {onkeydown}
  >
    {#if !ws.connections.length}
      <EmptyState compact title="No connections yet" text="Add a database to browse its tables, run queries and inspect data.">
        {#snippet action()}<button class="btn btn-primary" onclick={() => (ws.connectionDialog = { open: true, editing: null })}>Add a connection</button>{/snippet}
      </EmptyState>
    {:else if !rows.length}
      <EmptyState compact title="No matches" text={`Nothing loaded matches "${q}". Expand a connection to search its tables.`} />
    {:else}
      <div style:padding-top="{start * ROW}px" style:padding-bottom="{(rows.length - end) * ROW}px">
        {#each visible as r, vi (r.key)}
          {@const i = start + vi}
          {#if r.t === 'folder'}
            <div id="sb-{i}" data-key={r.key} class="row folder" class:focus={focusKey === r.key} role="treeitem" aria-selected="false" aria-expanded={!r.closed}
              tabindex="-1" onclick={() => activate(r, 'click')} onkeydown={() => {}}>
              <span class="chev" class:open={!r.closed}><ChevronRight size={12} strokeWidth={2} /></span>
              <span class="name">{r.name}</span><span class="detail">{r.count}</span>
            </div>
          {:else if r.t === 'conn'}
            {@const st = status(r.c.id)}
            {@const nameSegs = segments(r.c.name, q ? (fuzzy(q, r.c.name)?.indices ?? []) : [])}
            <div
              id="sb-{i}" data-key={r.key} class="row conn" class:focus={focusKey === r.key} class:active={ws.activeConnectionId === r.c.id}
              style:padding-left={r.c.folder ? '20px' : '6px'}
              role="treeitem" aria-selected={ws.activeConnectionId === r.c.id} aria-expanded={r.open} tabindex="-1"
              onclick={() => activate(r, 'click')} oncontextmenu={(e) => ctx(e, r)} onkeydown={() => {}}
            >
              <span class="chev" class:open={r.open}><ChevronRight size={12} strokeWidth={2} /></span>
              <DbIcon kind={r.c.kind} color={r.c.color} />
              <span class="name" use:tooltip={`${KIND_LABEL[r.c.kind]}${r.c.host ? ' · ' + r.c.host : ''}`}>
                {#each nameSegs as [s, m]}{#if m}<mark>{s}</mark>{:else}{s}{/if}{/each}
              </span>
              <EnvBadge env={r.c.env} riskyOnly />
              <button class="more" aria-label="Connection actions for {r.c.name}" onclick={(e) => { e.stopPropagation(); openMenu(r, 0, 0, e.currentTarget as HTMLElement); }}>
                <MoreHorizontal size={13} strokeWidth={1.75} />
              </button>
              <span class="status" aria-label={st}>
                {#if st === 'connecting'}<Spinner size={11} label="Connecting" />
                {:else if st === 'connected'}<span class="dot ok"></span>
                {:else if st === 'error'}<span class="dot err" use:tooltip={ws.statusInfo[r.c.id]?.error ?? 'Connection failed'}></span>
                {:else}<span class="dot idle"></span>{/if}
              </span>
            </div>
          {:else if r.t === 'node'}
            {@const Ico = NODE_ICON[r.node.kind] ?? Table2}
            {@const hit = q ? fuzzy(q, r.node.name) : null}
            <div
              id="sb-{i}" data-key={r.key} class="row node" class:focus={focusKey === r.key}
              class:open-tab={ws.activeTab?.connectionId === r.cid && JSON.stringify(ws.activeTab?.path) === JSON.stringify(r.node.path) && ws.activeTab?.kind !== 'er'}
              style:padding-left="{6 + r.depth * 14}px"
              role="treeitem" aria-selected="false" aria-expanded={r.expandable ? r.open : undefined} tabindex="-1"
              onclick={() => activate(r, 'click')} ondblclick={() => activate(r, 'dbl')} oncontextmenu={(e) => ctx(e, r)} onkeydown={() => {}}
            >
              {#if r.expandable}
                <button class="chev btnlike" class:open={r.open} aria-label={r.open ? 'Collapse' : 'Expand'} tabindex="-1"
                  onclick={(e) => { e.stopPropagation(); toggleNode(r); }}><ChevronRight size={12} strokeWidth={2} /></button>
              {:else}<span class="chev"></span>{/if}
              <span class="kind"><Ico size={14} strokeWidth={1.75} /></span>
              <span class="name">
                {#each segments(r.node.name, hit?.indices ?? []) as [s, m]}{#if m}<mark>{s}</mark>{:else}{s}{/if}{/each}
              </span>
              {#if r.node.detail || r.node.subtype}<span class="detail num">{r.node.detail ?? r.node.subtype}</span>{/if}
            </div>
          {:else if r.t === 'skeleton'}
            <div class="row skel" style:padding-left="{6 + r.depth * 14 + 18}px"><span class="skeleton" style:width="{r.w}%" style:height="10px"></span></div>
          {:else}
            <div class="row msg" class:err={r.error} style:padding-left="{6 + r.depth * 14 + 18}px">
              <span class="name">{r.text}</span>
              {#if r.retry}<button class="link" onclick={r.retry}>Retry</button>{/if}
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  </div>

  <footer>
    <button class="chip-btn" onclick={openMcp} use:tooltip={{ text: 'MCP and AI access', shortcut: 'Mod+Shift+M' }} aria-label="MCP and AI access. {mcp.approvals.length} pending approvals">
      <Bot size={14} strokeWidth={1.75} />
      <span>MCP</span>
      {#if mcp.approvals.length}<span class="badge badge-staging">{mcp.approvals.length} pending</span>
      {:else}<span class="faint">{aiOn ? 'on' : 'off'}</span>{/if}
    </button>
    <IconButton icon={Settings} label="Settings" shortcut="Mod+," onclick={openSettings} />
  </footer>
</aside>

{#if menu}
  <Menu items={menu.items} x={menu.x} y={menu.y} anchor={menu.anchor} align="end" onclose={() => (menu = null)} />
{/if}

<style>
  .sb { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-1); width: 100%; }
  header { display: flex; align-items: center; justify-content: space-between; height: 40px; padding: 0 6px 0 14px; flex: none; }
  .brand { display: flex; align-items: center; gap: 8px; }
  .mark { width: 8px; height: 8px; border-radius: 2px; background: var(--accent); transform: rotate(45deg); }
  .word { font-weight: 600; letter-spacing: -0.01em; font-size: 14px; }

  .search { position: relative; display: flex; align-items: center; margin: 0 8px; color: var(--faint); }
  .search > :global(svg) { position: absolute; left: 9px; pointer-events: none; }
  .field {
    width: 100%; height: 28px; padding: 0 26px 0 28px; border-radius: var(--r); border: 1px solid var(--line); background: var(--bg);
    color: var(--text); outline: none; user-select: text; transition: border-color var(--dur-fast) var(--ease), box-shadow var(--dur-fast) var(--ease);
  }
  .field::placeholder { color: var(--faint); }
  .field:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .clear { position: absolute; right: 4px; width: 20px; height: 20px; border: 0; background: transparent; color: var(--muted); border-radius: var(--r-sm); display: grid; place-items: center; cursor: pointer; }
  .clear:hover { color: var(--text); background: var(--hover); }

  .new {
    display: flex; align-items: center; gap: 6px; margin: 6px 8px 4px; height: 28px; padding: 0 8px; border: 0; border-radius: var(--r);
    background: transparent; color: var(--text-2); cursor: pointer; text-align: left;
    transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease);
  }
  .new:hover { background: var(--hover); color: var(--text); }
  .new:active { transform: scale(0.98); }

  .list { flex: 1; min-height: 0; overflow: auto; outline: none; padding: 2px 4px 8px; position: relative; }
  .list:focus-visible { outline: none; }
  .row {
    display: flex; align-items: center; gap: 6px; height: 26px; padding-right: 6px; border-radius: var(--r-sm); cursor: default; position: relative;
    transition: background var(--dur-fast) var(--ease);
  }
  .row:hover { background: var(--hover); }
  .row.active { color: var(--text); }
  .row.open-tab { background: var(--accent-soft); }
  .list:focus-visible .row.focus { outline: 2px solid var(--accent); outline-offset: -2px; }
  .row.folder { color: var(--muted); font-size: var(--fs-micro); text-transform: none; letter-spacing: 0.02em; font-weight: 500; margin-top: 6px; }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .conn .name { font-weight: 500; }
  .detail { flex: none; color: var(--faint); font-size: var(--fs-sm); max-width: 45%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kind { display: inline-flex; color: var(--muted); flex: none; }
  .chev { width: 14px; height: 14px; display: inline-grid; place-items: center; color: var(--faint); flex: none; transition: transform var(--dur-fast) var(--ease); }
  .chev.open { transform: rotate(90deg); }
  .btnlike { border: 0; background: transparent; padding: 0; cursor: pointer; border-radius: var(--r-sm); }
  .btnlike:hover { color: var(--text); background: var(--line); }
  mark { background: transparent; color: var(--accent); font-weight: 600; }
  .status { width: 14px; display: inline-grid; place-items: center; flex: none; }
  .dot.ok { background: var(--accent); }
  .dot.err { background: var(--danger); }
  .dot.idle { background: transparent; box-shadow: inset 0 0 0 1.5px var(--faint); }
  .more {
    display: none; width: 20px; height: 20px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--muted); cursor: pointer; place-items: center; flex: none;
  }
  .row:hover .more, .more:focus-visible { display: grid; }
  .more:hover { background: var(--line); color: var(--text); }
  .skel { height: 24px; }
  .msg { color: var(--muted); font-size: var(--fs-sm); height: 24px; }
  .msg.err { color: var(--danger); }
  .link { border: 0; background: transparent; color: var(--accent); cursor: pointer; padding: 0 4px; font-size: var(--fs-sm); }
  .link:hover { text-decoration: underline; }

  footer { flex: none; display: flex; align-items: center; justify-content: space-between; padding: 6px 8px; border-top: 1px solid var(--line); }
  .chip-btn {
    display: inline-flex; align-items: center; gap: 6px; height: 26px; padding: 0 8px; border: 0; border-radius: var(--r); background: transparent;
    color: var(--text-2); cursor: pointer; font-size: var(--fs-sm); transition: background var(--dur-fast) var(--ease);
  }
  .chip-btn:hover { background: var(--hover); color: var(--text); }
  .faint { color: var(--faint); }
</style>
