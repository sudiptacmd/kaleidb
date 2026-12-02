import type { ColumnInfo, DbKind, TableInfo } from '../api';
import { PARADIGM } from '../api';
import { qualifiedTable, quoteIdent, sqlString } from './sqlutil';

export type Agg = '' | 'COUNT' | 'COUNT DISTINCT' | 'SUM' | 'AVG' | 'MIN' | 'MAX';
export const AGGS: Agg[] = ['', 'COUNT', 'COUNT DISTINCT', 'SUM', 'AVG', 'MIN', 'MAX'];

export type BOp = 'eq' | 'neq' | 'gt' | 'gte' | 'lt' | 'lte' | 'contains' | 'starts_with' | 'ends_with' | 'in' | 'is_null' | 'not_null';
export const OPS: { id: BOp; label: string; noValue?: boolean }[] = [
  { id: 'eq', label: '=' }, { id: 'neq', label: '≠' }, { id: 'gt', label: '>' }, { id: 'gte', label: '≥' },
  { id: 'lt', label: '<' }, { id: 'lte', label: '≤' }, { id: 'contains', label: 'contains' },
  { id: 'starts_with', label: 'starts with' }, { id: 'ends_with', label: 'ends with' }, { id: 'in', label: 'is one of' },
  { id: 'is_null', label: 'is empty', noValue: true }, { id: 'not_null', label: 'is not empty', noValue: true },
];

export interface BFilter { id: string; col: string; op: BOp; value: string }
export interface BJoin { id: string; table: string; kind: 'INNER' | 'LEFT'; left: string; right: string }
export interface BSort { col: string; dir: 'asc' | 'desc' }

/** Columns are keyed "table.column" so joins stay unambiguous. */
export interface BuilderState {
  table: string;
  selected: Record<string, Agg>;
  groupBy: string[];
  filters: BFilter[];
  match: 'AND' | 'OR';
  joins: BJoin[];
  orderBy: BSort[];
  limit: number | null;
  distinct: boolean;
}

export const emptyBuilder = (): BuilderState => ({
  table: '', selected: {}, groupBy: [], filters: [], match: 'AND', joins: [], orderBy: [], limit: 100, distinct: false,
});

const NUMERIC = /int|numeric|decimal|float|double|real|number|serial|money/i;
export const isNumeric = (c?: ColumnInfo) => !!c && NUMERIC.test(c.dataType);
export const colKey = (table: string, col: string) => table + '.' + col;
export const splitKey = (k: string): [string, string] => { const i = k.indexOf('.'); return [k.slice(0, i), k.slice(i + 1)]; };

export interface JoinSuggestion { table: string; left: string; right: string; label: string }

const tname = (t: TableInfo) => t.path[t.path.length - 1];

/** Joins reachable from the tables already in the query, via foreign keys in either direction. */
export function suggestJoins(tables: TableInfo[], st: BuilderState): JoinSuggestion[] {
  if (!st.table) return [];
  const inQuery = new Set([st.table, ...st.joins.map((j) => j.table)]);
  const byName = new Map(tables.map((t) => [tname(t), t]));
  const out: JoinSuggestion[] = [];
  const seen = new Set<string>();
  const add = (table: string, left: string, right: string) => {
    const label = `${table} on ${left} = ${right}`;
    if (seen.has(label) || inQuery.has(table)) return;
    seen.add(label);
    out.push({ table, left, right, label });
  };
  for (const name of inQuery) {
    const tb = byName.get(name);
    if (!tb) continue;
    for (const c of tb.columns) {
      if (c.foreignKey) add(c.foreignKey.path[c.foreignKey.path.length - 1], colKey(name, c.name), colKey(c.foreignKey.path[c.foreignKey.path.length - 1], c.foreignKey.column));
    }
  }
  for (const tb of tables) {
    if (inQuery.has(tname(tb))) continue;
    for (const c of tb.columns) {
      const target = c.foreignKey?.path[c.foreignKey.path.length - 1];
      if (c.foreignKey && target && inQuery.has(target)) add(tname(tb), colKey(target, c.foreignKey.column), colKey(tname(tb), c.name));
    }
  }
  return out;
}

export function columnsOf(tables: TableInfo[], st: BuilderState): { table: string; cols: ColumnInfo[] }[] {
  const names = [st.table, ...st.joins.map((j) => j.table)].filter(Boolean);
  return names.map((n) => ({ table: n, cols: tables.find((t) => tname(t) === n)?.columns ?? [] }));
}

function findCol(tables: TableInfo[], key: string): ColumnInfo | undefined {
  const [t, c] = splitKey(key);
  return tables.find((x) => tname(x) === t)?.columns.find((x) => x.name === c);
}

