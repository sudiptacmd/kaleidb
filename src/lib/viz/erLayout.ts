// ER diagram model, automatic layered layout, edge geometry, Mermaid and SVG export. Pure functions.
import type { ColumnInfo, TableInfo } from '../api';

export type ColMode = 'all' | 'keys' | 'none';
export const HEAD = 34;
export const ROW = 22;
export const FOOT = 6;

export interface ErTable {
  id: string;
  name: string;
  info: TableInfo;
  isView: boolean;
  w: number;
  fkCols: Set<string>;
}
export interface ErEdge {
  id: string;
  from: string; fromCol: string; // child table + FK column (the "many" end)
  to: string; toCol: string;     // referenced table + column (the "one" end)
  nullable: boolean;
}
export interface Pos { x: number; y: number }
export interface ErModel { tables: ErTable[]; edges: ErEdge[]; byId: Map<string, ErTable> }

export function buildModel(infos: TableInfo[]): ErModel {
  const tables: ErTable[] = [];
  const byPath = new Map<string, ErTable>();
  for (const info of infos) {
    if (info.kind !== 'table' && info.kind !== 'view' && info.kind !== 'materialized_view' && info.kind !== 'collection') continue;
    const name = info.path[info.path.length - 1];
    const id = info.path.join('.');
    const fkCols = new Set(info.columns.filter((c) => c.foreignKey).map((c) => c.name));
    let chars = name.length * 7.6 + 76;
    for (const c of info.columns) chars = Math.max(chars, c.name.length * 7.3 + shortType(c.dataType).length * 6.4 + 70);
    const t: ErTable = { id, name, info, isView: info.kind !== 'table', w: Math.round(Math.min(380, Math.max(190, chars))), fkCols };
    tables.push(t);
    byPath.set(id, t);
  }
  const byName = new Map<string, ErTable[]>();
  for (const t of tables) byName.set(t.name, [...(byName.get(t.name) ?? []), t]);
  const edges: ErEdge[] = [];
  for (const t of tables) {
    for (const c of t.info.columns) {
      const fk = c.foreignKey;
      if (!fk) continue;
      const target = byPath.get(fk.path.join('.')) ?? (byName.get(fk.path[fk.path.length - 1])?.length === 1 ? byName.get(fk.path[fk.path.length - 1])![0] : undefined);
      if (!target) continue;
      const toCol = fk.column || target.info.primaryKey[0] || '';
      edges.push({ id: `${t.id}.${c.name}>${target.id}.${toCol}`, from: t.id, fromCol: c.name, to: target.id, toCol, nullable: c.nullable });
    }
  }
  return { tables, edges, byId: new Map(tables.map((t) => [t.id, t])) };
}

export function shortType(t: string): string {
  return t.replace(/character varying/i, 'varchar').replace(/timestamp without time zone/i, 'timestamp')
    .replace(/timestamp with time zone/i, 'timestamptz').replace(/double precision/i, 'double');
}

export function visibleCols(t: ErTable, mode: ColMode): ColumnInfo[] {
  if (mode === 'all') return t.info.columns;
  if (mode === 'none') return [];
  return t.info.columns.filter((c) => c.isPrimaryKey || t.fkCols.has(c.name));
}
export function tableHeight(t: ErTable, mode: ColMode): number {
  const n = visibleCols(t, mode).length;
  return HEAD + (n ? n * ROW + FOOT : 0);
}

/** Y offset (relative to the card top) of a column's row center; header center when hidden. */
export function rowCenter(t: ErTable, col: string, mode: ColMode): number {
  const i = visibleCols(t, mode).findIndex((c) => c.name === col);
  return i < 0 ? HEAD / 2 : HEAD + i * ROW + ROW / 2;
}

