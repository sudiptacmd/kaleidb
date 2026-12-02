import { api, type ObjectPath, type SchemaNode } from '../api';

/**
 * Shell-owned cache of the object tree: children by connection + path, plus expansion state.
 * The sidebar renders from it and the command palette searches it.
 */
export const SEP = '\u0001';
export const nodeKey = (connectionId: string, path: ObjectPath) => connectionId + SEP + path.join('\u0000');
export const splitKey = (key: string) => key.split(SEP)[0];

export const tree = $state({
  children: {} as Record<string, SchemaNode[]>,
  expanded: {} as Record<string, boolean>,
  loading: {} as Record<string, boolean>,
  errors: {} as Record<string, string>,
});

export async function loadChildren(connectionId: string, path: ObjectPath, force = false) {
  const k = nodeKey(connectionId, path);
  if (tree.loading[k] || (!force && tree.children[k])) return;
  tree.loading[k] = true;
  delete tree.errors[k];
  try {
    tree.children[k] = await api.listChildren({ connectionId, path });
  } catch (e: any) {
    tree.errors[k] = e?.message ?? String(e);
  } finally {
    tree.loading[k] = false;
  }
}

export function isExpanded(connectionId: string, path: ObjectPath) {
  return !!tree.expanded[nodeKey(connectionId, path)];
}

export async function expand(connectionId: string, path: ObjectPath) {
  tree.expanded[nodeKey(connectionId, path)] = true;
  await loadChildren(connectionId, path);
}

export function collapse(connectionId: string, path: ObjectPath) {
  tree.expanded[nodeKey(connectionId, path)] = false;
}

/** Drops cached children for a connection (all, or from `path` down) and reloads whatever is expanded. */
export async function refresh(connectionId: string, path: ObjectPath = []) {
  const prefix = nodeKey(connectionId, path);
  const keys = Object.keys(tree.children).filter((k) => k === prefix || k.startsWith(prefix + (path.length ? '\u0000' : '')));
  const toReload: [string, ObjectPath][] = [];
  for (const k of keys) {
    const p = k.slice(connectionId.length + 1);
    const segs = p === '' ? [] : p.split('\u0000');
    if (k === prefix || tree.expanded[k] || segs.length === 0) toReload.push([k, segs]);
    delete tree.children[k];
  }
  await Promise.all(toReload.map(([, segs]) => loadChildren(connectionId, segs, true)));
}

export function forget(connectionId: string) {
  for (const k of Object.keys(tree.children)) if (splitKey(k) === connectionId) delete tree.children[k];
  for (const k of Object.keys(tree.expanded)) if (splitKey(k) === connectionId) delete tree.expanded[k];
  for (const k of Object.keys(tree.errors)) if (splitKey(k) === connectionId) delete tree.errors[k];
}

/** Every loaded object that can be opened, for the palette's "Go to" search. */
export function loadedObjects(): { connectionId: string; node: SchemaNode }[] {
  const out: { connectionId: string; node: SchemaNode }[] = [];
  for (const [k, nodes] of Object.entries(tree.children)) {
    const cid = splitKey(k);
    for (const n of nodes) {
      if (['table', 'view', 'materialized_view', 'collection', 'key'].includes(n.kind)) out.push({ connectionId: cid, node: n });
    }
  }
  return out;
}

/** Shell-wide UI signals that are not part of the workspace contract. */
export const shellUi = $state({
  paletteScope: 'all' as 'all' | 'objects',
  filterFocus: 0,
});
