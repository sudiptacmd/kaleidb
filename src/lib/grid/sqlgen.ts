// Dialect-aware SQL text generation for export, "Open in query" and copy-as-SQL.
import type { DbKind, Filter, Sort, Value } from '../api';
import { isObj } from './format';

export function quoteIdent(name: string, kind?: DbKind): string {
  if (kind === 'mysql' || kind === 'mariadb') return '`' + name.replace(/`/g, '``') + '`';
  if (kind === 'mssql') return '[' + name.replace(/]/g, ']]') + ']';
  return '"' + name.replace(/"/g, '""') + '"';
}

export function qualified(path: string[] | undefined, kind?: DbKind): string {
  return (path ?? ['table']).map((p) => quoteIdent(p, kind)).join('.');
}

function b64ToHex(b64: string): string {
  try {
    const bin = atob(b64);
    let h = '';
    for (let i = 0; i < bin.length; i++) h += bin.charCodeAt(i).toString(16).padStart(2, '0');
    return h;
  } catch { return ''; }
}

export function sqlLiteral(v: Value | undefined, kind?: DbKind): string {
  if (v === undefined) return 'DEFAULT';
  if (v === null) return 'NULL';
  if (typeof v === 'number') return Number.isFinite(v) ? String(v) : 'NULL';
  if (typeof v === 'boolean') return kind === 'mssql' || kind === 'sqlite' ? (v ? '1' : '0') : v ? 'TRUE' : 'FALSE';
  const str = (s: string) => {
    let o = s.replace(/'/g, "''");
    if (kind === 'mysql' || kind === 'mariadb') o = o.replace(/\\/g, '\\\\');
    return (kind === 'mssql' && /[^\x00-\x7f]/.test(s) ? 'N' : '') + "'" + o + "'";
  };
  if (typeof v === 'string') return str(v);
  if (isObj(v) && '$binary' in v && typeof v.$binary === 'string') {
    const hex = b64ToHex(v.$binary);
    if (kind === 'postgres') return `'\\x${hex}'::bytea`;
    if (kind === 'mssql') return '0x' + hex;
    return `X'${hex}'`;
  }
  if (isObj(v) && '$oid' in v) return str(String(v.$oid));
  return str(JSON.stringify(v));
}

const OPS: Record<string, string> = { eq: '=', neq: '<>', gt: '>', gte: '>=', lt: '<', lte: '<=' };

export function filterToSql(f: Filter, kind?: DbKind): string {
  if (f.op === 'raw') return `(${String(f.value ?? '')})`;
  const c = quoteIdent(f.column, kind);
  const v = f.value as Value;
  const like = (pre: string, post: string) => {
    const esc = String(v ?? '').replace(/[\\%_]/g, (m) => '\\' + m);
    const op = kind === 'postgres' ? 'ILIKE' : 'LIKE';
    return `${c} ${op} ${sqlLiteral(pre + esc + post, kind)} ESCAPE '\\'`;
  };
  switch (f.op) {
    case 'is_null': return `${c} IS NULL`;
    case 'not_null': return `${c} IS NOT NULL`;
    case 'contains': return like('%', '%');
    case 'starts_with': return like('', '%');
    case 'ends_with': return like('%', '');
    case 'in': return `${c} IN (${(Array.isArray(v) ? v : [v]).map((x) => sqlLiteral(x, kind)).join(', ')})`;
    case 'eq': return v === null ? `${c} IS NULL` : `${c} = ${sqlLiteral(v, kind)}`;
    case 'neq': return v === null ? `${c} IS NOT NULL` : `${c} <> ${sqlLiteral(v, kind)}`;
    default: return `${c} ${OPS[f.op] ?? '='} ${sqlLiteral(v, kind)}`;
  }
}

export function selectSql(opts: { path: string[]; kind?: DbKind; filters?: Filter[]; sort?: Sort[]; limit?: number }): string {
  const { path, kind, filters = [], sort = [], limit } = opts;
  let s = `SELECT *\nFROM ${qualified(path, kind)}`;
  if (filters.length) s += `\nWHERE ${filters.map((f) => filterToSql(f, kind)).join('\n  AND ')}`;
  if (sort.length) s += `\nORDER BY ${sort.map((o) => `${quoteIdent(o.column, kind)} ${o.dir.toUpperCase()}`).join(', ')}`;
  if (limit) s += kind === 'mssql' ? '' : `\nLIMIT ${limit}`;
  return s + ';';
}
