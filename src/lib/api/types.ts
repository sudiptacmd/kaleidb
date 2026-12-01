// Shared contract between the frontend and the Rust core.
// Rust mirrors these with serde(rename_all = "camelCase"). Change both sides together.

export type DbKind =
  | 'postgres' | 'mysql' | 'mariadb' | 'sqlite' | 'mssql' | 'duckdb' | 'clickhouse'
  | 'mongodb' | 'redis' | 'qdrant' | 'chroma';

export type Paradigm = 'sql' | 'document' | 'keyvalue' | 'vector';

export const PARADIGM: Record<DbKind, Paradigm> = {
  postgres: 'sql', mysql: 'sql', mariadb: 'sql', sqlite: 'sql', mssql: 'sql', duckdb: 'sql', clickhouse: 'sql',
  mongodb: 'document', redis: 'keyvalue', qdrant: 'vector', chroma: 'vector',
};

export const KIND_LABEL: Record<DbKind, string> = {
  postgres: 'PostgreSQL', mysql: 'MySQL', mariadb: 'MariaDB', sqlite: 'SQLite', mssql: 'SQL Server',
  duckdb: 'DuckDB', clickhouse: 'ClickHouse', mongodb: 'MongoDB', redis: 'Redis', qdrant: 'Qdrant', chroma: 'Chroma',
};

export const DEFAULT_PORT: Partial<Record<DbKind, number>> = {
  postgres: 5432, mysql: 3306, mariadb: 3306, mssql: 1433, clickhouse: 8123,
  mongodb: 27017, redis: 6379, qdrant: 6333, chroma: 8000,
};

export type EnvTag = 'local' | 'dev' | 'staging' | 'prod';
/** What AI agents connected over MCP may do with this connection. */
export type AiAccess = 'off' | 'read' | 'approve' | 'write';

export interface SshConfig { host: string; port: number; user: string; keyPath?: string; usePassword?: boolean }

export interface ConnectionConfig {
  id: string;
  name: string;
  kind: DbKind;
  env: EnvTag;
  /** Optional custom color; defaults to the kind color. */
  color?: string;
  host?: string;
  port?: number;
  user?: string;
  database?: string;
  /** For sqlite / duckdb: path to the database file. */
  file?: string;
  ssl?: boolean;
  ssh?: SshConfig;
  /** Blocks every write from the UI and from MCP. Defaults to true for env = prod. */
  readOnly: boolean;
  aiAccess: AiAccess;
  /** Free-form extra driver options (e.g. mongo authSource, redis db index). */
  options?: Record<string, string>;
  folder?: string;
  createdAt?: string;
  lastUsedAt?: string;
}

export interface TestResult { ok: boolean; latencyMs?: number; serverVersion?: string; error?: string }

/** Path from the connection root to an object, e.g. ['public', 'users'] or ['mydb', 'events'] or ['0', 'user:42']. */
export type ObjectPath = string[];

export type NodeKind =
  | 'database' | 'schema' | 'table' | 'view' | 'materialized_view' | 'collection'
  | 'keyspace' | 'key' | 'keygroup' | 'index' | 'column' | 'function' | 'folder';

export interface SchemaNode {
  name: string;
  kind: NodeKind;
  path: ObjectPath;
  /** false when the node cannot be expanded. */
  hasChildren: boolean;
  /** Short hint shown faint on the right: row estimate, key type, vector size, column type. */
  detail?: string;
  /** Redis key type, column data type, etc. */
  subtype?: string;
}

export interface ColumnInfo {
  name: string;
  dataType: string;
  nullable: boolean;
  isPrimaryKey: boolean;
  defaultValue?: string | null;
  foreignKey?: { path: ObjectPath; column: string } | null;
  comment?: string | null;
}

export interface IndexInfo { name: string; columns: string[]; unique: boolean; primary: boolean }

export interface TableInfo {
  path: ObjectPath;
  kind: NodeKind;
  columns: ColumnInfo[];
  indexes: IndexInfo[];
  primaryKey: string[];
  rowEstimate?: number | null;
  /** DDL for SQL objects, when available. */
  ddl?: string | null;
}

