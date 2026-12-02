<script lang="ts">
  import { tick } from 'svelte';
  import { Search, CornerDownLeft, Table2, Eye, Braces, KeyRound, SquareTerminal, Plug, Command as CmdIcon } from 'lucide-svelte';
  import { api, type SavedQuery } from '../api';
  import { commands, formatShortcut } from '../state/commands.svelte';
  import { ws } from '../state/workspace.svelte';
  import { DbIcon, type IconComponent } from '../ui';
  import { fuzzy, segments } from './fuzzy';
  import { loadedObjects, shellUi } from './tree.svelte';
  import { focusConnection, openObject } from './actions';

  interface Item {
    id: string; section: string; label: string; detail?: string; icon?: IconComponent; kindIcon?: any; shortcut?: string;
    indices: number[]; score: number; run: () => void;
  }

  let q = $state('');
  let active = $state(0);
  let input = $state<HTMLInputElement>();
  let listEl = $state<HTMLDivElement>();
  let saved = $state<SavedQuery[]>([]);

  const scope = $derived(shellUi.paletteScope);

  $effect(() => {
    if (!ws.paletteOpen) return;
    q = '';
    active = 0;
    api.listSaved().then((s) => (saved = s)).catch(() => (saved = []));
    tick().then(() => input?.focus());
  });

  const OBJ_ICON: Record<string, IconComponent> = { table: Table2, view: Eye, materialized_view: Eye, collection: Braces, key: KeyRound };

  const items = $derived.by<Item[]>(() => {
    if (!ws.paletteOpen) return [];
    const query = q.trim();
    const out: Item[] = [];
    const add = (section: string, label: string, extra: Partial<Item> & { run: () => void; id: string }, haystack = label, bonus = 0) => {
      const hit = fuzzy(query, haystack);
      if (!hit) return;
      // Highlight only indices that fall inside the visible label.
      out.push({ section, label, indices: haystack === label ? hit.indices : (fuzzy(query, label)?.indices ?? []), score: hit.score + bonus, ...extra });
    };

    if (scope === 'all') {
      for (const c of commands) {
        if (c.when && !c.when()) continue;
        add('Commands', c.title, { id: 'cmd:' + c.id, detail: c.group, icon: CmdIcon, shortcut: c.shortcut, run: () => c.run() }, c.title + ' ' + (c.keywords ?? []).join(' ') + ' ' + c.group);
      }
      for (const c of ws.connections) {
        add('Connections', c.name, {
          id: 'conn:' + c.id, detail: ws.status[c.id] === 'connected' ? 'Connected' : c.host ?? c.file ?? '', icon: Plug,
          kindIcon: c.kind, run: () => void focusConnection(c.id),
        });
      }
    }
    const objs = loadedObjects();
    for (const { connectionId, node } of objs) {
      const conn = ws.connection(connectionId);
      const crumbs = [conn?.name, ...node.path.slice(0, -1)].filter(Boolean).join(' › ');
      add('Go to', node.name, {
        id: `obj:${connectionId}:${node.path.join('/')}`, detail: crumbs, icon: OBJ_ICON[node.kind], kindIcon: conn?.kind,
        run: () => void openObject(connectionId, node, true),
      }, node.name, 2);
    }
    if (scope === 'all') {
      for (const s of saved) {
        add('Saved queries', s.name, {
          id: 'sq:' + s.id, detail: s.folder ?? s.query.replace(/\s+/g, ' ').slice(0, 60), icon: SquareTerminal,
          run: () => {
            const cid = s.connectionId ?? ws.activeConnectionId ?? ws.connections[0]?.id;
            ws.openTab({ kind: 'query', title: s.name, connectionId: cid ?? undefined, state: { text: s.query, savedId: s.id } });
          },
        });
      }
    }
    const order = ['Commands', 'Connections', 'Go to', 'Saved queries'];
    const cap = query ? 8 : scope === 'objects' ? 60 : 6;
    const grouped = order.flatMap((sec) => {
      const arr = out.filter((o) => o.section === sec);
      if (query) arr.sort((a, b) => b.score - a.score);
      return arr.slice(0, cap);
    });
    // With a query, the section holding the best match comes first.
    if (query) {
      const best = new Map<string, number>();
      for (const o of grouped) best.set(o.section, Math.max(best.get(o.section) ?? -1e9, o.score));
      grouped.sort((a, b) => (best.get(b.section)! - best.get(a.section)!) || order.indexOf(a.section) - order.indexOf(b.section));
    }
    return grouped;
  });

  $effect(() => { items; active = 0; });

  function close() { ws.paletteOpen = false; shellUi.paletteScope = 'all'; }
  function run(it: Item | undefined) {
    if (!it) return;
    close();
    // Let the palette unmount (and return focus) before the action opens its own UI.
    setTimeout(() => it.run(), 0);
  }
  function scrollActive() {
    tick().then(() => listEl?.querySelector<HTMLElement>(`[data-idx="${active}"]`)?.scrollIntoView({ block: 'nearest' }));
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); active = (active + 1) % Math.max(items.length, 1); scrollActive(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); active = (active - 1 + items.length) % Math.max(items.length, 1); scrollActive(); }
    else if (e.key === 'Enter') { e.preventDefault(); run(items[active]); }
    else if (e.key === 'Tab') { e.preventDefault(); }
  }
