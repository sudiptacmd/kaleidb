// Value helpers shared by the SQL engine and the grid helpers: comparison, literals, coercion, errors.
import { BackendError } from '../types';
import type { ColumnInfo, Value } from '../types';
import type { Dialect } from './model';

const NUMERIC = /^-?\d+(\.\d+)?$/;
const INTEGER = /^-?\d+$/;

export const isObj = (v: Value): v is { [k: string]: Value } => typeof v === 'object' && v !== null && !Array.isArray(v);

/** Total-ish ordering for non-null values (numeric strings compare numerically, big ints exactly). */
export function cmp(a: Value, b: Value): number {
  if (typeof a === 'number' && typeof b === 'number') return a - b;
  if (typeof a === 'boolean' || typeof b === 'boolean') return Number(toNum(a)) - Number(toNum(b));
  const an = typeof a === 'number' || (typeof a === 'string' && NUMERIC.test(a));
  const bn = typeof b === 'number' || (typeof b === 'string' && NUMERIC.test(b));
  if (an && bn) {
    if (typeof a === 'string' && typeof b === 'string' && INTEGER.test(a) && INTEGER.test(b) && (a.length > 15 || b.length > 15)) {
      const x = BigInt(a), y = BigInt(b);
      return x < y ? -1 : x > y ? 1 : 0;
    }
    return Number(a) - Number(b);
  }
  if (typeof a === 'string' && typeof b === 'string') return a < b ? -1 : a > b ? 1 : 0;
  const sa = typeof a === 'string' ? a : JSON.stringify(a), sb = typeof b === 'string' ? b : JSON.stringify(b);
  return sa < sb ? -1 : sa > sb ? 1 : 0;
}
export const eq = (a: Value, b: Value): boolean => cmp(a, b) === 0;

export function toNum(v: Value): number {
  if (typeof v === 'number') return v;
  if (typeof v === 'boolean') return v ? 1 : 0;
  if (typeof v === 'string' && v.trim() !== '' && !isNaN(Number(v))) return Number(v);
  throw new BackendError('query', `invalid input syntax for type numeric: ${JSON.stringify(v)}`);
}

export function quoteIdent(d: Dialect, name: string): string {
  return d === 'mysql' ? '`' + name.replace(/`/g, '``') + '`' : '"' + name.replace(/"/g, '""') + '"';
}

export function sqlLit(v: Value): string {
  if (v === null || v === undefined) return 'NULL';
  if (typeof v === 'number') return String(v);
  if (typeof v === 'boolean') return v ? 'TRUE' : 'FALSE';
  if (typeof v === 'string') return "'" + v.replace(/'/g, "''") + "'";
  return "'" + JSON.stringify(v).replace(/'/g, "''") + "'";
}

export const PG_ENUMS: Record<string, string[]> = {
  plan_tier: ['free', 'pro', 'team', 'enterprise'],
  order_status: ['pending', 'paid', 'shipped', 'refunded', 'cancelled'],
};

export function unsupported(what?: string): BackendError {
  return new BackendError('query', `The demo engine only understands simple SELECT, INSERT, UPDATE and DELETE statements${what ? ` (${what} is not supported)` : ''}. Connect a real database for full SQL.`);
}

export const errNoTable = (d: Dialect, name: string, schema?: string): BackendError =>
  new BackendError('query', d === 'postgres' ? `relation "${schema ? schema + '.' : ''}${name}" does not exist` : d === 'mysql' ? `Table '${schema ?? 'shop'}.${name}' doesn't exist` : `no such table: ${name}`);
export const errNoColumn = (d: Dialect, name: string): BackendError =>
  new BackendError('query', d === 'postgres' ? `column "${name}" does not exist` : d === 'mysql' ? `Unknown column '${name}' in 'field list'` : `no such column: ${name}`);

/** Convert an incoming value to the storage representation of a column. */
export function coerce(d: Dialect, col: ColumnInfo, v: Value): Value {
  if (v === null) return null;
  const t = col.dataType.toLowerCase();
  const bad = (): never => { throw new BackendError('query', d === 'mysql' ? `Incorrect value: '${String(v)}' for column '${col.name}' at row 1` : `invalid input syntax for type ${t.replace(/\(.*/, '')}: ${JSON.stringify(String(v))}`); };
  if (/^(numeric|decimal)/.test(t)) {
    const n = typeof v === 'number' ? v : typeof v === 'string' && v.trim() !== '' ? Number(v) : NaN;
    if (isNaN(n)) bad();
    const m = /,\s*(\d+)\)/.exec(t);
    return n.toFixed(m ? Number(m[1]) : 2);
  }
  if (/^(int|integer|smallint|bigint|tinyint|serial)/.test(t) || t === 'integer') {
    if (typeof v === 'boolean') return v ? 1 : 0;
    if (typeof v === 'string' && INTEGER.test(v) && v.length > 15) return v;
    const n = typeof v === 'number' ? v : typeof v === 'string' && v.trim() !== '' ? Number(v) : NaN;
    if (isNaN(n)) bad();
    return Math.trunc(n);
  }
  if (t === 'boolean' || t === 'bool') {
    if (typeof v === 'boolean') return v;
    if (typeof v === 'number') return v !== 0;
    if (typeof v === 'string' && /^(true|t|yes|y|1)$/i.test(v)) return true;
    if (typeof v === 'string' && /^(false|f|no|n|0)$/i.test(v)) return false;
    return bad();
  }
  if (t.startsWith('json')) {
    if (typeof v === 'string') { try { return JSON.parse(v) as Value; } catch { return bad(); } }
    return v;
  }
  const allowed = PG_ENUMS[t] ?? (/^enum\(/.test(t) ? [...col.dataType.matchAll(/'([^']*)'/g)].map((m) => m[1]) : null);
  if (allowed) {
    if (typeof v !== 'string' || !allowed.includes(v)) {
      throw new BackendError('query', d === 'mysql' ? `Data truncated for column '${col.name}' at row 1` : `invalid input value for enum ${t}: ${JSON.stringify(String(v))}`);
    }
    return v;
  }
  if (typeof v === 'object') return JSON.stringify(v);
  return typeof v === 'string' ? v : String(v);
}