// ---------- layout ----------
export function autoLayout(model: ErModel, mode: ColMode): Record<string, Pos> {
  const { tables, edges } = model;
  const H = (t: ErTable) => tableHeight(t, mode);
  const out: Record<string, Pos> = {};
  const parents = new Map<string, Set<string>>(); // child -> referenced tables
  const children = new Map<string, Set<string>>();
  const degree = new Map<string, number>();
  for (const e of edges) {
    if (e.from === e.to) continue;
    (parents.get(e.from) ?? parents.set(e.from, new Set()).get(e.from)!).add(e.to);
    (children.get(e.to) ?? children.set(e.to, new Set()).get(e.to)!).add(e.from);
    degree.set(e.from, (degree.get(e.from) ?? 0) + 1);
    degree.set(e.to, (degree.get(e.to) ?? 0) + 1);
  }
  const connected = tables.filter((t) => degree.has(t.id));
  const isolated = tables.filter((t) => !degree.has(t.id));

  // layer = longest path from a root (a table that references nothing), cycles broken by DFS
  const layer = new Map<string, number>();
  const state = new Map<string, 1 | 2>();
  const depth = (id: string): number => {
    if (layer.has(id)) return layer.get(id)!;
    if (state.get(id) === 1) return 0;
    state.set(id, 1);
    let d = 0;
    for (const p of parents.get(id) ?? []) if (state.get(p) !== 1) d = Math.max(d, depth(p) + 1);
    state.set(id, 2);
    layer.set(id, d);
    return d;
  };
  for (const t of connected) depth(t.id);
  const nLayers = connected.length ? Math.max(...connected.map((t) => layer.get(t.id)!)) + 1 : 0;
  const layers: ErTable[][] = Array.from({ length: nLayers }, () => []);
  for (const t of [...connected].sort((a, b) => (degree.get(b.id)! - degree.get(a.id)!) || a.name.localeCompare(b.name))) layers[layer.get(t.id)!].push(t);

  // barycenter crossing reduction
  const idx = new Map<string, number>();
  const reindex = () => layers.forEach((l) => l.forEach((t, i) => idx.set(t.id, i / Math.max(1, l.length))));
  reindex();
  const nb = (id: string) => [...(parents.get(id) ?? []), ...(children.get(id) ?? [])];
  const sweep = (order: number[], dir: 1 | -1) => {
    for (const li of order) {
      const l = layers[li];
      const bc = new Map<string, number>();
      for (const t of l) {
        // neighbours in the layer we came from
        const src = nb(t.id).filter((n) => layer.get(n) === li - dir);
        bc.set(t.id, src.length ? src.reduce((s, n) => s + idx.get(n)!, 0) / src.length : idx.get(t.id)!);
      }
      l.sort((a, b) => bc.get(a.id)! - bc.get(b.id)!);
      l.forEach((t, i) => idx.set(t.id, i / Math.max(1, l.length)));
    }
  };
  const fwd = layers.map((_, i) => i), back = [...fwd].reverse();
  for (let it = 0; it < 6; it++) { sweep(fwd.slice(1), 1); sweep(back.slice(1), -1); }

  // coordinates
  const GAPX = 110, GAPY = 36;
  const totalArea = connected.reduce((s, t) => s + (t.w + GAPX) * (H(t) + GAPY), 0);
  const maxColH = Math.max(1400, Math.sqrt(totalArea) * 1.5);
  let x = 0, bottom = 0, right = 0;
  for (const l of layers) {
    // split a tall layer into several sub-columns
    const cols: ErTable[][] = [[]];
    let h = 0;
    for (const t of l) {
      if (h + H(t) > maxColH && cols.at(-1)!.length) { cols.push([]); h = 0; }
      cols.at(-1)!.push(t);
      h += H(t) + GAPY;
    }
    const colH = cols.map((c) => c.reduce((s, t) => s + H(t) + GAPY, -GAPY));
    const tallest = Math.max(...colH);
    cols.forEach((c, ci) => {
      const w = Math.max(...c.map((t) => t.w));
      let y = (tallest - colH[ci]) / 2;
      for (const t of c) { out[t.id] = { x, y }; y += H(t) + GAPY; }
      bottom = Math.max(bottom, y - GAPY);
      x += w + GAPX;
    });
    right = x;
  }
  // isolated tables: packed grid below
  if (isolated.length && connected.length && isolated.length <= 3) {
    // a few loose tables (views, lookups) sit beside the graph so they don't stretch the bounding box downwards
    let y = 0;
    for (const t of isolated.sort((a, b) => a.name.localeCompare(b.name))) { out[t.id] = { x: right, y }; y += H(t) + GAPY; }
  } else if (isolated.length) {
    const target = Math.max(right, 1500);
    let cx = 0, cy = connected.length ? bottom + 90 : 0, rowH = 0;
    for (const t of isolated.sort((a, b) => a.name.localeCompare(b.name))) {
      if (cx + t.w > target && cx > 0) { cx = 0; cy += rowH + GAPY; rowH = 0; }
      out[t.id] = { x: cx, y: cy };
      cx += t.w + 40;
      rowH = Math.max(rowH, H(t));
    }
  }
  return out;
}