</script>

{#if ws.paletteOpen}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => { if (e.target === e.currentTarget) close(); }} {onkeydown}>
    <div class="pal popover" role="dialog" aria-modal="true" aria-label="Command palette">
      <div class="inp">
        <Search size={15} strokeWidth={1.75} />
        <input
          bind:this={input} bind:value={q} role="combobox" aria-expanded="true" aria-controls="pal-list" aria-activedescendant="pal-{active}"
          placeholder={scope === 'objects' ? 'Go to a table, collection or key' : 'Search commands, tables, connections and saved queries'}
          spellcheck="false" autocomplete="off"
        />
        <kbd>Esc</kbd>
      </div>
      <div class="list" id="pal-list" role="listbox" bind:this={listEl}>
        {#each items as it, i (it.id)}
          {#if i === 0 || items[i - 1].section !== it.section}<div class="sec" role="presentation">{it.section}</div>{/if}
          <div
            id="pal-{i}" data-idx={i} class="item" class:on={i === active} role="option" aria-selected={i === active}
            onpointermove={() => { if (active !== i) active = i; }} onclick={() => run(it)} onkeydown={() => {}} tabindex="-1"
          >
            <span class="ico">
              {#if it.kindIcon}<DbIcon kind={it.kindIcon} />{:else if it.icon}<it.icon size={14} strokeWidth={1.75} />{/if}
            </span>
            <span class="label">{#each segments(it.label, it.indices) as [s, m]}{#if m}<mark>{s}</mark>{:else}{s}{/if}{/each}</span>
            {#if it.detail}<span class="detail">{it.detail}</span>{/if}
            {#if it.shortcut}<span class="sc">{#each formatShortcut(it.shortcut) as k}<kbd>{k}</kbd>{/each}</span>{/if}
          </div>
        {:else}
          <div class="none">
            <strong>No results for "{q}"</strong>
            <span>{scope === 'objects' ? 'Only tables, collections and keys you have expanded in the sidebar are searchable.' : 'Try a table name, or a command like "new query".'}</span>
          </div>
        {/each}
      </div>
      <div class="foot">
        <span><kbd>↑</kbd><kbd>↓</kbd> navigate</span>
        <span><CornerDownLeft size={11} strokeWidth={2} /> run</span>
        {#if scope === 'objects'}<span class="r">Searching loaded objects</span>{:else}<span class="r"><kbd>{formatShortcut('Mod+P').join('')}</kbd> go to table</span>{/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 600; background: var(--scrim); display: flex; justify-content: center; align-items: flex-start; padding: min(14vh, 120px) 16px 16px; animation: fade var(--dur-fast) var(--ease); }
  .pal { width: min(620px, 100%); max-height: min(520px, 100%); display: flex; flex-direction: column; overflow: hidden; animation: rise var(--dur) var(--ease); }
  .inp { display: flex; align-items: center; gap: 10px; padding: 0 12px; height: 44px; border-bottom: 1px solid var(--line); color: var(--muted); flex: none; }
  input { flex: 1; min-width: 0; height: 100%; border: 0; outline: none; background: transparent; color: var(--text); font-size: 14px; user-select: text; }
  input::placeholder { color: var(--faint); }
  .list { overflow: auto; padding: 4px; min-height: 0; flex: 1; }
  .sec { padding: 8px 8px 4px; font-size: var(--fs-micro); color: var(--muted); font-weight: 500; letter-spacing: 0.02em; }
  .item { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 8px; border-radius: var(--r); cursor: pointer; }
  .item.on { background: var(--hover); box-shadow: inset 2px 0 0 var(--accent); }
  .ico { width: 16px; display: inline-flex; justify-content: center; color: var(--muted); flex: none; }
  .label { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; flex: none; max-width: 70%; }
  .detail { flex: 1; min-width: 0; color: var(--faint); font-size: var(--fs-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sc { display: inline-flex; gap: 2px; margin-left: auto; flex: none; }
  mark { background: transparent; color: var(--accent); font-weight: 600; }
  .none { display: flex; flex-direction: column; gap: 4px; padding: 28px 16px; text-align: center; color: var(--muted); }
  .none strong { color: var(--text); font-weight: 500; }
  .foot { display: flex; gap: 14px; align-items: center; padding: 6px 12px; border-top: 1px solid var(--line); color: var(--muted); font-size: var(--fs-micro); flex: none; }
  .foot span { display: inline-flex; align-items: center; gap: 4px; }
  .foot .r { margin-left: auto; }
  @keyframes fade { from { opacity: 0; } }
  @keyframes rise { from { opacity: 0; transform: translateY(6px) scale(0.99); } }
</style>
