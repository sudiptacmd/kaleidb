import type { DbKind, QueryResult, Value } from '../api';

export interface PlanNode {
  label: string;
  detail?: string;
  /** Planner cost (total). */
  cost?: number;
  rows?: number;
  /** ms, when ANALYZE ran. */
  time?: number;
  loops?: number;
  /** Cost or time spent in this node alone. */
  self: number;
  children: PlanNode[];
}

export interface Plan {
  roots: PlanNode[];
  /** 'time' when actual timings exist, else 'cost'. */
  basis: 'cost' | 'time' | 'none';
  total: number;
  planning?: number;
  execution?: number;
}

export const explainSupported = (kind?: DbKind) => !!kind && ['postgres', 'mysql', 'mariadb', 'sqlite', 'duckdb', 'clickhouse', 'mssql'].includes(kind);

export function explainSql(kind: DbKind | undefined, stmt: string, analyze: boolean): string {
  const s = stmt.replace(/;\s*$/, '');
  switch (kind) {
    case 'postgres': return `EXPLAIN (${analyze ? 'ANALYZE, BUFFERS, ' : ''}FORMAT JSON) ${s}`;
    case 'sqlite': return `EXPLAIN QUERY PLAN ${s}`;
    case 'mysql': case 'mariadb': return `${analyze ? 'EXPLAIN ANALYZE' : 'EXPLAIN'} ${s}`;
    default: return `EXPLAIN ${s}`;
  }
}

function finish(roots: PlanNode[], basis: Plan['basis']): Plan {
  let total = 0;
  const walk = (n: PlanNode) => { total += n.self; n.children.forEach(walk); };
  roots.forEach(walk);
  return { roots, basis, total };
}

function fromPgJson(p: any): PlanNode {
  const children: PlanNode[] = (p.Plans ?? []).map(fromPgJson);
  const loops = p['Actual Loops'] ?? 1;
  const time = p['Actual Total Time'] != null ? p['Actual Total Time'] * loops : undefined;
  const cost = p['Total Cost'];
  const childTime = children.reduce((a, c) => a + (c.time ?? 0), 0);
  const childCost = children.reduce((a, c) => a + (c.cost ?? 0), 0);
  const bits = [p['Relation Name'] && `on ${p['Schema'] ? p['Schema'] + '.' : ''}${p['Relation Name']}${p['Alias'] && p['Alias'] !== p['Relation Name'] ? ' ' + p['Alias'] : ''}`,
    p['Index Name'] && `using ${p['Index Name']}`, p['Join Type'] && `${p['Join Type']} join`].filter(Boolean);
  const cond = p['Index Cond'] ?? p['Hash Cond'] ?? p['Merge Cond'] ?? p['Filter'] ?? p['Join Filter'];
  return {
    label: p['Node Type'], detail: [bits.join(' '), cond].filter(Boolean).join(' · ') || undefined,
    cost, rows: p['Actual Rows'] ?? p['Plan Rows'], time, loops,
    self: Math.max(time != null ? time - childTime : (cost ?? 0) - childCost, 0), children,
  };
}

function parseJsonCell(v: Value | undefined): any | null {
  try {
    const j = typeof v === 'string' ? JSON.parse(v) : v;
    return Array.isArray(j) ? j[0] : j;
  } catch { return null; }
}

const PG_LINE = /^(\s*)(?:->\s*)?(.+?)\s+\(cost=([\d.]+)\.\.([\d.]+) rows=(\d+) width=\d+\)(?:\s+\(actual time=([\d.]+)\.\.([\d.]+) rows=(\d+) loops=(\d+)\))?/;

function fromPgText(lines: string[]): Plan | null {
  const stack: { indent: number; node: PlanNode }[] = [];
  const roots: PlanNode[] = [];
  let planning: number | undefined, execution: number | undefined;
  for (const raw of lines) {
    const pm = /Planning Time:\s*([\d.]+)/.exec(raw), em = /Execution Time:\s*([\d.]+)/.exec(raw);
    if (pm) planning = +pm[1];
    if (em) execution = +em[1];
    const m = PG_LINE.exec(raw);
    if (!m) continue;
    const loops = m[9] ? +m[9] : undefined;
    const node: PlanNode = {
      label: m[2], cost: +m[4], rows: m[8] ? +m[8] : +m[5], time: m[7] ? +m[7] * (loops ?? 1) : undefined, loops, self: 0, children: [],
    };
    const indent = m[1].length + (/^\s*->/.test(raw) ? 0 : 0);
    while (stack.length && stack[stack.length - 1].indent >= indent) stack.pop();
    if (stack.length) stack[stack.length - 1].node.children.push(node); else roots.push(node);
    stack.push({ indent, node });
  }
  if (!roots.length) return null;
  const fix = (n: PlanNode) => {
    n.children.forEach(fix);
    n.self = Math.max(n.time != null ? n.time - n.children.reduce((a, c) => a + (c.time ?? 0), 0) : (n.cost ?? 0) - n.children.reduce((a, c) => a + (c.cost ?? 0), 0), 0);
  };
  roots.forEach(fix);
  const p = finish(roots, roots[0].time != null ? 'time' : 'cost');
  p.planning = planning; p.execution = execution;
  return p;
}