function literal(v: string, col?: ColumnInfo): string {
  const s = v.trim();
  if (isNumeric(col) && /^-?\d+(\.\d+)?$/.test(s)) return s;
  if (/^(true|false)$/i.test(s) && /bool/i.test(col?.dataType ?? '')) return s.toUpperCase();
  return sqlString(v);
}

export function builderIsReady(st: BuilderState): boolean {
  return !!st.table;
}

export function buildSql(kind: DbKind | undefined, schema: string, tables: TableInfo[], st: BuilderState): string {
  if (!st.table) return '';
  const q = (n: string) => quoteIdent(kind, n);
  const colRef = (key: string) => { const [t, c] = splitKey(key); return `${q(t)}.${q(c)}`; };
  const multi = st.joins.length > 0;
  const ref = (key: string) => (multi ? colRef(key) : q(splitKey(key)[1]));

  const sel = Object.entries(st.selected);
  const aggs = sel.filter(([, a]) => a);
  const hasAgg = aggs.length > 0;
  const items: string[] = sel.map(([key, agg]) => {
    const r = ref(key);
    if (!agg) return r;
    const alias = q(`${agg === 'COUNT DISTINCT' ? 'count_distinct' : agg.toLowerCase()}_${splitKey(key)[1]}`);
    const fn = agg === 'COUNT DISTINCT' ? `COUNT(DISTINCT ${r})` : `${agg}(${r})`;
    return `${fn} AS ${alias}`;
  });
  if (!items.length) items.push(multi ? `${q(st.table)}.*` : '*');

  const lines: string[] = [];
  const top = kind === 'mssql' && st.limit ? `TOP ${st.limit} ` : '';
  lines.push(`SELECT ${top}${st.distinct ? 'DISTINCT ' : ''}${items.join(', ')}`);
  lines.push(`FROM ${qualifiedTable(kind, schema, st.table)}`);
  for (const j of st.joins) {
    lines.push(`${j.kind === 'LEFT' ? 'LEFT JOIN' : 'JOIN'} ${qualifiedTable(kind, schema, j.table)} ON ${colRef(j.left)} = ${colRef(j.right)}`);
  }
  const conds = st.filters.filter((f) => f.col && (OPS.find((o) => o.id === f.op)?.noValue || f.value.trim() !== '')).map((f) => {
    const r = ref(f.col), col = findCol(tables, f.col), v = f.value;
    switch (f.op) {
      case 'eq': return `${r} = ${literal(v, col)}`;
      case 'neq': return `${r} <> ${literal(v, col)}`;
      case 'gt': return `${r} > ${literal(v, col)}`;
      case 'gte': return `${r} >= ${literal(v, col)}`;
      case 'lt': return `${r} < ${literal(v, col)}`;
      case 'lte': return `${r} <= ${literal(v, col)}`;
      case 'contains': return `${r} ${kind === 'postgres' ? 'ILIKE' : 'LIKE'} ${sqlString('%' + v + '%')}`;
      case 'starts_with': return `${r} ${kind === 'postgres' ? 'ILIKE' : 'LIKE'} ${sqlString(v + '%')}`;
      case 'ends_with': return `${r} ${kind === 'postgres' ? 'ILIKE' : 'LIKE'} ${sqlString('%' + v)}`;
      case 'in': return `${r} IN (${v.split(',').map((x) => literal(x.trim(), col)).join(', ')})`;
      case 'is_null': return `${r} IS NULL`;
      case 'not_null': return `${r} IS NOT NULL`;
    }
  });
  if (conds.length) lines.push(`WHERE ${conds.join(`\n  ${st.match} `)}`);
  const group = new Set<string>(st.groupBy);
  if (hasAgg) for (const [k, a] of sel) if (!a) group.add(k);
  if (group.size) lines.push(`GROUP BY ${[...group].map(ref).join(', ')}`);
  if (st.orderBy.length) lines.push(`ORDER BY ${st.orderBy.map((o) => ref(o.col) + (o.dir === 'desc' ? ' DESC' : '')).join(', ')}`);
  if (st.limit && kind !== 'mssql') lines.push(`LIMIT ${st.limit}`);
  return lines.join('\n');
}

// ---------- MongoDB ----------

