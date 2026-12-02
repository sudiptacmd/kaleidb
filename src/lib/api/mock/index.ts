// In-memory demo backend. Runs the whole UI in a plain browser and doubles as "demo mode".
// Connections, history, saved queries, workbooks and approvals persist in localStorage ("kaleidb.mock.*");
// table/document/key data is deterministic and regenerated on every load (edits last until reload).
import { BackendError, PARADIGM } from '../types';
import type {
  ApplyResult, BrowseRequest, BrowseResult, ConnectionConfig, DbKind, ExecOptions, HistoryEntry, KeyInspect, McpStatus, ObjectPath, PendingApproval,
  QueryResult, RowChange, SafetyReport, SavedQuery, SchemaNode, TableInfo, TestResult, VectorCollectionInfo, VectorPoint, VectorSearchRequest, Workbook,
} from '../types';
import type { Backend } from '../backend';
import type { Dataset, MongoDb, RedisDb, SqlDb, VectorDb } from './model';
import { HISTORY_CAP, persist, state, uid } from './store';
import { buildMongo, mongoApplyChanges, mongoClassify, mongoDescribe, mongoDescribeSchema, mongoExecute, mongoFetchRows, mongoListChildren } from './mongo';
import { buildMysql, buildPostgres, buildSqlite } from './sqldata';
import { classifySql, runSql, sleepMs } from './sql';
import { sqlApplyChanges, sqlDescribe, sqlDescribeSchema, sqlFetchRows, sqlListChildren } from './sqltable';
import { buildRedis, redisClassify, redisDeleteKey, redisDescribe, redisExecute, redisFetchRows, redisInspect, redisListChildren, redisScan, redisSetKey } from './redis';
import { buildVector, vectorDescribe, vectorFetchRows, vectorInfo, vectorListChildren, vectorSample, vectorSearch } from './vector';

// ---------------------------------------------------------------------------------------------
// plumbing
// ---------------------------------------------------------------------------------------------
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const latency = (): number => 20 + Math.random() * 100;
const nowIso = (): string => new Date().toISOString();

/** Wraps a synchronous implementation with simulated network latency. */
function call<A extends unknown[], R>(fn: (...a: A) => R): (...a: A) => Promise<R> {
  return async (...a: A) => { await sleep(latency()); return fn(...a); };
}

const datasets = new Map<string, Dataset>();

function conn(id: string): ConnectionConfig {
  const c = state.connections.find((x) => x.id === id);
  if (!c) throw new BackendError('not_found', `Connection "${id}" does not exist`);
  return c;
}

function datasetFor(c: ConnectionConfig): Dataset {
  let ds = datasets.get(c.id);
  if (ds) return ds;
  switch (c.kind) {
    case 'postgres': case 'mssql': ds = { type: 'sql', db: buildPostgres() }; break;
    case 'mysql': case 'mariadb': case 'clickhouse': ds = { type: 'sql', db: buildMysql() }; break;
    case 'sqlite': case 'duckdb': ds = { type: 'sql', db: buildSqlite() }; break;
    case 'mongodb': ds = { type: 'mongo', db: buildMongo() }; break;
    case 'redis': ds = { type: 'redis', db: buildRedis() }; break;
    default: ds = { type: 'vector', db: buildVector() };
  }
  datasets.set(c.id, ds);
  return ds;
}

interface DbMap { sql: SqlDb; mongo: MongoDb; redis: RedisDb; vector: VectorDb }
function need<T extends keyof DbMap>(id: string, type: T, what: string): { c: ConnectionConfig; db: DbMap[T] } {
  const c = conn(id);
  const ds = datasetFor(c);
  if (ds.type !== type) throw new BackendError('unsupported', `${what} is not available for ${c.kind} connections`);
  return { c, db: ds.db as unknown as DbMap[T] };
}

function assertWritable(c: ConnectionConfig): void {
  if (c.readOnly) throw new BackendError('read_only', `"${c.name}" is read-only. Writes are blocked; turn off read-only in the connection settings to edit.`);
}

const VERSIONS: Partial<Record<DbKind, string>> = { postgres: 'PostgreSQL 16.3', mysql: 'MySQL 8.0.36', mariadb: 'MariaDB 11.2.2', sqlite: 'SQLite 3.45.1', mssql: 'SQL Server 2022', duckdb: 'DuckDB 1.0.0',
  clickhouse: 'ClickHouse 24.3', mongodb: 'MongoDB 7.0.8', redis: 'Redis 7.2.4', qdrant: 'Qdrant 1.9.2', chroma: 'Chroma 0.5.0' };

