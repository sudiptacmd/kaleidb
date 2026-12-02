// Schema browsing, grid paging and grid edits for the SQL datasets.
import { BackendError } from '../types';
import type { ApplyResult, BrowseRequest, BrowseResult, Filter, ObjectPath, RowChange, SchemaNode, TableInfo, Value } from '../types';
import type { Dialect, MTable, Row, SqlDb } from './model';
import { rowCount } from './model';
import { buildRow, checkRow, compileRawWhere, findTable, tableRows } from './sql';
import { cmp, coerce, eq, errNoColumn, errNoTable, quoteIdent, sqlLit } from './sqlval';

const fmtCount = (n: number): string => n.toLocaleString('en-US');

/** [schema, table] (or [table] for flat dialects) -> table. */
export function tableAt(db: SqlDb, path: ObjectPath): MTable {
  const [a, b] = db.flat ? [undefined, path[0]] : [path[0], path[1]];
  if (!b) throw new BackendError('not_found', 'Not a table path');
  const t = findTable(db, a, b);
  if (!t) throw errNoTable(db.dialect, b, a);
  return t;
}
const pathOf = (db: SqlDb, t: MTable): ObjectPath => (db.flat ? [t.name] : [t.schema, t.name]);

export function ddlFor(db: SqlDb, t: MTable): string {
  const d = db.dialect;
  const q = (n: string): string => (d === 'mysql' ? '`' + n + '`' : /^[a-z_][a-z0-9_]*$/.test(n) ? n : '"' + n + '"');
  const qual = d === 'postgres' ? `${t.schema}.${t.name}` : q(t.name);
  if (t.viewQuery) return `CREATE ${t.kind === 'materialized_view' ? 'MATERIALIZED VIEW' : 'VIEW'} ${qual} AS\n  ${t.viewQuery};`;
  const lines = t.columns.map((c) => {
    let s = `  ${q(c.name)} ${c.dataType}`;
    if (!c.nullable) s += ' NOT NULL';
    if (t.serial === c.name) { if (d === 'mysql') s += ' AUTO_INCREMENT'; else if (d === 'sqlite') s = `  ${q(c.name)} INTEGER PRIMARY KEY AUTOINCREMENT`; else s += ` DEFAULT ${c.defaultValue}`; }
    else if (c.defaultValue != null) s += ` DEFAULT ${c.defaultValue}`;
    return s;
  });
  const pk = t.columns.filter((c) => c.isPrimaryKey).map((c) => q(c.name));
  if (pk.length && !(d === 'sqlite' && t.serial && pk.length === 1)) lines.push(`  PRIMARY KEY (${pk.join(', ')})`);
  for (const c of t.columns) if (c.foreignKey) {
    const ref = c.foreignKey.path;
    const refName = d === 'postgres' ? ref.join('.') : q(ref[ref.length - 1]);
    lines.push(`  CONSTRAINT ${t.name}_${c.name}_fkey FOREIGN KEY (${q(c.name)}) REFERENCES ${refName} (${q(c.foreignKey.column)})`);
  }
  let out = `CREATE TABLE ${qual} (\n${lines.join(',\n')}\n)${d === 'mysql' ? ' ENGINE=InnoDB DEFAULT CHARSET=utf8mb4' : ''};`;
  for (const ix of t.indexes) if (!ix.primary) out += `\n\nCREATE ${ix.unique ? 'UNIQUE ' : ''}INDEX ${ix.name} ON ${qual}${d === 'postgres' ? ' USING btree' : ''} (${ix.columns.map(q).join(', ')});`;
  return out;
}

export function infoOf(db: SqlDb, t: MTable): TableInfo {
  return {
    path: pathOf(db, t), kind: t.kind, columns: t.columns, indexes: t.indexes,
    primaryKey: t.columns.filter((c) => c.isPrimaryKey).map((c) => c.name),
    rowEstimate: rowCount(t), ddl: ddlFor(db, t),
  };
}

export function sqlListChildren(db: SqlDb, path: ObjectPath): SchemaNode[] {
  if (db.flat) {
    if (path.length === 0) return (db.schemas.get('main') ?? []).map((t) => ({ name: t.name, kind: t.kind, path: [t.name], hasChildren: true, detail: `${fmtCount(rowCount(t))} rows` }));
    const t = tableAt(db, path);
    return t.columns.map((c) => ({ name: c.name, kind: 'column', path: [...path, c.name], hasChildren: false, detail: c.dataType, subtype: c.dataType }));
  }
  const top = db.dialect === 'mysql' ? 'database' : 'schema';
  if (path.length === 0) return [...db.schemas.entries()].map(([name, ts]) => ({ name, kind: top, path: [name], hasChildren: true, detail: `${ts.length} tables` }));
  if (path.length === 1) {
    const list = [...db.schemas.entries()].find(([k]) => k.toLowerCase() === path[0].toLowerCase())?.[1];
    if (!list) throw new BackendError('not_found', `Unknown ${top} "${path[0]}"`);
    return list.map((t) => ({ name: t.name, kind: t.kind, path: [t.schema, t.name], hasChildren: true, detail: `${fmtCount(rowCount(t))} rows` }));
  }
  const t = tableAt(db, path);
  return t.columns.map((c) => ({ name: c.name, kind: 'column', path: [...path.slice(0, 2), c.name], hasChildren: false, detail: c.dataType, subtype: c.dataType }));
}