// ---------- edges ----------
export interface EdgeGeom { d: string; many: string; one: string; mx: number; my: number; x1: number; y1: number; x2: number; y2: number }

/** Smooth bezier between exact column rows, plus crow's-foot (many) and bar (one) marker paths. */
export function edgeGeom(e: ErEdge, model: ErModel, pos: Record<string, Pos>, mode: ColMode): EdgeGeom | null {
  const a = model.byId.get(e.from), b = model.byId.get(e.to);
  const pa = pos[e.from], pb = pos[e.to];
  if (!a || !b || !pa || !pb) return null;
  const ya = pa.y + rowCenter(a, e.fromCol, mode);
  const yb = pb.y + rowCenter(b, e.toCol, mode);
  let sa: 1 | -1, sb: 1 | -1;
  let xa: number, xb: number;
  if (e.from === e.to) { sa = 1; sb = 1; xa = pa.x + a.w; xb = pb.x + b.w; }
  else if (pa.x + a.w + 24 <= pb.x) { sa = 1; sb = -1; xa = pa.x + a.w; xb = pb.x; }
  else if (pb.x + b.w + 24 <= pa.x) { sa = -1; sb = 1; xa = pa.x; xb = pb.x + b.w; }
  else { sa = pa.x + a.w / 2 < pb.x + b.w / 2 ? -1 : 1; sb = sa; xa = sa === 1 ? pa.x + a.w : pa.x; xb = sb === 1 ? pb.x + b.w : pb.x; }
  const dx = Math.abs(xb - xa);
  const off = Math.max(36, Math.min(160, dx / 2 + 20)) ;
  const c1x = xa + sa * off, c2x = xb + sb * off;
  const d = `M${xa} ${ya}C${c1x} ${ya} ${c2x} ${yb} ${xb} ${yb}`;
  // crow's foot at the child end: prongs touch the card, apex 10px out
  const many = `M${xa + sa * 11} ${ya}L${xa} ${ya - 5}M${xa + sa * 11} ${ya}L${xa} ${ya + 5}M${xa + sa * 11} ${ya}L${xa} ${ya}` +
    (e.nullable ? '' : `M${xa + sa * 15} ${ya - 5}V${ya + 5}`);
  const one = `M${xb + sb * 8} ${yb - 5}V${yb + 5}M${xb + sb * 13} ${yb - 5}V${yb + 5}`;
  return { d, many, one, mx: (xa + xb) / 2, my: (ya + yb) / 2, x1: xa, y1: ya, x2: xb, y2: yb };
}

export function edgeLabel(e: ErEdge, model: ErModel): string {
  const a = model.byId.get(e.from), b = model.byId.get(e.to);
  return `${a?.name}.${e.fromCol} → ${b?.name}.${e.toCol}`;
}

// ---------- exports ----------
export function toMermaid(model: ErModel): string {
  const id = (s: string) => s.replace(/[^\w]/g, '_');
  const lines = ['erDiagram'];
  for (const t of model.tables) {
    lines.push(`  ${id(t.name)} {`);
    for (const c of t.info.columns) {
      const keys = [c.isPrimaryKey ? 'PK' : '', t.fkCols.has(c.name) ? 'FK' : ''].filter(Boolean).join(',');
      lines.push(`    ${id(shortType(c.dataType) || 'text')} ${id(c.name)}${keys ? ' ' + keys : ''}`);
    }
    lines.push('  }');
  }
  for (const e of model.edges) {
    const a = model.byId.get(e.from)!, b = model.byId.get(e.to)!;
    lines.push(`  ${id(b.name)} ||--${e.nullable ? 'o{' : '|{'} ${id(a.name)} : "${e.fromCol}"`);
  }
  return lines.join('\n') + '\n';
}