function check(config: ConnectionConfig): TestResult {
  const latencyMs = Math.round(4 + Math.random() * 30);
  if (PARADIGM[config.kind] === 'sql' && (config.kind === 'sqlite' || config.kind === 'duckdb')) {
    if (!config.file?.trim()) return { ok: false, error: 'No database file selected' };
    return { ok: true, latencyMs: 1, serverVersion: VERSIONS[config.kind] };
  }
  const host = (config.host ?? '').trim();
  const port = config.port ?? 0;
  if (!host) return { ok: false, error: 'Host is required, for example localhost or db.example.com' };
  if (host === 'fail' || /\s/.test(host) || host === 'invalid') {
    const error = ({
      postgres: `connection to server at "${host}" (unknown), port ${port || 5432} failed: could not translate host name "${host}" to address: Name or service not known`,
      mysql: `Unknown MySQL server host '${host}' (-2)`, mariadb: `Unknown MariaDB server host '${host}' (-2)`,
      mongodb: `Server selection timed out after 5000 ms: getaddrinfo ENOTFOUND ${host}`, redis: `getaddrinfo ENOTFOUND ${host}`,
    } as Partial<Record<DbKind, string>>)[config.kind] ?? `error sending request for url (http://${host}:${port}/): dns error: failed to lookup address information: Name or service not known`;
    return { ok: false, error };
  }
  if (port === 1 || port === 9) return { ok: false, error: `connection refused: ${host}:${port} (os error 111)` };
  return { ok: true, latencyMs, serverVersion: VERSIONS[config.kind] };
}

// ---------------------------------------------------------------------------------------------
// query execution
// ---------------------------------------------------------------------------------------------
const running = new Map<string, { cancelled: boolean }>();

function analyze(c: ConnectionConfig, query: string): SafetyReport {
  switch (PARADIGM[c.kind]) {
    case 'sql': return classifySql(query);
    case 'document': return mongoClassify(query);
    case 'keyvalue': return redisClassify(query);
    default: return { destructive: false, writes: false, reasons: [] };
  }
}

function addHistory(connectionId: string, query: string, durationMs: number, results: QueryResult[] | null, error: string | null, source: 'user' | 'mcp' = 'user'): void {
  const rowCount = results ? results.reduce((n, r) => n + (r.rowsAffected ?? r.rows.length), 0) : null;
  state.history.unshift({ id: uid('h-'), connectionId, query, ranAt: nowIso(), durationMs, rowCount, error, source });
  if (state.history.length > HISTORY_CAP) state.history.length = HISTORY_CAP;
  persist('history');
}

function runEngine(c: ConnectionConfig, query: string, opts: ExecOptions, mutate = true): QueryResult[] {
  const ds = datasetFor(c);
  switch (ds.type) {
    case 'sql': return runSql(ds.db, query, opts.limit);
    case 'mongo': return mongoExecute(ds.db, query, opts.context || c.database || 'app', opts.limit, mutate);
    case 'redis': return redisExecute(ds.db, query, opts.context ?? c.options?.db ?? '0', opts.limit);
    default: throw new BackendError('unsupported', 'Vector databases have no query language. Use similarity search instead.');
  }
}

async function execute(args: { connectionId: string; query: string; options: ExecOptions }): Promise<QueryResult[]> {
  const { connectionId, query, options } = args;
  const token = { cancelled: false };
  running.set(options.queryId, token);
  const started = performance.now();
  try {
    const c = conn(connectionId);
    const report = analyze(c, query);
    if (report.writes && c.readOnly) assertWritable(c);
    if (report.destructive && !options.confirmedDestructive) {
      throw new BackendError('needs_confirmation', report.reasons.join('; ') || 'This statement is destructive', report.reasons);
    }
    const total = latency() + (PARADIGM[c.kind] === 'sql' ? sleepMs(query) : 0);
    for (let waited = 0; waited < total; waited += 25) {
      if (token.cancelled) throw new BackendError('cancelled', 'Query cancelled');
      await sleep(Math.min(25, total - waited));
    }
    if (token.cancelled) throw new BackendError('cancelled', 'Query cancelled');
    let results: QueryResult[];
    try { results = runEngine(c, query, options); } catch (err) {
      const e = err instanceof BackendError ? err : new BackendError('query', err instanceof Error ? err.message : String(err));
      addHistory(connectionId, query, Math.round(performance.now() - started), null, e.message);
      throw e;
    }
    const ms = Math.round(performance.now() - started);
    for (const r of results) r.durationMs = Math.max(1, Math.round(ms / results.length));
    c.lastUsedAt = nowIso(); persist('connections');
    addHistory(connectionId, query, ms, results, null);
    return results;
  } catch (err) {
    if (err instanceof BackendError && err.code === 'cancelled') {
      try { addHistory(connectionId, query, Math.round(performance.now() - started), null, 'cancelled'); } catch { /* unknown connection */ }
    }
    throw err;
  } finally {
    running.delete(options.queryId);
  }
}