/** Cell values are JSON. 64-bit integers and decimals arrive as strings to keep precision. Binary is base64 with { $binary }. */
export type Value = null | boolean | number | string | Value[] | { [k: string]: Value };

export interface ResultColumn { name: string; dataType: string }

export interface QueryResult {
  columns: ResultColumn[];
  rows: Value[][];
  /** For writes. */
  rowsAffected?: number | null;
  durationMs: number;
  /** True when rows were cut at the limit. */
  truncated: boolean;
  /** The statement that produced this result. */
  statement?: string;
  notices?: string[];
}

export type FilterOp =
  | 'eq' | 'neq' | 'gt' | 'gte' | 'lt' | 'lte' | 'contains' | 'starts_with' | 'ends_with'
  | 'is_null' | 'not_null' | 'in' | 'raw';

export interface Filter { column: string; op: FilterOp; value?: Value }
export interface Sort { column: string; dir: 'asc' | 'desc' }

export interface BrowseRequest { offset: number; limit: number; sort: Sort[]; filters: Filter[] }
export interface BrowseResult extends QueryResult { totalRows?: number | null }

export type RowChange =
  | { type: 'update'; key: Record<string, Value>; set: Record<string, Value> }
  | { type: 'insert'; values: Record<string, Value> }
  | { type: 'delete'; key: Record<string, Value> };

export interface ApplyResult {
  /** The SQL (or driver commands) that were, or with dryRun would be, executed. */
  statements: string[];
  applied: number;
}

export interface ExecOptions {
  /** Client-generated id so the query can be cancelled. */
  queryId: string;
  /** Row cap per result set. */
  limit: number;
  /** Must be true to run a statement flagged destructive. */
  confirmedDestructive?: boolean;
  /** Mongo: target database. Redis: db index. */
  context?: string;
}

export interface SafetyReport {
  destructive: boolean;
  writes: boolean;
  /** Human-readable reasons, e.g. "DELETE without WHERE on users". */
  reasons: string[];
}

export interface KeyInspect {
  key: string;
  type: 'string' | 'hash' | 'list' | 'set' | 'zset' | 'stream' | 'json' | 'none';
  ttl: number | null;
  sizeBytes?: number | null;
  length?: number | null;
  /** string: string; hash: Record; list/set: string[]; zset: [member, score][]; stream: entries; json: Value */
  value: Value;
}

export interface VectorPoint { id: string | number; vector?: number[] | null; payload: Record<string, Value>; score?: number | null }
export interface VectorCollectionInfo { name: string; dimension: number; distance: string; count: number }
export interface VectorSearchRequest { vector?: number[]; byId?: string | number; topK: number; filter?: Record<string, Value> }

export interface HistoryEntry {
  id: string;
  connectionId: string;
  query: string;
  ranAt: string;
  durationMs: number;
  rowCount?: number | null;
  error?: string | null;
  source: 'user' | 'mcp';
}

export interface SavedQuery {
  id: string;
  connectionId?: string | null;
  name: string;
  query: string;
  folder?: string | null;
  updatedAt: string;
}

export interface McpStatus {
  /** Command line an agent client should use to launch the stdio server. */
  command: string;
  args: string[];
  /** Ready-to-paste JSON for Claude Desktop / Cursor style configs. */
  configSnippet: string;
}

export interface PendingApproval {
  id: string;
  connectionId: string;
  query: string;
  reasons: string[];
  requestedAt: string;
  client?: string | null;
}

export interface WorkbookCard {
  id: string;
  title: string;
  connectionId: string;
  query: string;
  view: 'table' | 'bar' | 'line' | 'area' | 'pie' | 'scatter' | 'metric';
  /** Column mapping for charts. */
  x?: string;
  y?: string[];
  w: 1 | 2 | 3;
  h: 1 | 2;
}

export interface Workbook { id: string; name: string; folder?: string | null; cards: WorkbookCard[]; updatedAt: string }

export class BackendError extends Error {
  constructor(public code: 'read_only' | 'needs_confirmation' | 'cancelled' | 'connection' | 'query' | 'unsupported' | 'not_found' | 'internal', message: string, public detail?: unknown) {
    super(message);
  }
}
