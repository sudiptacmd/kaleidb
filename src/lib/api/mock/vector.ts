// In-memory vector collections (Qdrant/Chroma style): clustered embeddings for the demo.
import { BackendError } from '../types';
import type { BrowseRequest, BrowseResult, ObjectPath, SchemaNode, TableInfo, Value, VectorCollectionInfo, VectorPoint, VectorSearchRequest } from '../types';
import type { VCollection, VectorDb, VPoint } from './model';
import { Rand } from './rand';
import { isObj } from './sqlval';

const norm = (v: number[]): number[] => { const n = Math.sqrt(v.reduce((s, x) => s + x * x, 0)) || 1; return v.map((x) => Math.round((x / n) * 1e4) / 1e4); };

function clustered(name: string, dim: number, seed: number, groups: { category: string; titles: string[]; extra: (r: Rand, i: number) => Record<string, Value> }[], count: number, source: (r: Rand, cat: string) => string): VCollection {
  const r = new Rand(seed);
  const centers = groups.map(() => norm(Array.from({ length: dim }, () => r.gauss())));
  const points: VPoint[] = [];
  for (let i = 0; i < count; i++) {
    const g = i % groups.length, grp = groups[g];
    const noise = r.float(0.3, 0.6) / Math.sqrt(dim);
    const vector = norm(centers[g].map((c) => c + r.gauss() * noise));
    const title = grp.titles[Math.floor(i / groups.length) % grp.titles.length];
    points.push({ id: i + 1, vector, payload: { title: i >= grp.titles.length * groups.length ? `${title} (v${Math.floor(i / (grp.titles.length * groups.length)) + 2})` : title, category: grp.category, source: source(r, grp.category), ...grp.extra(r, i) } });
  }
  return { name, dimension: dim, distance: 'Cosine', points };
}

export function buildVector(): VectorDb {
  const docs = clustered('docs', 384, 91, [
    { category: 'engineering', titles: ['Deploying to production', 'Database migration runbook', 'Incident response checklist', 'API rate limiting design', 'Observability guide', 'Postgres indexing tips', 'CI pipeline overview', 'On-call handbook', 'Feature flag rollout', 'Caching strategy', 'Service mesh notes', 'Load testing results', 'Schema review process', 'Secrets management', 'Rust style guide'], extra: (r) => ({ words: r.int(300, 4000) }) },
    { category: 'product', titles: ['Q1 roadmap', 'Pricing page experiment', 'Onboarding funnel analysis', 'User research: dashboards', 'PRD: team workspaces', 'Competitor teardown', 'Activation metrics', 'Churn interviews', 'Launch checklist', 'Persona: data analyst', 'Feature request triage', 'Release notes 4.2', 'Beta feedback summary', 'North star metric', 'Customer journey map'], extra: (r) => ({ words: r.int(300, 4000) }) },
    { category: 'legal', titles: ['Terms of service', 'Privacy policy', 'Data processing addendum', 'GDPR subject access process', 'SOC 2 controls matrix', 'Vendor review template', 'Open-source license policy', 'Retention schedule', 'Cookie consent notes', 'Security whitepaper', 'Acceptable use policy', 'Breach notification plan', 'HIPAA overview', 'Contract redline guide', 'Export control FAQ'], extra: (r) => ({ words: r.int(300, 4000) }) },
    { category: 'support', titles: ['Resetting your password', 'Billing FAQ', 'Connecting a database', 'Troubleshooting SSL errors', 'Exporting data to CSV', 'Refund policy macros', 'Escalation guide', 'SSO setup help', 'Rate limit errors', 'Invite teammates', 'Canned replies: outages', 'Webhook not firing', 'Changing your plan', 'Account deletion', 'Mobile app known issues'], extra: (r) => ({ words: r.int(300, 4000) }) },
  ], 60, (r, c) => r.pick(c === 'engineering' ? ['github', 'confluence', 'notion'] : c === 'support' ? ['zendesk', 'intercom', 'notion'] : c === 'legal' ? ['sharepoint', 'notion'] : ['notion', 'confluence', 'figma']));
  const brands = ['Nordhaus', 'Lumen&Co', 'Kuro', 'Fieldwork', 'Atelier 9'];
  const products = clustered('products', 128, 92, ['Lighting', 'Furniture', 'Audio', 'Accessories', 'Kitchen'].map((category) => ({
    category,
    titles: ({ Lighting: ['Arc Desk Lamp', 'Linen Floor Lamp', 'Pendant Globe', 'LED Strip Kit', 'Brass Sconce', 'Reading Light'], Furniture: ['Oak Standing Desk', 'Mesh Task Chair', 'Walnut Bookshelf', 'Monitor Riser', 'Lounge Stool', 'Side Table'], Audio: ['Studio Headphones', 'Compact Speaker', 'Condenser Mic', 'Soundbar Mini', 'Turntable', 'In-ear Monitors'], Accessories: ['Felt Laptop Sleeve', 'Cable Organizer', 'USB-C Hub', 'Desk Mat', 'Wireless Charger', 'Webcam Cover'], Kitchen: ['Pour-over Kettle', 'Burr Grinder', 'Cast Iron Pan', 'Chef Knife', 'French Press', 'Ceramic Mug Set'] } as Record<string, string[]>)[category],
    extra: (r: Rand) => ({ price: Math.round(r.float(12, 380)) - 0.01, brand: r.pick(brands), in_stock: r.bool(0.85) }),
  })), 120, () => 'catalog');
  for (const p of products.points) { p.payload.name = p.payload.title; delete p.payload.title; delete p.payload.source; }
  return { collections: new Map([['docs', docs], ['products', products]]) };
}