// ---------------------------------------------------------------------------------------------
// the backend
// ---------------------------------------------------------------------------------------------
const MCP_COMMAND = '/Applications/Kaleidb.app/Contents/MacOS/kaleidb-mcp';

export const mockBackend: Backend = {
  // Connections
  listConnections: call(() => state.connections.map((c) => ({ ...c }))),
  saveConnection: call(({ config }) => {
    const saved: ConnectionConfig = { ...config, id: config.id || uid('conn-'), createdAt: config.createdAt ?? nowIso() };
    if (saved.env === 'prod' && config.readOnly === undefined) saved.readOnly = true;
    const i = state.connections.findIndex((c) => c.id === saved.id);
    if (i >= 0) state.connections[i] = saved; else state.connections.push(saved);
    datasets.delete(saved.id);
    persist('connections');
    return { ...saved };
  }),
  deleteConnection: call(({ id }) => {
    state.connections = state.connections.filter((c) => c.id !== id);
    datasets.delete(id);
    persist('connections');
  }),
  testConnection: call(({ config }) => check(config)),
  connect: call(({ id }) => {
    const c = conn(id);
    const r = check(c);
    if (!r.ok) throw new BackendError('connection', r.error ?? 'Connection failed');
    c.lastUsedAt = nowIso(); persist('connections');
    return r;
  }),
  disconnect: call(() => undefined),

  // Schema
  listChildren: call(({ connectionId, path }): SchemaNode[] => {
    const c = conn(connectionId); const ds = datasetFor(c);
    switch (ds.type) {
      case 'sql': return sqlListChildren(ds.db, path);
      case 'mongo': return mongoListChildren(ds.db, path);
      case 'redis': return redisListChildren(ds.db, path);
      default: return vectorListChildren(ds.db, path);
    }
  }),
  describe: call(({ connectionId, path }): TableInfo => {
    const ds = datasetFor(conn(connectionId));
    switch (ds.type) {
      case 'sql': return sqlDescribe(ds.db, path);
      case 'mongo': return mongoDescribe(ds.db, path);
      case 'redis': return redisDescribe(ds.db, path);
      default: return vectorDescribe(ds.db, path);
    }
  }),
  describeSchema: call(({ connectionId, path }): TableInfo[] => {
    const ds = datasetFor(conn(connectionId));
    switch (ds.type) {
      case 'sql': return sqlDescribeSchema(ds.db, path);
      case 'mongo': return mongoDescribeSchema(ds.db, path);
      case 'redis': return [redisDescribe(ds.db, path)];
      default: return [...ds.db.collections.keys()].map((n) => vectorDescribe(ds.db, [n]));
    }
  }),

  // Data
  fetchRows: call(({ connectionId, path, request }: { connectionId: string; path: ObjectPath; request: BrowseRequest }): BrowseResult => {
    const ds = datasetFor(conn(connectionId));
    switch (ds.type) {
      case 'sql': return sqlFetchRows(ds.db, path, request);
      case 'mongo': return mongoFetchRows(ds.db, path, request);
      case 'redis': return redisFetchRows(ds.db, path, request);
      default: return vectorFetchRows(ds.db, path, request);
    }
  }),
  applyChanges: call(({ connectionId, path, changes, dryRun }: { connectionId: string; path: ObjectPath; changes: RowChange[]; dryRun: boolean }): ApplyResult => {
    const c = conn(connectionId); const ds = datasetFor(c);
    if (!dryRun) assertWritable(c);
    if (ds.type === 'sql') return sqlApplyChanges(ds.db, path, changes, dryRun);
    if (ds.type === 'mongo') return mongoApplyChanges(ds.db, path, changes, dryRun);
    throw new BackendError('unsupported', `Editing rows is not supported for ${c.kind}`);
  }),
  analyzeQuery: call(({ connectionId, query }) => analyze(conn(connectionId), query)),
  execute,
  cancel: call(({ queryId }) => { const t = running.get(queryId); if (t) t.cancelled = true; }),

  // Key-value
  inspectKey: call(({ connectionId, path }): KeyInspect => redisInspect(need(connectionId, 'redis', 'Key inspection').db, path)),
  scanKeys: call(({ connectionId, db, pattern, cursor, count }) => redisScan(need(connectionId, 'redis', 'Key scanning').db, db, pattern, cursor, count)),
  setKey: call(({ connectionId, path, value }) => { const { c, db } = need(connectionId, 'redis', 'Editing keys'); assertWritable(c); redisSetKey(db, path, value); }),
  deleteKey: call(({ connectionId, path }) => { const { c, db } = need(connectionId, 'redis', 'Deleting keys'); assertWritable(c); redisDeleteKey(db, path); }),

  // Vector
  vectorInfo: call(({ connectionId, path }): VectorCollectionInfo => vectorInfo(need(connectionId, 'vector', 'Vector collections').db, path)),
  vectorSample: call(({ connectionId, path, limit, withVectors }): VectorPoint[] => vectorSample(need(connectionId, 'vector', 'Vector sampling').db, path, limit, withVectors)),
  vectorSearch: call(({ connectionId, path, request }: { connectionId: string; path: ObjectPath; request: VectorSearchRequest }): VectorPoint[] => vectorSearch(need(connectionId, 'vector', 'Vector search').db, path, request)),

  // History and saved queries
  listHistory: call(({ connectionId, search, limit }): HistoryEntry[] => {
    const s = search?.trim().toLowerCase();
    return state.history.filter((h) => (!connectionId || h.connectionId === connectionId) && (!s || h.query.toLowerCase().includes(s))).slice(0, limit).map((h) => ({ ...h }));
  }),
  clearHistory: call(({ connectionId }) => {
    state.history = connectionId ? state.history.filter((h) => h.connectionId !== connectionId) : [];
    persist('history');
  }),
  listSaved: call(() => state.saved.map((s) => ({ ...s }))),
  saveQuery: call(({ query }) => {
    const saved: SavedQuery = { ...query, id: query.id || uid('saved-'), updatedAt: nowIso() };
    const i = state.saved.findIndex((s) => s.id === saved.id);
    if (i >= 0) state.saved[i] = saved; else state.saved.unshift(saved);
    persist('saved');
    return { ...saved };
  }),
  deleteSaved: call(({ id }) => { state.saved = state.saved.filter((s) => s.id !== id); persist('saved'); }),

  // Workbooks
  listWorkbooks: call(() => JSON.parse(JSON.stringify(state.workbooks)) as Workbook[]),
  saveWorkbook: call(({ workbook }) => {
    const saved: Workbook = { ...workbook, id: workbook.id || uid('wb-'), updatedAt: nowIso() };
    const i = state.workbooks.findIndex((w) => w.id === saved.id);
    if (i >= 0) state.workbooks[i] = saved; else state.workbooks.push(saved);
    persist('workbooks');
    return JSON.parse(JSON.stringify(saved)) as Workbook;
  }),
  deleteWorkbook: call(({ id }) => { state.workbooks = state.workbooks.filter((w) => w.id !== id); persist('workbooks'); }),

  // MCP
  mcpStatus: call((): McpStatus => ({
    command: MCP_COMMAND,
    args: [],
    configSnippet: JSON.stringify({ mcpServers: { kaleidb: { command: MCP_COMMAND, args: [] } } }, null, 2),
  })),
  listApprovals: call((): PendingApproval[] => state.approvals.map((a) => ({ ...a }))),
  resolveApproval: call(({ id, approve }) => {
    const a = state.approvals.find((x) => x.id === id);
    if (!a) throw new BackendError('not_found', 'This approval was already resolved');
    state.approvals = state.approvals.filter((x) => x.id !== id);
    persist('approvals');
    if (approve) {
      try {
        const c = conn(a.connectionId);
        const t0 = performance.now();
        const results = runEngine(c, a.query, { queryId: uid('q-'), limit: 1000 });
        addHistory(c.id, a.query, Math.round(performance.now() - t0), results, null, 'mcp');
      } catch (err) {
        addHistory(a.connectionId, a.query, 0, null, err instanceof Error ? err.message : String(err), 'mcp');
      }
    }
  }),

  // Files (browser fallbacks)
  saveFile: async ({ suggestedName, contents }) => {
    if (typeof document === 'undefined') return null;
    const url = URL.createObjectURL(new Blob([contents], { type: 'text/plain;charset=utf-8' }));
    const a = document.createElement('a');
    a.href = url; a.download = suggestedName; a.style.display = 'none';
    document.body.appendChild(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    return suggestedName;
  },
  openFile: ({ extensions }) => new Promise((resolve) => {
    if (typeof document === 'undefined') { resolve(null); return; }
    const input = document.createElement('input');
    input.type = 'file'; input.style.display = 'none';
    if (extensions.length) input.accept = extensions.map((e) => '.' + e.replace(/^\./, '')).join(',');
    input.addEventListener('change', () => {
      const f = input.files?.[0];
      input.remove();
      if (!f) { resolve(null); return; }
      f.text().then((contents) => resolve({ name: f.name, contents }), () => resolve(null));
    });
    input.addEventListener('cancel', () => { input.remove(); resolve(null); });
    document.body.appendChild(input);
    input.click();
  }),
};

export type { MongoDb, RedisDb, VectorDb };