export function buildMongo(tables: TableInfo[], st: BuilderState): string {
  if (!st.table) return '';
  const jv = (v: string, col?: ColumnInfo) => {
    const s = v.trim();
    if (isNumeric(col) && /^-?\d+(\.\d+)?$/.test(s)) return s;
    if (/^(true|false|null)$/.test(s)) return s;
    return JSON.stringify(v);
  };
  const field = (key: string) => splitKey(key)[1];
  const conds = st.filters.filter((f) => f.col && (OPS.find((o) => o.id === f.op)?.noValue || f.value.trim() !== '')).map((f) => {
    const col = findCol(tables, f.col), n = JSON.stringify(field(f.col)), v = f.value;
    const rx = (s: string, a = '', b = '') => `{ $regex: ${JSON.stringify(a + s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + b)}, $options: "i" }`;
    switch (f.op) {
      case 'eq': return `${n}: ${jv(v, col)}`;
      case 'neq': return `${n}: { $ne: ${jv(v, col)} }`;
      case 'gt': return `${n}: { $gt: ${jv(v, col)} }`;
      case 'gte': return `${n}: { $gte: ${jv(v, col)} }`;
      case 'lt': return `${n}: { $lt: ${jv(v, col)} }`;
      case 'lte': return `${n}: { $lte: ${jv(v, col)} }`;
      case 'contains': return `${n}: ${rx(v)}`;
      case 'starts_with': return `${n}: ${rx(v, '^')}`;
      case 'ends_with': return `${n}: ${rx(v, '', '$')}`;
      case 'in': return `${n}: { $in: [${v.split(',').map((x) => jv(x.trim(), col)).join(', ')}] }`;
      case 'is_null': return `${n}: null`;
      case 'not_null': return `${n}: { $ne: null }`;
    }
  });
  const filter = !conds.length ? '{}' : st.match === 'OR' ? `{ $or: [${conds.map((c) => `{ ${c} }`).join(', ')}] }` : `{ ${conds.join(', ')} }`;
  const sel = Object.entries(st.selected);
  const aggs = sel.filter(([, a]) => a);
  const sort = st.orderBy.length ? `{ ${st.orderBy.map((o) => `${JSON.stringify(field(o.col))}: ${o.dir === 'desc' ? -1 : 1}`).join(', ')} }` : '';
  const coll = /^[A-Za-z_$][\w$]*$/.test(st.table) ? `db.${st.table}` : `db.getCollection(${JSON.stringify(st.table)})`;
  if (aggs.length || st.groupBy.length) {
    const keys = [...new Set([...st.groupBy, ...sel.filter(([, a]) => !a).map(([k]) => k)])];
    const id = !keys.length ? 'null' : keys.length === 1 ? `"$${field(keys[0])}"` : `{ ${keys.map((k) => `${field(k)}: "$${field(k)}"`).join(', ')} }`;
    const acc = aggs.map(([k, a]) => {
      const f = field(k), name = `${a === 'COUNT DISTINCT' ? 'count_distinct' : a.toLowerCase()}_${f}`;
      if (a === 'COUNT') return `${name}: { $sum: 1 }`;
      if (a === 'COUNT DISTINCT') return `${name}: { $addToSet: "$${f}" }`;
      return `${name}: { $${a.toLowerCase()}: "$${f}" }`;
    });
    const stages = [`{ $match: ${filter} }`, `{ $group: { _id: ${id}${acc.length ? ', ' + acc.join(', ') : ', count: { $sum: 1 }'} } }`];
    if (st.orderBy.length) {
      const outName = (k: string) => {
        const a = st.selected[k];
        if (a) return `${a === 'COUNT DISTINCT' ? 'count_distinct' : a.toLowerCase()}_${field(k)}`;
        return keys.length === 1 ? '_id' : `_id.${field(k)}`;
      };
      stages.push(`{ $sort: { ${st.orderBy.map((o) => `${JSON.stringify(outName(o.col))}: ${o.dir === 'desc' ? -1 : 1}`).join(', ')} } }`);
    }
    if (st.limit) stages.push(`{ $limit: ${st.limit} }`);
    return `${coll}.aggregate([\n  ${stages.join(',\n  ')}\n])`;
  }
  const proj = sel.length ? `{ ${sel.map(([k]) => `${JSON.stringify(field(k))}: 1`).join(', ')} }` : '';
  let s = `${coll}.find(${filter}${proj ? ', ' + proj : ''})`;
  if (sort) s += `.sort(${sort})`;
  if (st.limit) s += `.limit(${st.limit})`;
  return s;
}

export const builderSupported = (kind: DbKind | undefined) => !!kind && (PARADIGM[kind] === 'sql' || PARADIGM[kind] === 'document');

export function generate(kind: DbKind | undefined, schema: string, tables: TableInfo[], st: BuilderState): string {
  return kind && PARADIGM[kind] === 'document' ? buildMongo(tables, st) : buildSql(kind, schema, tables, st);
}