const get = (db: VectorDb, path: ObjectPath): VCollection => {
  const c = db.collections.get(path[0]);
  if (!c) throw new BackendError('not_found', `Collection "${path[0]}" does not exist`);
  return c;
};

export const vectorListChildren = (db: VectorDb, path: ObjectPath): SchemaNode[] =>
  path.length ? [] : [...db.collections.values()].map((c) => ({ name: c.name, kind: 'collection', path: [c.name], hasChildren: false, detail: `${c.points.length} × ${c.dimension}` }));

export function vectorInfo(db: VectorDb, path: ObjectPath): VectorCollectionInfo {
  const c = get(db, path);
  return { name: c.name, dimension: c.dimension, distance: c.distance, count: c.points.length };
}

const toPoint = (p: VPoint, withVector: boolean, score?: number): VectorPoint => ({ id: p.id, vector: withVector ? p.vector.slice() : null, payload: { ...p.payload }, score: score ?? null });

export function vectorSample(db: VectorDb, path: ObjectPath, limit: number, withVectors: boolean): VectorPoint[] {
  return get(db, path).points.slice(0, limit).map((p) => toPoint(p, withVectors));
}

function passes(p: VPoint, filter: Record<string, Value> | undefined): boolean {
  if (!filter) return true;
  const conds: [string, Value][] = Array.isArray(filter.must)
    ? (filter.must as Value[]).flatMap((m): [string, Value][] => (isObj(m) && typeof m.key === 'string' && isObj(m.match) ? [[m.key, (m.match.value ?? m.match.any) as Value]] : []))
    : Object.entries(filter);
  return conds.every(([k, want]) => { const have = p.payload[k]; return Array.isArray(want) ? want.some((w) => w === have) : have === want; });
}

export function vectorSearch(db: VectorDb, path: ObjectPath, req: VectorSearchRequest): VectorPoint[] {
  const c = get(db, path);
  let q = req.vector;
  if (!q && req.byId !== undefined) {
    const p = c.points.find((x) => String(x.id) === String(req.byId));
    if (!p) throw new BackendError('not_found', `Point ${req.byId} not found in "${c.name}"`);
    q = p.vector;
  }
  if (!q) throw new BackendError('query', 'Provide a query vector or a point id');
  if (q.length !== c.dimension) throw new BackendError('query', `Vector has ${q.length} dimensions but collection "${c.name}" expects ${c.dimension}`);
  const qn = norm(q.slice());
  const scored = c.points
    .filter((p) => passes(p, req.filter))
    .map((p) => ({ p, s: p.vector.reduce((sum, x, i) => sum + x * qn[i], 0) }))
    .sort((a, b) => b.s - a.s)
    .slice(0, Math.max(1, req.topK));
  return scored.map(({ p, s }) => toPoint(p, false, Math.round(s * 1e5) / 1e5));
}

function payloadColumns(c: VCollection): string[] {
  const keys = new Set<string>();
  for (const p of c.points) for (const k of Object.keys(p.payload)) keys.add(k);
  return [...keys];
}
const typeOf = (v: Value | undefined): string => (typeof v === 'number' ? (Number.isInteger(v) ? 'integer' : 'float') : typeof v === 'boolean' ? 'bool' : typeof v === 'string' ? 'keyword' : v == null ? 'null' : 'json');

export function vectorDescribe(db: VectorDb, path: ObjectPath): TableInfo {
  const c = get(db, path);
  const cols = [{ name: 'id', dataType: 'integer', nullable: false, isPrimaryKey: true }, ...payloadColumns(c).map((k) => ({ name: k, dataType: typeOf(c.points[0].payload[k]), nullable: true, isPrimaryKey: false })),
    { name: 'vector', dataType: `float[${c.dimension}]`, nullable: false, isPrimaryKey: false }];
  return { path, kind: 'collection', columns: cols, indexes: [{ name: 'hnsw', columns: ['vector'], unique: false, primary: false }], primaryKey: ['id'], rowEstimate: c.points.length, ddl: null };
}

export function vectorFetchRows(db: VectorDb, path: ObjectPath, req: BrowseRequest): BrowseResult {
  const c = get(db, path);
  const cols = ['id', ...payloadColumns(c)];
  let rows: Value[][] = c.points.map((p) => [p.id, ...cols.slice(1).map((k) => p.payload[k] ?? null)]);
  for (const f of req.filters) {
    const i = cols.indexOf(f.column); if (i < 0) continue;
    const v = String(f.value ?? '').toLowerCase();
    rows = rows.filter((r) => { const x = String(r[i] ?? '').toLowerCase(); return f.op === 'eq' ? x === v : f.op === 'neq' ? x !== v : f.op === 'contains' ? x.includes(v) : f.op === 'starts_with' ? x.startsWith(v) : f.op === 'ends_with' ? x.endsWith(v) : f.op === 'is_null' ? r[i] === null : f.op === 'not_null' ? r[i] !== null : f.op === 'gt' ? Number(r[i]) > Number(f.value) : f.op === 'lt' ? Number(r[i]) < Number(f.value) : true; });
  }
  for (const s of req.sort.slice().reverse()) { const i = cols.indexOf(s.column); if (i >= 0) rows.sort((a, b) => ((a[i] as number | string) < (b[i] as number | string) ? -1 : (a[i] as number | string) > (b[i] as number | string) ? 1 : 0) * (s.dir === 'desc' ? -1 : 1)); }
  const total = rows.length;
  return { columns: cols.map((name) => ({ name, dataType: name === 'id' ? 'integer' : typeOf(c.points[0].payload[name]) })), rows: rows.slice(req.offset, req.offset + req.limit), totalRows: total, durationMs: 1, truncated: req.offset + req.limit < total, statement: `POST /collections/${c.name}/points/scroll { "limit": ${req.limit}, "offset": ${req.offset} }` };
}