/** Returns a tree plan when the result is understood, else null (the caller shows raw text). */
export function parsePlan(kind: DbKind | undefined, res: QueryResult): Plan | null {
  if (!res.rows.length) return null;
  if (kind === 'postgres') {
    const j = parseJsonCell(res.rows[0][0]);
    if (j?.Plan) {
      const root = fromPgJson(j.Plan);
      const p = finish([root], root.time != null ? 'time' : 'cost');
      p.planning = j['Planning Time']; p.execution = j['Execution Time'];
      return p;
    }
    return fromPgText(res.rows.map((r) => String(r[0] ?? '')));
  }
  if (kind === 'sqlite') {
    const cols = res.columns.map((c) => c.name.toLowerCase());
    const iId = cols.indexOf('id'), iParent = cols.indexOf('parent'), iDetail = cols.indexOf('detail');
    if (iId < 0 || iParent < 0 || iDetail < 0) return null;
    const nodes = new Map<number, PlanNode>();
    const roots: PlanNode[] = [];
    for (const r of res.rows) {
      const detail = String(r[iDetail]);
      const scan = /^(SCAN|SEARCH)\s+(\S+)/.exec(detail);
      nodes.set(Number(r[iId]), { label: scan ? scan[1] : detail, detail: scan ? detail.slice(scan[1].length).trim() : undefined, self: /^SCAN\b/.test(detail) ? 3 : 1, children: [] });
    }
    for (const r of res.rows) {
      const n = nodes.get(Number(r[iId]))!, par = nodes.get(Number(r[iParent]));
      (par ?? { children: roots }).children.push(n);
    }
    return finish(roots, 'cost');
  }
  const cells = res.rows.map((r) => String(r[r.length - 1] ?? ''));
  if (kind === 'mysql' || kind === 'mariadb') {
    // EXPLAIN ANALYZE prints an indented tree: "-> Node  (cost=.. rows=..) (actual time=a..b rows=n loops=l)"
    const treeLines = cells.join('\n').split('\n').filter((l) => /^\s*->/.test(l));
    if (treeLines.length) {
      const stack: { indent: number; node: PlanNode }[] = [];
      const roots: PlanNode[] = [];
      for (const l of treeLines) {
        const indent = l.search(/->/);
        const m = /->\s*(.*?)\s*(?:\(cost=([\d.]+).*?rows=([\d.]+)\))?\s*(?:\(actual time=[\d.]+\.\.([\d.]+) rows=([\d.]+) loops=(\d+)\))?\s*$/.exec(l);
        const loops = m?.[6] ? +m[6] : undefined;
        const node: PlanNode = { label: m?.[1] || l.trim(), cost: m?.[2] ? +m[2] : undefined, rows: m?.[5] ? +m[5] : m?.[3] ? +m[3] : undefined, time: m?.[4] ? +m[4] * (loops ?? 1) : undefined, loops, self: 0, children: [] };
        while (stack.length && stack[stack.length - 1].indent >= indent) stack.pop();
        if (stack.length) stack[stack.length - 1].node.children.push(node); else roots.push(node);
        stack.push({ indent, node });
      }
      const fix = (n: PlanNode) => { n.children.forEach(fix); n.self = Math.max((n.time ?? n.cost ?? 0) - n.children.reduce((a, c) => a + (c.time ?? c.cost ?? 0), 0), 0); };
      roots.forEach(fix);
      return finish(roots, roots[0].time != null ? 'time' : 'cost');
    }
  }
  return null;
}

export function rawPlanText(res: QueryResult): string {
  if (res.columns.length <= 1) return res.rows.map((r) => String(r[0] ?? '')).join('\n');
  return [res.columns.map((c) => c.name).join('\t'), ...res.rows.map((r) => r.map((v) => (v == null ? 'NULL' : typeof v === 'object' ? JSON.stringify(v) : String(v))).join('\t'))].join('\n');
}