export interface SvgTheme { bg: string; card: string; head: string; line: string; lineStrong: string; text: string; muted: string; faint: string; accent: string; mono: string; ui: string }

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

export function toSvg(model: ErModel, pos: Record<string, Pos>, mode: ColMode, th: SvgTheme, scale = 1): { svg: string; width: number; height: number } {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const t of model.tables) {
    const p = pos[t.id]; if (!p) continue;
    x0 = Math.min(x0, p.x); y0 = Math.min(y0, p.y); x1 = Math.max(x1, p.x + t.w); y1 = Math.max(y1, p.y + tableHeight(t, mode));
  }
  if (!Number.isFinite(x0)) { x0 = y0 = 0; x1 = y1 = 100; }
  const pad = 40;
  const W = Math.ceil(x1 - x0 + pad * 2), Hh = Math.ceil(y1 - y0 + pad * 2);
  const o: string[] = [];
  o.push(`<svg xmlns="http://www.w3.org/2000/svg" width="${W * scale}" height="${Hh * scale}" viewBox="0 0 ${W} ${Hh}">`);
  o.push(`<rect width="${W}" height="${Hh}" fill="${th.bg}"/><g transform="translate(${pad - x0} ${pad - y0})">`);
  for (const e of model.edges) {
    const g = edgeGeom(e, model, pos, mode);
    if (!g) continue;
    o.push(`<path d="${g.d}" fill="none" stroke="${th.lineStrong}" stroke-width="1.5"/>`);
    o.push(`<path d="${g.many}${g.one}" fill="none" stroke="${th.muted}" stroke-width="1.5" stroke-linecap="round"/>`);
  }
  for (const t of model.tables) {
    const p = pos[t.id]; if (!p) continue;
    const h = tableHeight(t, mode);
    const cols = visibleCols(t, mode);
    o.push(`<g transform="translate(${p.x} ${p.y})" font-family="${esc(th.ui)}">`);
    o.push(`<rect width="${t.w}" height="${h}" rx="8" fill="${th.card}" stroke="${th.lineStrong}"/>`);
    o.push(`<path d="M0 ${HEAD}V8a8 8 0 0 1 8-8h${t.w - 16}a8 8 0 0 1 8 8V${HEAD}Z" fill="${th.head}"/><line x1="0" x2="${t.w}" y1="${HEAD}" y2="${HEAD}" stroke="${th.line}"/>`);
    o.push(`<text x="12" y="${HEAD / 2 + 4.5}" font-size="13" font-weight="500" fill="${th.text}">${esc(t.name)}</text>`);
    const est = t.info.rowEstimate;
    if (est != null) o.push(`<text x="${t.w - 12}" y="${HEAD / 2 + 4}" font-size="11" text-anchor="end" fill="${th.faint}" font-family="${esc(th.mono)}">~${est.toLocaleString('en-US')}</text>`);
    cols.forEach((c, i) => {
      const cy = HEAD + i * ROW + ROW / 2 + 4;
      const key = c.isPrimaryKey ? 'PK' : t.fkCols.has(c.name) ? 'FK' : '';
      if (key) o.push(`<text x="12" y="${cy}" font-size="8.5" font-weight="600" fill="${c.isPrimaryKey ? th.accent : th.muted}">${key}</text>`);
      o.push(`<text x="32" y="${cy}" font-size="12" fill="${th.text}">${esc(c.name)}</text>`);
      o.push(`<text x="${t.w - 12}" y="${cy}" font-size="11" text-anchor="end" fill="${th.faint}" font-family="${esc(th.mono)}">${esc(shortType(c.dataType))}</text>`);
    });
    o.push('</g>');
  }
  o.push('</g></svg>');
  return { svg: o.join(''), width: W, height: Hh };
}