export const sqlDescribe = (db: SqlDb, path: ObjectPath): TableInfo => infoOf(db, tableAt(db, path.slice(0, db.flat ? 1 : 2)));

export function sqlDescribeSchema(db: SqlDb, path: ObjectPath): TableInfo[] {
  const list = db.flat ? db.schemas.get('main') : [...db.schemas.entries()].find(([k]) => k.toLowerCase() === (path[0] ?? db.defaultSchema).toLowerCase())?.[1];
  if (!list) throw new BackendError('not_found', `Unknown schema "${path[0]}"`);
  return list.map((t) => infoOf(db, t));
}

// ---------------------------------------------------------------------------------------------
function predicate(db: SqlDb, t: MTable, f: Filter): (row: Row) => boolean {
  if (f.op === 'raw') return compileRawWhere(db, t, String(f.value ?? 'TRUE'));
  const i = t.columns.findIndex((c) => c.name === f.column);
  if (i < 0) throw errNoColumn(db.dialect, f.column);
  const str = (v: Value): string => (typeof v === 'string' ? v : JSON.stringify(v)).toLowerCase();
  const val = f.value ?? null;
  switch (f.op) {
    case 'eq': return (r) => r[i] !== null && val !== null && eq(r[i], val);
    case 'neq': return (r) => r[i] === null || val === null || !eq(r[i], val);
    case 'gt': return (r) => r[i] !== null && val !== null && cmp(r[i], val) > 0;
    case 'gte': return (r) => r[i] !== null && val !== null && cmp(r[i], val) >= 0;
    case 'lt': return (r) => r[i] !== null && val !== null && cmp(r[i], val) < 0;
    case 'lte': return (r) => r[i] !== null && val !== null && cmp(r[i], val) <= 0;
    case 'contains': { const n = str(val); return (r) => r[i] !== null && str(r[i]).includes(n); }
    case 'starts_with': { const n = str(val); return (r) => r[i] !== null && str(r[i]).startsWith(n); }
    case 'ends_with': { const n = str(val); return (r) => r[i] !== null && str(r[i]).endsWith(n); }
    case 'is_null': return (r) => r[i] === null;
    case 'not_null': return (r) => r[i] !== null;
    case 'in': { const list = Array.isArray(val) ? val : String(val).split(',').map((s) => s.trim()); return (r) => r[i] !== null && list.some((x) => eq(r[i], x)); }
  }
}

function whereText(d: Dialect, f: Filter): string {
  const c = quoteIdent(d, f.column), v = f.value ?? null;
  const like = (p: string): string => `${c} ${d === 'postgres' ? 'ILIKE' : 'LIKE'} ${sqlLit(p)}`;
  switch (f.op) {
    case 'eq': return `${c} = ${sqlLit(v)}`;
    case 'neq': return `${c} <> ${sqlLit(v)}`;
    case 'gt': return `${c} > ${sqlLit(v)}`;
    case 'gte': return `${c} >= ${sqlLit(v)}`;
    case 'lt': return `${c} < ${sqlLit(v)}`;
    case 'lte': return `${c} <= ${sqlLit(v)}`;
    case 'contains': return like(`%${String(v)}%`);
    case 'starts_with': return like(`${String(v)}%`);
    case 'ends_with': return like(`%${String(v)}`);
    case 'is_null': return `${c} IS NULL`;
    case 'not_null': return `${c} IS NOT NULL`;
    case 'in': return `${c} IN (${(Array.isArray(v) ? v : [v]).map(sqlLit).join(', ')})`;
    case 'raw': return `(${String(v)})`;
  }
}

export function qualified(db: SqlDb, t: MTable): string {
  const d = db.dialect;
  return db.flat ? quoteIdent(d, t.name) : `${quoteIdent(d, t.schema)}.${quoteIdent(d, t.name)}`;
}

