<script lang="ts">
  import { tick } from 'svelte';
  import {
    X, Plus, Table2, SquareTerminal, Workflow, KeyRound, Braces, Waypoints, LayoutDashboard, Settings, Bot, Sparkles, ListTree,
  } from 'lucide-svelte';
  import { ws, type Tab, type TabKind } from '../state/workspace.svelte';
  import { IconButton, Menu, tooltip, type MenuItem, type IconComponent } from '../ui';
  import { newQuery } from './actions';

  const ICON: Record<TabKind, IconComponent> = {
    welcome: Sparkles, table: Table2, query: SquareTerminal, er: Workflow, key: KeyRound, collection: Braces, vector: Waypoints,
    workbook: LayoutDashboard, settings: Settings, mcp: Bot, structure: ListTree,
  };

  let scroller = $state<HTMLDivElement>();
  let dragId = $state<string | null>(null);
  let overId = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  function colorOf(t: Tab): string {
    const c = ws.connection(t.connectionId);
    return c ? (c.color ?? `var(--db-${c.kind})`) : 'transparent';
  }

  function select(t: Tab) {
    ws.activeTabId = t.id;
    if (t.connectionId) ws.activeConnectionId = t.connectionId;
  }

  function aux(e: MouseEvent, t: Tab) {
    if (e.button === 1) { e.preventDefault(); ws.closeTab(t.id); }
  }

  function ctx(e: MouseEvent, t: Tab) {
    e.preventDefault();
    const i = ws.tabs.findIndex((x) => x.id === t.id);
    menu = {
      x: e.clientX, y: e.clientY,
      items: [
        { label: 'Close', shortcut: 'Mod+W', run: () => void ws.closeTab(t.id) },
        { label: 'Close others', disabled: ws.tabs.length < 2, run: () => closeWhere((x) => x.id !== t.id) },
        { label: 'Close to the right', disabled: i >= ws.tabs.length - 1, run: () => closeWhere((x) => ws.tabs.indexOf(x) > i) },
        ...(t.preview ? [{ separator: true }, { label: 'Keep open', run: () => { t.preview = false; } }] : []),
      ],
    };
  }
  function closeWhere(pred: (t: Tab) => boolean) {
    const keep = ws.tabs.filter((t) => !pred(t));
    ws.tabs = keep;
    if (!keep.find((t) => t.id === ws.activeTabId)) ws.activeTabId = keep.at(-1)?.id ?? null;
  }

  function onDrop(targetId: string) {
    if (!dragId || dragId === targetId) return;
    const from = ws.tabs.findIndex((t) => t.id === dragId);
    const to = ws.tabs.findIndex((t) => t.id === targetId);
    if (from < 0 || to < 0) return;
    const [moved] = ws.tabs.splice(from, 1);
    ws.tabs.splice(to, 0, moved);
  }

  function wheel(e: WheelEvent) {
    if (scroller && Math.abs(e.deltaY) > Math.abs(e.deltaX)) { scroller.scrollLeft += e.deltaY; e.preventDefault(); }
  }

  $effect(() => {
    const id = ws.activeTabId;
    tick().then(() => scroller?.querySelector<HTMLElement>(`[data-tab="${id}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' }));
  });

  function onkey(e: KeyboardEvent, t: Tab) {
    const i = ws.tabs.findIndex((x) => x.id === t.id);
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      const n = ws.tabs[(i + (e.key === 'ArrowRight' ? 1 : -1) + ws.tabs.length) % ws.tabs.length];
      select(n);
      tick().then(() => scroller?.querySelector<HTMLElement>(`[data-tab="${n.id}"]`)?.focus());
    } else if (e.key === 'Delete') { ws.closeTab(t.id); }
  }
</script>

<div class="bar">
  <div class="scroll" bind:this={scroller} role="tablist" aria-label="Open tabs" onwheel={wheel}>
    {#each ws.tabs as t (t.id)}
      {@const Ico = ICON[t.kind]}
      {@const active = t.id === ws.activeTabId}
      <div
        class="tab" class:active class:preview={t.preview} class:over={overId === t.id && dragId !== t.id}
        data-tab={t.id} role="tab" aria-selected={active} tabindex={active ? 0 : -1} draggable="true"
        style:--cc={colorOf(t)}
        onclick={() => select(t)} onauxclick={(e) => aux(e, t)} oncontextmenu={(e) => ctx(e, t)}
        ondblclick={() => { if (t.preview) t.preview = false; }} onkeydown={(e) => onkey(e, t)}
        ondragstart={(e) => { dragId = t.id; e.dataTransfer!.effectAllowed = 'move'; e.dataTransfer!.setData('text/plain', t.id); }}
        ondragover={(e) => { if (dragId) { e.preventDefault(); overId = t.id; } }}
        ondrop={(e) => { e.preventDefault(); onDrop(t.id); dragId = overId = null; }}
        ondragend={() => (dragId = overId = null)}
      >
        <span class="ico"><Ico size={14} strokeWidth={1.75} /></span>
        <span class="title">{t.title}</span>
        <span class="end">
          {#if t.dirty}<span class="dirty" aria-label="Unsaved changes"></span>{/if}
          <button class="x" aria-label="Close {t.title}" tabindex="-1" onclick={(e) => { e.stopPropagation(); ws.closeTab(t.id); }} onpointerdown={(e) => e.stopPropagation()}>
            <X size={12} strokeWidth={2} />
          </button>
        </span>
      </div>
    {/each}
  </div>
  <div class="plus"><IconButton icon={Plus} label="New query" shortcut="Mod+T" onclick={() => newQuery()} /></div>
</div>

{#if menu}<Menu items={menu.items} x={menu.x} y={menu.y} onclose={() => (menu = null)} />{/if}

<style>
  .bar { display: flex; align-items: stretch; height: 36px; flex: none; background: var(--surface-1); border-bottom: 1px solid var(--line); }
  .scroll { display: flex; overflow-x: auto; overflow-y: hidden; min-width: 0; scrollbar-width: none; }
  .scroll::-webkit-scrollbar { display: none; }
  .plus { display: flex; align-items: center; padding: 0 6px; flex: none; }
  .tab {
    position: relative; display: flex; align-items: center; gap: 6px; flex: none; max-width: 200px; min-width: 96px; height: 100%; padding: 0 6px 0 10px;
    color: var(--muted); cursor: default; border-right: 1px solid var(--line);
    transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease);
  }
  .tab::after { content: ''; position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: var(--cc); opacity: 0.35; transition: opacity var(--dur-fast) var(--ease); }
  .tab:hover { background: var(--hover); color: var(--text); }
  .tab.active { background: var(--surface-2); color: var(--text); margin-bottom: -1px; height: calc(100% + 1px); }
  .tab.active::after { opacity: 1; bottom: 1px; }
  .tab.preview .title { font-style: italic; }
  .tab.over { box-shadow: inset 2px 0 0 var(--accent); }
  .tab:focus-visible { outline-offset: -2px; }
  .ico { display: inline-flex; flex: none; color: var(--muted); }
  .active .ico { color: var(--text-2); }
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .end { position: relative; width: 20px; height: 20px; flex: none; display: grid; place-items: center; }
  .x {
    grid-area: 1/1; width: 20px; height: 20px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--muted); cursor: pointer; display: grid; place-items: center; opacity: 0;
    transition: opacity var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease);
  }
  .tab:hover .x, .tab.active .x { opacity: 1; }
  .x:hover { background: var(--line-strong); color: var(--text); }
  .dirty { grid-area: 1/1; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); transition: opacity var(--dur-fast) var(--ease); }
  .tab:hover .dirty { opacity: 0; }
  .tab:hover .dirty + .x, .dirty + .x:focus-visible { opacity: 1; }
  .dirty + .x { opacity: 0; }
  .tab.active .dirty + .x { opacity: 0; }
  .tab.active:hover .dirty + .x { opacity: 1; }
</style>
