// Internal in-memory data model shared by the mock engines.
import type { ColumnInfo, IndexInfo, Value } from '../types';

export type Row = Value[];
export type Dialect = 'postgres' | 'mysql' | 'sqlite';

export interface MTable {
  schema: string;
  name: string;
  kind: 'table' | 'view' | 'materialized_view';
  columns: ColumnInfo[];
  indexes: IndexInfo[];
  /** Row count before the rows are generated (rows are generated lazily). */
  count: number;
  gen?: () => Row[];
  rows?: Row[];
  /** For views: the SELECT that defines them. */
  viewQuery?: string;
  /** Auto-increment primary key column, if any. */
  serial?: string;
  nextId: number;
  comment?: string;
}

export interface SqlDb {
  dialect: Dialect;
  defaultSchema: string;
  /** SQLite has a single implicit schema; paths omit it. */
  flat: boolean;
  schemas: Map<string, MTable[]>;
}

export type Doc = { [k: string]: Value };
export interface MongoDb { dbs: Map<string, Map<string, Doc[]>> }

export type RedisType = 'string' | 'hash' | 'list' | 'set' | 'zset' | 'stream';
export interface StreamEntry { id: string; fields: Record<string, string> }
export type RedisValue = string | Record<string, string> | string[] | [string, number][] | StreamEntry[];
export interface RedisEntry { type: RedisType; value: RedisValue; expiresAt: number | null }
export interface RedisDb { dbs: Map<string, Map<string, RedisEntry>> }

export interface VPoint { id: number | string; vector: number[]; payload: Record<string, Value> }
export interface VCollection { name: string; dimension: number; distance: string; points: VPoint[] }
export interface VectorDb { collections: Map<string, VCollection> }

export type Dataset =
  | { type: 'sql'; db: SqlDb }
  | { type: 'mongo'; db: MongoDb }
  | { type: 'redis'; db: RedisDb }
  | { type: 'vector'; db: VectorDb };

export function rowsOf(t: MTable): Row[] {
  if (t.rows) return t.rows;
  const rows = t.gen ? t.gen() : [];
  t.rows = rows;
  return rows;
}
export const rowCount = (t: MTable): number => (t.rows ? t.rows.length : t.count);
