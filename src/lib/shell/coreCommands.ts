import { registerCommand } from '../state/commands.svelte';
import { ws, type Density } from '../state/workspace.svelte';
import {
  defaultSchemaPath, newQuery, openEr, openMcp, openSettings, openWelcome, reconnect,
} from './actions';
import { shellUi } from './tree.svelte';

/**
 * Core shortcuts (Mod = Cmd on macOS, Ctrl elsewhere):
 *   Mod+K palette · Mod+P go to table · Mod+T new query · Mod+Shift+N new connection · Mod+W close tab
 *   Ctrl+Tab / Ctrl+Shift+Tab next / previous tab · Mod+1..9 jump to tab · Mod+B sidebar
 *   Mod+Shift+L theme · Mod+, settings · Mod+Shift+M MCP · Mod+Shift+F filter sidebar
 */
export function resolvedTheme(): 'dark' | 'light' {
  return document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
}

export function toggleTheme() {
  ws.settings.theme = resolvedTheme() === 'dark' ? 'light' : 'dark';
}

export function cycleTab(dir: 1 | -1) {
  if (ws.tabs.length < 2) return;
  const i = ws.tabs.findIndex((t) => t.id === ws.activeTabId);
  const next = ws.tabs[(i + dir + ws.tabs.length) % ws.tabs.length];
  ws.activeTabId = next.id;
  if (next.connectionId) ws.activeConnectionId = next.connectionId;
}

export function registerCoreCommands() {
  const hasConn = () => !!ws.activeConnectionId;
  const sql = () => {
    const c = ws.activeConnection;
    return !!c && !['mongodb', 'redis', 'qdrant', 'chroma'].includes(c.kind);
  };

  registerCommand({ id: 'shell.palette', title: 'Command palette', group: 'Navigate', shortcut: 'Mod+K', run: () => { shellUi.paletteScope = 'all'; ws.paletteOpen = !ws.paletteOpen; } });
  registerCommand({ id: 'shell.goto', title: 'Go to table, collection or key', group: 'Navigate', shortcut: 'Mod+P', keywords: ['open', 'find', 'jump'], run: () => { shellUi.paletteScope = 'objects'; ws.paletteOpen = true; } });
  registerCommand({ id: 'shell.filter', title: 'Filter sidebar', group: 'Navigate', shortcut: 'Mod+Shift+F', run: () => { ws.sidebarCollapsed = false; shellUi.filterFocus++; } });
  registerCommand({ id: 'connection.new', title: 'New connection', group: 'Connection', shortcut: 'Mod+Shift+N', keywords: ['add', 'database', 'connect'], run: () => { ws.connectionDialog = { open: true, editing: null }; } });
  registerCommand({ id: 'connection.reconnect', title: 'Reconnect', group: 'Connection', when: hasConn, run: () => { if (ws.activeConnectionId) return reconnect(ws.activeConnectionId); } });
  registerCommand({
    id: 'connection.disconnect', title: 'Disconnect', group: 'Connection',
    when: () => !!ws.activeConnectionId && ws.status[ws.activeConnectionId] === 'connected',
    run: () => { if (ws.activeConnectionId) return ws.disconnect(ws.activeConnectionId); },
  });
  registerCommand({ id: 'connection.edit', title: 'Edit active connection', group: 'Connection', when: hasConn, run: () => { ws.connectionDialog = { open: true, editing: ws.activeConnection ?? null }; } });
  registerCommand({ id: 'query.new', title: 'New query', group: 'Query', shortcut: 'Mod+T', keywords: ['sql', 'editor', 'console'], run: () => newQuery() });
  registerCommand({
    id: 'viz.er', title: 'Open ER diagram', group: 'Data', keywords: ['schema', 'diagram', 'relationships'],
    when: sql, run: () => { const id = ws.activeConnectionId!; openEr(id, defaultSchemaPath(id)); },
  });
  registerCommand({
    id: 'tab.close', title: 'Close tab', group: 'Navigate', shortcut: 'Mod+W',
    when: () => !!ws.activeTabId, run: () => { if (ws.activeTabId) ws.closeTab(ws.activeTabId); },
  });
  registerCommand({ id: 'tab.next', title: 'Next tab', group: 'Navigate', shortcut: 'Ctrl+Tab', when: () => ws.tabs.length > 1, run: () => cycleTab(1) });
  registerCommand({ id: 'tab.prev', title: 'Previous tab', group: 'Navigate', shortcut: 'Ctrl+Shift+Tab', when: () => ws.tabs.length > 1, run: () => cycleTab(-1) });
  registerCommand({ id: 'view.sidebar', title: 'Toggle sidebar', group: 'View', shortcut: 'Mod+B', run: () => { ws.sidebarCollapsed = !ws.sidebarCollapsed; } });
  registerCommand({ id: 'view.theme', title: 'Toggle light / dark theme', group: 'View', shortcut: 'Mod+Shift+L', keywords: ['appearance', 'dark', 'light'], run: toggleTheme });
  for (const d of ['compact', 'default', 'comfortable'] as Density[]) {
    registerCommand({ id: `view.density.${d}`, title: `Density: ${d}`, group: 'View', keywords: ['rows', 'spacing'], run: () => { ws.settings.density = d; } });
  }
  registerCommand({ id: 'app.settings', title: 'Open settings', group: 'Help', shortcut: 'Mod+,', keywords: ['preferences', 'options'], run: openSettings });
  registerCommand({ id: 'app.mcp', title: 'Open MCP and AI access', group: 'AI', shortcut: 'Mod+Shift+M', keywords: ['agent', 'claude', 'cursor', 'approvals'], run: openMcp });
  registerCommand({ id: 'app.welcome', title: 'Open welcome', group: 'Help', keywords: ['start', 'home', 'tips'], run: openWelcome });
}
