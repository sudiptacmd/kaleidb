import { PARADIGM, uid, api, type ConnectionConfig, type DbKind, type ObjectPath, type SchemaNode } from '../api';
import { ws, type TabKind } from '../state/workspace.svelte';
import { toast } from '../state/commands.svelte';
import { confirmAction } from '../state/dialogs.svelte';
import { expand, forget, loadChildren, nodeKey, tree } from './tree.svelte';

export const OPENABLE = new Set(['table', 'view', 'materialized_view', 'collection', 'key']);

export function tabKindFor(connectionId: string, node: Pick<SchemaNode, 'kind'>): TabKind | null {
  const kind = ws.connection(connectionId)?.kind;
  if (!kind) return null;
  if (node.kind === 'key') return 'key';
  if (node.kind === 'collection') return PARADIGM[kind] === 'vector' ? 'vector' : 'collection';
  if (node.kind === 'table' || node.kind === 'view' || node.kind === 'materialized_view') return 'table';
  return null;
}

/** Opens a table / collection / key / vector collection. Single click = preview tab, double click or Enter = pinned. */
export async function openObject(connectionId: string, node: Pick<SchemaNode, 'kind' | 'name' | 'path'>, pinned = false) {
  const kind = tabKindFor(connectionId, node);
  if (!kind) return;
  ws.activeConnectionId = connectionId;
  ws.openTab({ kind, title: node.name, connectionId, path: node.path, preview: !pinned });
  if (ws.status[connectionId] !== 'connected') void ws.connect(connectionId);
}

export function openStructure(connectionId: string, node: Pick<SchemaNode, 'name' | 'path'>) {
  ws.openTab({ kind: 'structure', title: `${node.name} · structure`, connectionId, path: node.path });
}

export function openEr(connectionId: string, schemaPath: ObjectPath, label?: string) {
  ws.openTab({ kind: 'er', title: `ER · ${label ?? (schemaPath.at(-1) || ws.connection(connectionId)?.name || 'schema')}`, connectionId, path: schemaPath });
}

/** The schema an ER diagram should start from for a whole connection. */
export function defaultSchemaPath(connectionId: string): ObjectPath {
  const top = tree.children[nodeKey(connectionId, [])] ?? [];
  const schemas = top.filter((n) => n.kind === 'schema' || n.kind === 'database');
  const pick = schemas.find((n) => n.name === 'public') ?? schemas[0];
  return pick?.path ?? [];
}

export function quoteIdent(kind: DbKind, name: string): string {
  if (kind === 'mysql' || kind === 'mariadb' || kind === 'clickhouse') return '`' + name.replace(/`/g, '``') + '`';
  if (kind === 'mssql') return '[' + name.replace(/]/g, ']]') + ']';
  return '"' + name.replace(/"/g, '""') + '"';
}

export function qualifiedName(kind: DbKind, path: ObjectPath): string {
  return path.map((p) => quoteIdent(kind, p)).join('.');
}

export function selectFor(connectionId: string, path: ObjectPath, limit = 100): string {
  const kind = ws.connection(connectionId)?.kind ?? 'postgres';
  if (PARADIGM[kind] !== 'sql') return '';
  return `SELECT *\nFROM ${qualifiedName(kind, path)}\nLIMIT ${limit};`;
}

export function newQuery(connectionId?: string, text = '') {
  if (!ws.connections.length) {
    ws.connectionDialog = { open: true };
    return;
  }
  const cid = connectionId ?? ws.activeConnectionId ?? ws.connections[0].id;
  ws.activeConnectionId = cid;
  ws.newQueryTab(cid, text);
  if (ws.status[cid] !== 'connected') void ws.connect(cid);
}

/** Makes `id` the active connection, connects, and reveals its root in the sidebar. */
export async function focusConnection(id: string) {
  ws.activeConnectionId = id;
  if (ws.sidebarCollapsed) ws.sidebarCollapsed = false;
  tree.expanded[nodeKey(id, [])] = true;
  const ok = await ws.connect(id);
  if (ok) await loadChildren(id, []);
  else toast('error', `Couldn't connect to ${ws.connection(id)?.name ?? 'the database'}. ${ws.statusInfo[id]?.error ?? ''}`.trim());
  return ok;
}

export async function toggleConnection(id: string) {
  const k = nodeKey(id, []);
  if (tree.expanded[k]) tree.expanded[k] = false;
  else await focusConnection(id);
}

export async function removeConnection(c: ConnectionConfig) {
  const ok = await confirmAction({
    title: `Delete ${c.name}?`,
    body: 'This removes the saved connection and its stored password. Your data on the server is not touched.',
    danger: true,
    confirmLabel: 'Delete connection',
    typeToConfirm: c.env === 'prod' ? c.name : undefined,
  });
  if (!ok) return;
  try {
    await api.disconnect({ id: c.id }).catch(() => {});
    await api.deleteConnection({ id: c.id });
    ws.tabs = ws.tabs.filter((t) => t.connectionId !== c.id);
    if (!ws.tabs.find((t) => t.id === ws.activeTabId)) ws.activeTabId = ws.tabs.at(-1)?.id ?? null;
    if (ws.activeConnectionId === c.id) ws.activeConnectionId = null;
    forget(c.id);
    delete ws.status[c.id];
    await ws.loadConnections();
    toast('success', `Deleted ${c.name}.`);
  } catch (e: any) {
    toast('error', `Couldn't delete ${c.name}. ${e?.message ?? ''}`.trim());
  }
}

export async function duplicateConnection(c: ConnectionConfig) {
  try {
    const copy = await api.saveConnection({ config: { ...c, id: uid('c_'), name: `${c.name} copy` }, password: null });
    await ws.loadConnections();
    toast('info', `Duplicated as ${copy.name}. Edit it to add the password.`);
  } catch (e: any) {
    toast('error', `Couldn't duplicate. ${e?.message ?? ''}`.trim());
  }
}

export async function reconnect(id: string) {
  try { await api.disconnect({ id }); } catch {}
  ws.status[id] = 'idle';
  forget(id);
  await focusConnection(id);
}

export async function copyText(text: string, what = 'Copied') {
  try {
    await navigator.clipboard.writeText(text);
    toast('success', what);
  } catch {
    toast('error', "Couldn't copy to the clipboard.");
  }
}

export function openSettings() { ws.openTab({ kind: 'settings', title: 'Settings' }); }
export function openMcp() { ws.openTab({ kind: 'mcp', title: 'MCP' }); }
export function openWelcome() { ws.openTab({ kind: 'welcome', title: 'Welcome' }); }
export { expand };
