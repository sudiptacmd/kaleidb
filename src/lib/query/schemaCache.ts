import { api, type ConnectionConfig, type DbKind, type TableInfo } from '../api';

const cache = new Map<string, Promise<TableInfo[]>>();

export function schemaKey(connectionId: string, path: string[]) {
  return connectionId + '\u0000' + path.join('\u0001');
}

/** Cached per connection + schema. Failures are not cached. */
export function loadSchema(connectionId: string, path: string[], force = false): Promise<TableInfo[]> {
  const k = schemaKey(connectionId, path);
  if (!force && cache.has(k)) return cache.get(k)!;
  const p = api.describeSchema({ connectionId, path }).catch((e) => { cache.delete(k); throw e; });
  cache.set(k, p);
  return p;
}

export function invalidateSchema(connectionId?: string) {
  for (const k of [...cache.keys()]) if (!connectionId || k.startsWith(connectionId + '\u0000')) cache.delete(k);
}

/** The schema/database scope a query tab starts in, by engine. */
export function defaultContext(kind: DbKind, conn: ConnectionConfig | undefined, available: string[]): string {
  if (kind === 'postgres') return available.includes('public') ? 'public' : available[0] ?? 'public';
  if (kind === 'mssql') return available.includes('dbo') ? 'dbo' : available[0] ?? 'dbo';
  if (kind === 'mysql' || kind === 'mariadb' || kind === 'clickhouse') return conn?.database && available.includes(conn.database) ? conn.database : conn?.database || available[0] || '';
  if (kind === 'mongodb') return conn?.database && available.includes(conn.database) ? conn.database : conn?.database || available[0] || '';
  if (kind === 'redis') return available.includes('0') ? '0' : available[0] ?? '0';
  return '';
}

/** Whether the engine has a schema / database context to choose. */
export function hasContext(kind: DbKind | undefined): boolean {
  return !!kind && kind !== 'sqlite' && kind !== 'duckdb' && kind !== 'qdrant' && kind !== 'chroma';
}

export async function listContexts(connectionId: string): Promise<string[]> {
  const nodes = await api.listChildren({ connectionId, path: [] });
  return nodes.filter((n) => n.kind === 'schema' || n.kind === 'database' || n.kind === 'keyspace').map((n) => n.name);
}

/** Schema path to describe for a given engine and chosen context. */
export function schemaPathFor(kind: DbKind, context: string): string[] {
  if (kind === 'sqlite' || kind === 'duckdb') return [];
  return context ? [context] : [];
}

export function formatCount(n?: number | null): string {
  if (n == null) return '';
  if (n >= 1e9) return (n / 1e9).toFixed(1).replace(/\.0$/, '') + 'B';
  if (n >= 1e6) return (n / 1e6).toFixed(1).replace(/\.0$/, '') + 'M';
  if (n >= 1e4) return Math.round(n / 1e3) + 'k';
  if (n >= 1e3) return (n / 1e3).toFixed(1).replace(/\.0$/, '') + 'k';
  return String(n);
}
