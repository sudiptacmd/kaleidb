import { PARADIGM, type DbKind, type TableInfo } from '../api';
import { qualifiedTable, quoteIdent } from './sqlutil';

export interface Starter { title: string; hint: string; query: string }

const tname = (t: TableInfo) => t.path[t.path.length - 1];

/** Three safe, read-only queries drawn from the connection's own schema. */
export function starterQueries(kind: DbKind, tables: TableInfo[] | null, context: string): Starter[] {
  const p = PARADIGM[kind];
  if (kind === 'redis') {
    return [
      { title: 'Scan some keys', hint: 'First 20 keys', query: 'SCAN 0 COUNT 20' },
      { title: 'Count keys', hint: 'Keys in this database', query: 'DBSIZE' },
      { title: 'Keyspace overview', hint: 'Keys and expiries per database', query: 'INFO keyspace' },
    ];
  }
  if (!tables?.length) return [];
  const biggest = [...tables].sort((a, b) => (b.rowEstimate ?? 0) - (a.rowEstimate ?? 0))[0];
  const timeCol = (t: TableInfo) => t.columns.find((c) => /(created|updated|inserted|placed|ordered|started|logged)(_at|_on|_time)?$|timestamp|^date$/i.test(c.name))?.name;
  const recent = tables.find((t) => /^users?$/i.test(tname(t))) ?? tables.find((t) => timeCol(t)) ?? tables[0];
  if (p === 'document') {
    return [
      { title: `Browse ${tname(biggest)}`, hint: 'First 20 documents', query: `db.${tname(biggest)}.find({}).limit(20)` },
      { title: `Count ${tname(recent)}`, hint: 'Documents in the collection', query: `db.${tname(recent)}.countDocuments({})` },
      { title: `Sample ${tname(biggest)}`, hint: 'Five random documents', query: `db.${tname(biggest)}.aggregate([\n  { $sample: { size: 5 } }\n])` },
    ];
  }
  if (p !== 'sql') return [];
  const ref = (t: TableInfo) => qualifiedTable(kind, context, tname(t));
  const order = timeCol(recent);
  const counts = tables.filter((t) => t.kind === 'table').slice(0, 8);
  return [
    {
      title: `Largest table: ${tname(biggest)}`, hint: biggest.rowEstimate != null ? `About ${biggest.rowEstimate.toLocaleString()} rows, first 100 shown` : 'First 100 rows',
      query: `SELECT *\nFROM ${ref(biggest)}\nLIMIT 100;`,
    },
    {
      title: `Recent rows in ${tname(recent)}`, hint: order ? `Newest first by ${order}` : 'First 50 rows',
      query: `SELECT *\nFROM ${ref(recent)}\n${order ? `ORDER BY ${quoteIdent(kind, order)} DESC\n` : ''}LIMIT 50;`,
    },
    {
      title: 'Row counts', hint: `Exact counts for ${counts.length} table${counts.length === 1 ? '' : 's'}`,
      query: counts.map((t) => `SELECT '${tname(t).replace(/'/g, "''")}' AS table_name, COUNT(*) AS row_count FROM ${ref(t)}`).join('\nUNION ALL\n') + '\nORDER BY row_count DESC;',
    },
  ];
}