export function sqlFetchRows(db: SqlDb, path: ObjectPath, req: BrowseRequest): BrowseResult {
  const t0 = performance.now();
  const t = tableAt(db, path);
  let rows = tableRows(db, t);
  if (req.filters.length) { const preds = req.filters.map((f) => predicate(db, t, f)); rows = rows.filter((r) => preds.every((p) => p(r))); }
  if (req.sort.length) {
    const keys = req.sort.map((s) => { const i = t.columns.findIndex((c) => c.name === s.column); if (i < 0) throw errNoColumn(db.dialect, s.column); return { i, desc: s.dir === 'desc' }; });
    rows = rows.slice().sort((a, b) => {
      for (const k of keys) {
        const x = a[k.i], y = b[k.i];
        if (x === null || y === null) { if (x === y) continue; return (x === null ? 1 : -1) * (k.desc ? -1 : 1); }
        const c = cmp(x, y); if (c) return k.desc ? -c : c;
      }
      return 0;
    });
  }
  const page = rows.slice(req.offset, req.offset + req.limit).map((r) => r.slice());
  const d = db.dialect;
  let stmt = `SELECT * FROM ${qualified(db, t)}`;
  if (req.filters.length) stmt += ` WHERE ${req.filters.map((f) => whereText(d, f)).join(' AND ')}`;
  if (req.sort.length) stmt += ` ORDER BY ${req.sort.map((s) => `${quoteIdent(d, s.column)} ${s.dir.toUpperCase()}`).join(', ')}`;
  stmt += ` LIMIT ${req.limit} OFFSET ${req.offset}`;
  return {
    columns: t.columns.map((c) => ({ name: c.name, dataType: c.dataType })), rows: page, totalRows: rows.length,
    durationMs: Math.round((performance.now() - t0) * 10) / 10, truncated: req.offset + req.limit < rows.length, statement: stmt,
  };
}

export function sqlApplyChanges(db: SqlDb, path: ObjectPath, changes: RowChange[], dryRun: boolean): ApplyResult {
  const t = tableAt(db, path);
  if (t.kind !== 'table') throw new BackendError('unsupported', 'Views cannot be edited');
  const d = db.dialect, tn = qualified(db, t);
  const colIdx = (n: string): number => { const i = t.columns.findIndex((c) => c.name === n); if (i < 0) throw errNoColumn(d, n); return i; };
  const where = (key: Record<string, Value>): string => {
    const parts = Object.entries(key).map(([k, v]) => (v === null ? `${quoteIdent(d, k)} IS NULL` : `${quoteIdent(d, k)} = ${sqlLit(v)}`));
    if (!parts.length) throw new BackendError('query', 'A row key is required to update or delete');
    return parts.join(' AND ');
  };
  const statements = changes.map((c) => {
    if (c.type === 'insert') { const ks = Object.keys(c.values); return `INSERT INTO ${tn} (${ks.map((k) => quoteIdent(d, k)).join(', ')}) VALUES (${ks.map((k) => sqlLit(c.values[k])).join(', ')});`; }
    if (c.type === 'update') return `UPDATE ${tn} SET ${Object.entries(c.set).map(([k, v]) => `${quoteIdent(d, k)} = ${sqlLit(v)}`).join(', ')} WHERE ${where(c.key)};`;
    return `DELETE FROM ${tn} WHERE ${where(c.key)};`;
  });
  if (dryRun) { for (const c of changes) { if (c.type !== 'insert') Object.keys(c.key).forEach(colIdx); } return { statements, applied: 0 }; }

  const rows = tableRows(db, t);
  const snapshot = rows.slice(), nextId = t.nextId;
  let applied = 0;
  const matches = (key: Record<string, Value>): number[] => {
    const ks = Object.entries(key).map(([k, v]) => [colIdx(k), v] as const);
    const out: number[] = [];
    rows.forEach((r, i) => { if (ks.every(([ci, v]) => (v === null ? r[ci] === null : r[ci] !== null && eq(r[ci], v)))) out.push(i); });
    return out;
  };
  try {
    for (const c of changes) {
      if (c.type === 'insert') { rows.push(buildRow(db, t, c.values)); applied++; }
      else if (c.type === 'update') {
        for (const i of matches(c.key)) {
          const next = rows[i].slice();
          for (const [k, v] of Object.entries(c.set)) { const ci = colIdx(k); next[ci] = coerce(d, t.columns[ci], v); }
          checkRow(db, t, next, rows[i]);
          rows[i] = next; applied++;
        }
      } else {
        const hit = new Set(matches(c.key));
        const keep = rows.filter((_r, i) => !hit.has(i));
        rows.length = 0; rows.push(...keep); applied += hit.size;
      }
    }
  } catch (err) { rows.length = 0; rows.push(...snapshot); t.nextId = nextId; throw err; }
  return { statements, applied };
}
