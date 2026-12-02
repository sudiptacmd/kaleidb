import { api, uid, type Workbook, type WorkbookCard } from '../api';
import { registerCommand, toast } from '../state/commands.svelte';
import { ws } from '../state/workspace.svelte';

/** Default schema path for an ER diagram of a connection. */
function defaultSchemaPath(connId: string): string[] {
  const c = ws.connection(connId);
  const t = ws.activeTab;
  if (!c) return [];
  if (c.kind === 'sqlite' || c.kind === 'duckdb') return t?.connectionId === connId && t.path?.length ? [t.path[0]] : [];
  if (t?.connectionId === connId && t.path?.length) return [t.path[0]];
  if (c.kind === 'postgres') return ['public'];
  if (c.kind === 'mssql') return ['dbo'];
  if (c.kind === 'mysql' || c.kind === 'mariadb' || c.kind === 'clickhouse') return c.database ? [c.database] : [];
  return [];
}

export function openEr(connectionId = ws.activeConnectionId ?? undefined, path?: string[]) {
  if (!connectionId) { toast('info', 'Select a connection first'); return; }
  const p = path ?? defaultSchemaPath(connectionId);
  ws.openTab({ kind: 'er', title: `ER ${p.length ? p.join('.') : ws.connection(connectionId)?.name ?? ''}`.trim(), connectionId, path: p });
}

export function openWorkbook(id?: string) {
  const tab = ws.openTab({ kind: 'workbook', title: 'Workbook', state: id ? { workbookId: id } : {} });
  if (id) { tab.state.workbookId = id; }
  return tab;
}

export async function newWorkbook(name = 'Untitled workbook', cards: WorkbookCard[] = []): Promise<Workbook> {
  const wb: Workbook = { id: uid('wb_'), name, folder: null, cards, updatedAt: new Date().toISOString() };
  const saved = await api.saveWorkbook({ workbook: wb });
  openWorkbook(saved.id);
  return saved;
}

/** Adds a card to a workbook (default: the most recently updated one, or a new one). Used by "Pin to workbook". */
export async function pinToWorkbook(card: Omit<WorkbookCard, 'id' | 'w' | 'h'> & Partial<Pick<WorkbookCard, 'w' | 'h'>>, workbookId?: string) {
  const all = await api.listWorkbooks();
  let wb = (workbookId ? all.find((w) => w.id === workbookId) : undefined) ?? [...all].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0];
  if (!wb) wb = { id: uid('wb_'), name: 'Untitled workbook', folder: null, cards: [], updatedAt: '' };
  wb = { ...wb, cards: [...wb.cards, { w: 1, h: 1, ...card, id: uid('c_') } as WorkbookCard], updatedAt: new Date().toISOString() };
  await api.saveWorkbook({ workbook: wb });
  const id = wb.id;
  toast('success', `Pinned to ${wb.name}`, { label: 'Open', run: () => openWorkbook(id) });
}

export function registerVizCommands() {
  registerCommand({ id: 'viz.er', title: 'Show ER diagram for current connection', group: 'View', shortcut: 'Mod+Shift+D',
    keywords: ['schema', 'relationships', 'diagram', 'erd'], when: () => !!ws.activeConnectionId, run: () => openEr() });
  registerCommand({ id: 'viz.er.fit', title: 'Fit diagram to screen', group: 'View', shortcut: 'Mod+Shift+0',
    when: () => ws.activeTab?.kind === 'er', run: () => { window.dispatchEvent(new CustomEvent('kaleidb:er-fit')); } });
  registerCommand({ id: 'viz.workbook.new', title: 'New workbook', group: 'Navigate', keywords: ['dashboard'], run: () => { void newWorkbook(); } });
  registerCommand({ id: 'viz.workbook.open', title: 'Open workbook', group: 'Navigate', keywords: ['dashboard'],
    run: async () => {
      const all = await api.listWorkbooks();
      if (!all.length) { await newWorkbook(); return; }
      openWorkbook([...all].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0].id);
    } });
}
