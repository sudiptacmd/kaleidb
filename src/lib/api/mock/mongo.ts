// In-memory MongoDB: demo data, a lenient shell-syntax parser, filters, aggregation, grid support.
import { BackendError } from '../types';
import type { ApplyResult, BrowseRequest, BrowseResult, ColumnInfo, Filter, ObjectPath, QueryResult, RowChange, SafetyReport, SchemaNode, TableInfo, Value } from '../types';
import type { Doc, MongoDb } from './model';
import { CITIES, COUNTRIES, COUNTRY_NAMES, DAY, FIRST, LAST, REF_NOW, Rand, growthTimes, objectId, slug } from './rand';
import { cmp, isObj } from './sqlval';

const oid = (s: string): Value => ({ $oid: s });
const dt = (ms: number): Value => ({ $date: new Date(ms).toISOString() });

export function buildMongo(): MongoDb {
  const r = new Rand(71);
  let counter = 1000;
  const NU = 400;
  const times = growthTimes(r, NU, REF_NOW - 2.5 * 365 * DAY, REF_NOW - DAY);
  const TAGS = ['beta', 'newsletter', 'vip', 'developer', 'early-adopter', 'enterprise', 'churn-risk', 'api-user'];
  const users: Doc[] = times.map((t, i) => {
    const first = r.pick(FIRST), last = r.pick(LAST), cc = r.weighted(COUNTRIES), city = r.pick(CITIES[cc]);
    const handle = slug(first + last).replace(/\./g, '');
    const social: Record<string, Value> = {};
    if (r.bool(0.5)) social.github = handle;
    if (r.bool(0.35)) social.twitter = '@' + handle;
    const addresses: Value[] = Array.from({ length: r.int(1, 2) }, (_x, k) => ({ type: k === 0 ? 'home' : 'work', line1: `${r.int(1, 999)} ${r.pick(['Maple', 'Oak', 'Main', 'Park', 'Hill', 'Lake'])} St`, city, country: cc, zip: String(r.int(10000, 99999)) }));
    const profile: Record<string, Value> = { country: cc, city, avatarUrl: `https://i.pravatar.cc/150?u=${handle}`, social };
    if (r.bool(0.6)) profile.bio = r.pick(['Building things.', 'Coffee, code and cats.', 'Data nerd.', 'Designer by day.', 'Open source enthusiast.']);
    return {
      _id: oid(objectId(t, counter++, r)), email: `${slug(first + ' ' + last)}${i}@${r.pick(['gmail.com', 'outlook.com', 'acme.io', 'proton.me'])}`,
      name: { first, last }, plan: r.weighted([['free', 0.55], ['pro', 0.28], ['team', 0.12], ['enterprise', 0.05]]), tags: r.sample(TAGS, r.int(0, 3)),
      profile, addresses, loginCount: Math.floor(Math.exp(r.gauss() * 1.1 + 2.5)),
      preferences: { theme: r.pick(['dark', 'light', 'system']), notifications: { email: r.bool(0.7), push: r.bool(0.5) } },
      createdAt: dt(t), lastLoginAt: r.bool(0.1) ? null : dt(t + (REF_NOW - t) * r.next()),
    };
  });
  const uid = (): Value => r.pick(users)._id;
  const sTimes = growthTimes(r, 600, REF_NOW - 14 * DAY, REF_NOW, 1);
  const sessions: Doc[] = sTimes.map((t) => {
    const os = r.pick(['macOS', 'Windows', 'Linux', 'iOS', 'Android']);
    return {
      _id: oid(objectId(t, counter++, r)), userId: uid(), token: r.hex(32), ip: `${r.int(11, 203)}.${r.int(0, 255)}.${r.int(0, 255)}.${r.int(1, 254)}`,
      device: { os, browser: r.pick(['Chrome', 'Firefox', 'Safari', 'Edge']) }, createdAt: dt(t), expiresAt: dt(t + 7 * DAY), revoked: r.bool(0.08),
    };
  });
  const ACTIONS = ['user.login', 'user.login', 'user.login', 'user.logout', 'user.update', 'project.create', 'project.delete', 'billing.update', 'apikey.create', 'apikey.revoke', 'member.invite'];
  const aTimes = growthTimes(r, 1500, REF_NOW - 30 * DAY, REF_NOW, 1);
  const audit: Doc[] = aTimes.map((t) => {
    const action = r.pick(ACTIONS), type = action.split('.')[0];
    return {
      _id: oid(objectId(t, counter++, r)), actor: uid(), action, resource: { type, id: r.hex(8) }, ts: dt(t), ip: `${r.int(11, 203)}.${r.int(0, 255)}.${r.int(0, 255)}.${r.int(1, 254)}`,
      success: r.bool(0.96), meta: (action === 'billing.update' ? { plan: r.pick(['pro', 'team']), seats: r.int(1, 20) } : { source: r.pick(['web', 'api', 'cli']) }) as Value,
    };
  });
  return { dbs: new Map([['app', new Map([['users', users], ['sessions', sessions], ['audit_log', audit]])]]) };
}

// ---------------------------------------------------------------------------------------------
// Relaxed JSON / shell literal parser
// ---------------------------------------------------------------------------------------------
class Lit {
  i = 0;
  constructor(readonly s: string) {}
  fail(): never { throw new BackendError('query', `Could not parse the Mongo command near "${this.s.slice(this.i, this.i + 20)}"`); }
  ws(): void { for (;;) { while (/\s/.test(this.s[this.i] ?? '')) this.i++; if (this.s.startsWith('//', this.i)) { while (this.i < this.s.length && this.s[this.i] !== '\n') this.i++; } else return; } }
  list(): Value[] {
    const out: Value[] = [];
    this.ws();
    while (this.i < this.s.length) { out.push(this.value()); this.ws(); if (this.s[this.i] === ',') { this.i++; this.ws(); } else break; }
    if (this.i < this.s.length) this.fail();
    return out;
  }
  str(q: string): string {
    let out = ''; this.i++;
    while (this.i < this.s.length && this.s[this.i] !== q) {
      if (this.s[this.i] === '\\') { this.i++; const c = this.s[this.i]; out += c === 'n' ? '\n' : c === 't' ? '\t' : c; } else out += this.s[this.i];
      this.i++;
    }
    if (this.i >= this.s.length) this.fail();
    this.i++; return out;
  }
  value(): Value {
    this.ws();
    const c = this.s[this.i];
    if (c === '{') {
      this.i++; const o: Record<string, Value> = {}; this.ws();
      while (this.s[this.i] !== '}') {
        let key: string;
        if (this.s[this.i] === '"' || this.s[this.i] === "'") key = this.str(this.s[this.i]);
        else { const m = /^[A-Za-z_$][\w$]*/.exec(this.s.slice(this.i)); if (!m) this.fail(); key = m![0]; this.i += key.length; }
        this.ws(); if (this.s[this.i] !== ':') this.fail(); this.i++;
        o[key] = this.value(); this.ws();
        if (this.s[this.i] === ',') { this.i++; this.ws(); } else if (this.s[this.i] !== '}') this.fail();
      }
      this.i++; return o;
    }
    if (c === '[') {
      this.i++; const a: Value[] = []; this.ws();
      while (this.s[this.i] !== ']') { a.push(this.value()); this.ws(); if (this.s[this.i] === ',') { this.i++; this.ws(); } else if (this.s[this.i] !== ']') this.fail(); }
      this.i++; return a;
    }
    if (c === '"' || c === "'") return this.str(c);
    if (c === '/') {
      const e = this.s.indexOf('/', this.i + 1); if (e < 0) this.fail();
      const pattern = this.s.slice(this.i + 1, e); this.i = e + 1;
      const m = /^[gimsuy]*/.exec(this.s.slice(this.i))![0]; this.i += m.length;
      return { $regex: pattern, $options: m.replace(/[gy]/g, '') };
    }
    const n = /^-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/.exec(this.s.slice(this.i));
    if (n) { this.i += n[0].length; return Number(n[0]); }
    const id = /^[A-Za-z_$][\w$.]*/.exec(this.s.slice(this.i));
    if (!id) this.fail();
    const name = id![0]; this.i += name.length;
    if (name === 'true') return true;
    if (name === 'false') return false;
    if (name === 'null' || name === 'undefined') return null;
    if (name === 'NaN' || name === 'Infinity') return null;
    this.ws();
    if (this.s[this.i] === '(') {
      this.i++; this.ws(); const args: Value[] = [];
      while (this.s[this.i] !== ')') { args.push(this.value()); this.ws(); if (this.s[this.i] === ',') { this.i++; this.ws(); } else if (this.s[this.i] !== ')') this.fail(); }
      this.i++;
      switch (name) {
        case 'ObjectId': return { $oid: String(args[0] ?? objectId(REF_NOW, 1, new Rand(1))) };
        case 'ISODate': case 'Date': case 'new Date': return { $date: args[0] ? new Date(String(args[0])).toISOString() : new Date(REF_NOW).toISOString() };
        case 'NumberLong': case 'NumberInt': case 'Number': case 'NumberDecimal': return Number(args[0]);
        default: this.fail();
      }
    }
    if (name === 'new') return this.value();
    return this.fail();
  }
}
export const parseLit = (text: string): Value[] => new Lit(text).list();

// ---------------------------------------------------------------------------------------------
// Value helpers
// ---------------------------------------------------------------------------------------------
function unwrap(v: Value): Value {
  if (isObj(v)) { const k = Object.keys(v); if (k.length === 1 && (k[0] === '$oid' || k[0] === '$date')) return v[k[0]]; }
  return v;
}
function eqM(a: Value, b: Value): boolean {
  const x = unwrap(a), y = unwrap(b);
  if (typeof x !== 'object' || x === null || typeof y !== 'object' || y === null) return x === y;
  return JSON.stringify(x) === JSON.stringify(y);
}
const cmpM = (a: Value, b: Value): number => cmp(unwrap(a), unwrap(b));

/** All values reachable through a dotted path (arrays fan out). Missing -> []. */
function getAll(v: Value, parts: string[]): Value[] {
  if (!parts.length) return [v];
  if (Array.isArray(v)) {
    if (/^\d+$/.test(parts[0])) return v[Number(parts[0])] === undefined ? [] : getAll(v[Number(parts[0])], parts.slice(1));
    return v.flatMap((x) => getAll(x, parts));
  }
  if (isObj(v) && parts[0] in v) return getAll(v[parts[0]], parts.slice(1));
  return [];
}
const getOne = (doc: Value, path: string): Value => getAll(doc, path.split('.'))[0] ?? null;

function setPath(doc: Doc, path: string, val: Value): void {
  const parts = path.split('.');
  let cur: Doc = doc;
  for (let i = 0; i < parts.length - 1; i++) { if (!isObj(cur[parts[i]])) cur[parts[i]] = {}; cur = cur[parts[i]] as Doc; }
  cur[parts[parts.length - 1]] = val;
}
function unsetPath(doc: Doc, path: string): void {
  const parts = path.split('.');
  let cur: Value = doc;
  for (let i = 0; i < parts.length - 1 && isObj(cur); i++) cur = cur[parts[i]];
  if (isObj(cur)) delete cur[parts[parts.length - 1]];
}
const clone = <T extends Value>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

function matchOps(vals: Value[], cond: Record<string, Value>): boolean {
  const flat = vals.flatMap((v) => (Array.isArray(v) ? [v, ...v] : [v]));
  const any = (f: (x: Value) => boolean): boolean => flat.some((x) => x !== null && f(x));
  for (const [op, arg] of Object.entries(cond)) {
    let ok: boolean;
    switch (op) {
      case '$eq': ok = flat.some((x) => eqM(x, arg)) || (arg === null && !vals.length); break;
      case '$ne': ok = !flat.some((x) => eqM(x, arg)); break;
      case '$gt': ok = any((x) => cmpM(x, arg) > 0); break;
      case '$gte': ok = any((x) => cmpM(x, arg) >= 0); break;
      case '$lt': ok = any((x) => cmpM(x, arg) < 0); break;
      case '$lte': ok = any((x) => cmpM(x, arg) <= 0); break;
      case '$in': ok = Array.isArray(arg) && arg.some((a) => flat.some((x) => eqM(x, a)) || (a === null && !vals.length)); break;
      case '$nin': ok = Array.isArray(arg) && !arg.some((a) => flat.some((x) => eqM(x, a))); break;
      case '$exists': ok = (vals.length > 0) === Boolean(arg); break;
      case '$regex': { const re = new RegExp(String(arg), String(cond.$options ?? '')); ok = any((x) => typeof unwrap(x) === 'string' && re.test(unwrap(x) as string)); break; }
      case '$options': ok = true; break;
      case '$size': ok = vals.some((v) => Array.isArray(v) && v.length === arg); break;
      case '$all': ok = Array.isArray(arg) && arg.every((a) => flat.some((x) => eqM(x, a))); break;
      case '$not': ok = !(isObj(arg) ? matchOps(vals, arg) : false); break;
      case '$elemMatch': ok = vals.some((v) => Array.isArray(v) && v.some((el) => (isObj(arg) && Object.keys(arg).some((k) => !k.startsWith('$')) ? matches(el as Doc, arg) : isObj(arg) && matchOps([el], arg)))); break;
      default: throw new BackendError('query', `Unsupported query operator ${op} in the demo engine`);
    }
    if (!ok) return false;
  }
  return true;
}

export function matches(doc: Doc, filter: Value): boolean {
  if (!isObj(filter)) return true;
  for (const [k, cond] of Object.entries(filter)) {
    if (k === '$and') { if (!(cond as Value[]).every((f) => matches(doc, f))) return false; continue; }
    if (k === '$or') { if (!(cond as Value[]).some((f) => matches(doc, f))) return false; continue; }
    if (k === '$nor') { if ((cond as Value[]).some((f) => matches(doc, f))) return false; continue; }
    const vals = getAll(doc, k.split('.'));
    const isOps = isObj(cond) && Object.keys(cond).length > 0 && Object.keys(cond).every((x) => x.startsWith('$')) && !('$oid' in cond) && !('$date' in cond);
    if (isOps) { if (!matchOps(vals, cond as Record<string, Value>)) return false; }
    else if (!matchOps(vals, { $eq: cond })) return false;
  }
  return true;
}

// ---------------------------------------------------------------------------------------------
// Expressions and aggregation
// ---------------------------------------------------------------------------------------------
function expr(doc: Doc, e: Value): Value {
  if (typeof e === 'string' && e.startsWith('$')) return getOne(doc, e.slice(1));
  if (Array.isArray(e)) return e.map((x) => expr(doc, x));
  if (isObj(e)) {
    const keys = Object.keys(e);
    if (keys.length === 1 && keys[0].startsWith('$')) {
      const op = keys[0], arg = e[op];
      const args = (Array.isArray(arg) ? arg : [arg]).map((x) => expr(doc, x));
      const num = (v: Value): number => (typeof v === 'number' ? v : Number(unwrap(v)));
      switch (op) {
        case '$sum': case '$add': return args.reduce<number>((s, v) => s + (v === null ? 0 : num(v)), 0);
        case '$multiply': return args.reduce<number>((s, v) => s * num(v), 1);
        case '$subtract': return num(args[0]) - num(args[1]);
        case '$divide': return num(args[0]) / num(args[1]);
        case '$concat': return args.map((v) => String(v ?? '')).join('');
        case '$toUpper': return String(args[0] ?? '').toUpperCase();
        case '$toLower': return String(args[0] ?? '').toLowerCase();
        case '$size': return Array.isArray(args[0]) ? args[0].length : 0;
        case '$ifNull': return args[0] ?? args[1];
        case '$year': return new Date(String(unwrap(args[0]))).getUTCFullYear();
        case '$month': return new Date(String(unwrap(args[0]))).getUTCMonth() + 1;
        case '$dayOfMonth': return new Date(String(unwrap(args[0]))).getUTCDate();
        case '$dateToString': {
          const o = arg as Record<string, Value>, d = new Date(String(unwrap(expr(doc, o.date))));
          const p = (n: number): string => String(n).padStart(2, '0');
          return String(o.format ?? '%Y-%m-%d').replace(/%Y/g, String(d.getUTCFullYear())).replace(/%m/g, p(d.getUTCMonth() + 1)).replace(/%d/g, p(d.getUTCDate())).replace(/%H/g, p(d.getUTCHours()));
        }
        default: throw new BackendError('query', `Unsupported expression ${op} in the demo engine`);
      }
    }
    return Object.fromEntries(Object.entries(e).map(([k, v]) => [k, expr(doc, v)]));
  }
  return e;
}

function sortDocs(docs: Doc[], spec: Value): Doc[] {
  if (!isObj(spec)) return docs;
  const keys = Object.entries(spec);
  return docs.slice().sort((a, b) => {
    for (const [k, dir] of keys) {
      const x = getOne(a, k), y = getOne(b, k);
      const c = x === null || y === null ? (x === y ? 0 : x === null ? -1 : 1) : cmpM(x, y);
      if (c) return (dir as number) < 0 ? -c : c;
    }
    return 0;
  });
}

function project(doc: Doc, spec: Value): Doc {
  if (!isObj(spec) || !Object.keys(spec).length) return doc;
  const entries = Object.entries(spec);
  const computed = entries.some(([, v]) => v !== 0 && v !== 1 && v !== true && v !== false);
  const include = entries.some(([k, v]) => k !== '_id' && (v === 1 || v === true || computed));
  if (include) {
    const out: Doc = {};
    if (spec._id !== 0 && spec._id !== false && '_id' in doc) out._id = doc._id;
    for (const [k, v] of entries) {
      if (k === '_id' && (v === 0 || v === false || v === 1 || v === true)) continue;
      if (v === 1 || v === true) { const val = getAll(doc, k.split('.'))[0]; if (val !== undefined) setPath(out, k, val); } else if (v !== 0 && v !== false) setPath(out, k, expr(doc, v));
    }
    return out;
  }
  const out = clone(doc);
  for (const [k] of entries) unsetPath(out, k);
  return out;
}

function group(docs: Doc[], spec: Record<string, Value>): Doc[] {
  const groups = new Map<string, { id: Value; docs: Doc[] }>();
  for (const d of docs) {
    const id = expr(d, spec._id ?? null);
    const k = JSON.stringify(id);
    const g = groups.get(k);
    if (g) g.docs.push(d); else groups.set(k, { id, docs: [d] });
  }
  const out: Doc[] = [];
  for (const g of groups.values()) {
    const o: Doc = { _id: g.id };
    for (const [field, acc] of Object.entries(spec)) {
      if (field === '_id') continue;
      if (!isObj(acc) || Object.keys(acc).length !== 1) throw new BackendError('query', `The field '${field}' must be an accumulator object`);
      const op = Object.keys(acc)[0], arg = acc[op];
      const vals = g.docs.map((d) => expr(d, arg));
      const nums = vals.filter((v): v is number => typeof v === 'number');
      switch (op) {
        case '$sum': o[field] = nums.reduce((s, v) => s + v, 0); break;
        case '$avg': o[field] = nums.length ? Math.round((nums.reduce((s, v) => s + v, 0) / nums.length) * 1e4) / 1e4 : null; break;
        case '$min': o[field] = vals.filter((v) => v !== null).reduce<Value>((a, b) => (a === null || cmpM(b, a) < 0 ? b : a), null); break;
        case '$max': o[field] = vals.filter((v) => v !== null).reduce<Value>((a, b) => (a === null || cmpM(b, a) > 0 ? b : a), null); break;
        case '$first': o[field] = vals[0] ?? null; break;
        case '$last': o[field] = vals[vals.length - 1] ?? null; break;
        case '$push': o[field] = vals; break;
        case '$addToSet': o[field] = [...new Map(vals.map((v) => [JSON.stringify(v), v])).values()]; break;
        case '$count': o[field] = vals.length; break;
        default: throw new BackendError('query', `Unsupported accumulator ${op} in the demo engine`);
      }
    }
    out.push(o);
  }
  return out;
}

function aggregate(docs: Doc[], pipeline: Value): Doc[] {
  if (!Array.isArray(pipeline)) throw new BackendError('query', 'aggregate() expects an array of stages');
  let cur = docs;
  for (const st of pipeline) {
    if (!isObj(st) || Object.keys(st).length !== 1) throw new BackendError('query', 'Each pipeline stage must have exactly one operator');
    const op = Object.keys(st)[0], arg = st[op];
    switch (op) {
      case '$match': cur = cur.filter((d) => matches(d, arg)); break;
      case '$group': cur = group(cur, arg as Record<string, Value>); break;
      case '$sort': cur = sortDocs(cur, arg); break;
      case '$limit': cur = cur.slice(0, Number(arg)); break;
      case '$skip': cur = cur.slice(Number(arg)); break;
      case '$project': cur = cur.map((d) => project(d, arg)); break;
      case '$count': cur = [{ [String(arg)]: cur.length }]; break;
      case '$sortByCount': cur = sortDocs(group(cur, { _id: arg, count: { $sum: 1 } }), { count: -1 }); break;
      case '$addFields': case '$set': cur = cur.map((d) => { const o = clone(d); for (const [k, v] of Object.entries(arg as Record<string, Value>)) setPath(o, k, expr(d, v)); return o; }); break;
      case '$unwind': {
        const path = String(isObj(arg) ? arg.path : arg).replace(/^\$/, '');
        cur = cur.flatMap((d) => { const v = getOne(d, path); if (!Array.isArray(v)) return v === null ? [] : [d]; return v.map((x) => { const o = clone(d); setPath(o, path, x); return o; }); });
        break;
      }
      default: throw new BackendError('query', `Pipeline stage ${op} is not supported by the demo engine`);
    }
  }
  return cur;
}

// ---------------------------------------------------------------------------------------------
// Results and schema inference
// ---------------------------------------------------------------------------------------------
function bsonType(v: Value): string {
  if (v === null) return 'null';
  if (typeof v === 'boolean') return 'bool';
  if (typeof v === 'number') return Number.isInteger(v) ? 'int' : 'double';
  if (typeof v === 'string') return 'string';
  if (Array.isArray(v)) return 'array';
  if ('$oid' in v) return 'objectId';
  if ('$date' in v) return 'date';
  return 'object';
}

function columnsOf(docs: Doc[]): { name: string; dataType: string }[] {
  const types = new Map<string, Map<string, number>>();
  for (const d of docs.slice(0, 300)) for (const [k, v] of Object.entries(d)) {
    const m = types.get(k) ?? new Map<string, number>(); types.set(k, m);
    const t = bsonType(v); m.set(t, (m.get(t) ?? 0) + 1);
  }
  const names = [...types.keys()].sort((a, b) => (a === '_id' ? -1 : b === '_id' ? 1 : 0));
  return names.map((name) => {
    const m = types.get(name)!;
    const best = [...m.entries()].filter(([t]) => t !== 'null').sort((a, b) => b[1] - a[1])[0]?.[0] ?? 'null';
    return { name, dataType: best };
  });
}

function docsResult(docs: Doc[], statement: string, limit: number, ms: number): QueryResult {
  const truncated = docs.length > limit;
  const shown = truncated ? docs.slice(0, limit) : docs;
  const cols = columnsOf(shown);
  return { columns: cols, rows: shown.map((d) => cols.map((c) => (d[c.name] === undefined ? null : clone(d[c.name])))), durationMs: ms, truncated, statement };
}
const scalarResult = (name: string, dataType: string, value: Value, statement: string): QueryResult =>
  ({ columns: [{ name, dataType }], rows: [[value]], durationMs: 0, truncated: false, statement });
const writeResult = (n: number, statement: string, notices?: string[]): QueryResult =>
  ({ columns: [], rows: [], rowsAffected: n, durationMs: 0, truncated: false, statement, notices });

// ---------------------------------------------------------------------------------------------
// Shell command execution
// ---------------------------------------------------------------------------------------------
interface Call { name: string; args: Value[] }

function readCalls(s: string, start: number): { calls: Call[]; end: number } {
  const calls: Call[] = [];
  let i = start;
  while (i < s.length) {
    while (/\s/.test(s[i] ?? '')) i++;
    if (s[i] !== '.') break;
    const m = /^\.\s*([A-Za-z_$][\w$]*)\s*\(/.exec(s.slice(i));
    if (!m) break;
    let j = i + m[0].length, depth = 1, q = '';
    for (; j < s.length && depth > 0; j++) {
      const ch = s[j];
      if (q) { if (ch === '\\') j++; else if (ch === q) q = ''; } else if (ch === '"' || ch === "'") q = ch;
      else if ('([{'.includes(ch)) depth++; else if (')]}'.includes(ch)) depth--;
    }
    if (depth) throw new BackendError('query', 'Unbalanced parentheses in the Mongo command');
    calls.push({ name: m[1], args: parseLit(s.slice(i + m[0].length, j - 1)) });
    i = j;
  }
  return { calls, end: i };
}

export function mongoExecute(mdb: MongoDb, text: string, dbName: string, limit: number, mutate: boolean): QueryResult[] {
  const t0 = performance.now();
  const src = text.trim().replace(/;+\s*$/, '');
  const ms = (): number => Math.round((performance.now() - t0) * 10) / 10;
  const db = mdb.dbs.get(dbName) ?? new Map<string, Doc[]>();
  let m: RegExpExecArray | null;
  if (/^show\s+(dbs|databases)$/i.test(src)) return [{ columns: [{ name: 'name', dataType: 'string' }, { name: 'collections', dataType: 'int' }], rows: [...mdb.dbs.entries()].map(([n, c]) => [n, c.size]), durationMs: ms(), truncated: false, statement: src }];
  if (/^show\s+(collections|tables)$/i.test(src) || /^db\.getCollectionNames\(\)$/.test(src)) return [{ columns: [{ name: 'name', dataType: 'string' }], rows: [...db.keys()].map((n) => [n]), durationMs: ms(), truncated: false, statement: src }];
  if (/^use\s+\w+$/i.test(src)) return [writeResult(0, src, ['Switched context. In the demo, pick the database in the sidebar instead.'])];
  if (!(m = /^db\s*\.\s*(?:getCollection\(\s*["']([^"']+)["']\s*\)|([A-Za-z_$][\w$]*))/.exec(src))) {
    throw new BackendError('query', 'The demo engine understands shell commands such as db.users.find({"plan": "pro"}).limit(10), countDocuments, aggregate, insertOne, updateMany and deleteMany. Connect a real database for full Mongo support.');
  }
  const collName = m[1] ?? m[2];
  if (m[2] === 'stats' || m[2] === 'runCommand') throw new BackendError('query', 'The demo engine does not support database commands.');
  const { calls, end } = readCalls(src, m[0].length);
  if (!calls.length || src.slice(end).trim()) throw new BackendError('query', `Could not parse the Mongo command near "${src.slice(end, end + 20)}"`);
  const docs = db.get(collName);
  if (!docs && !['insertOne', 'insertMany'].includes(calls[0].name)) throw new BackendError('query', `Collection "${collName}" does not exist in database "${dbName}"`);
  const coll = docs ?? (mutate ? (db.set(collName, []), db.get(collName)!) : []);
  const [head, ...chain] = calls;
  const filter = head.args[0] ?? {};
  const spec = (n: string): Value | undefined => chain.find((c) => c.name === n)?.args[0];

  switch (head.name) {
    case 'find': case 'findOne': {
      let out = coll.filter((d) => matches(d, filter));
      if (spec('sort')) out = sortDocs(out, spec('sort')!);
      if (spec('skip')) out = out.slice(Number(spec('skip')));
      const lim = head.name === 'findOne' ? 1 : spec('limit') !== undefined ? Number(spec('limit')) : undefined;
      if (lim) out = out.slice(0, lim);
      if (chain.some((c) => c.name === 'count' || c.name === 'itcount')) return [scalarResult('count', 'int', out.length, src)];
      const proj = head.args[1] ?? spec('projection') ?? spec('project');
      if (proj) out = out.map((d) => project(d, proj));
      return [docsResult(out, src, limit, ms())];
    }
    case 'countDocuments': case 'count': return [scalarResult('count', 'int', coll.filter((d) => matches(d, filter)).length, src)];
    case 'estimatedDocumentCount': return [scalarResult('count', 'int', coll.length, src)];
    case 'distinct': {
      const field = String(head.args[0]);
      const seen = new Map<string, Value>();
      for (const d of coll.filter((x) => matches(x, head.args[1] ?? {}))) for (const v of getAll(d, field.split('.'))) for (const x of Array.isArray(v) ? v : [v]) seen.set(JSON.stringify(x), x);
      return [{ columns: [{ name: field, dataType: 'mixed' }], rows: [...seen.values()].map((v) => [v]), durationMs: ms(), truncated: false, statement: src }];
    }
    case 'aggregate': return [docsResult(aggregate(coll, head.args[0]), src, limit, ms())];
    case 'insertOne': case 'insertMany': {
      const list = head.name === 'insertOne' ? [head.args[0]] : (head.args[0] as Value[]);
      if (!list || list.some((x) => !isObj(x))) throw new BackendError('query', `${head.name} expects a document${head.name === 'insertMany' ? ' array' : ''}`);
      const rnd = new Rand(Math.floor(Math.random() * 1e9));
      for (const d of list as Doc[]) coll.push({ _id: oid(objectId(REF_NOW, coll.length + 1, rnd)), ...clone(d) });
      return [writeResult(list.length, src)];
    }
    case 'updateOne': case 'updateMany': {
      const upd = head.args[1];
      if (!isObj(upd)) throw new BackendError('query', `${head.name} expects an update document`);
      const targets = coll.filter((d) => matches(d, filter));
      const hit = head.name === 'updateOne' ? targets.slice(0, 1) : targets;
      for (const d of hit) applyUpdate(d, upd);
      return [writeResult(hit.length, src)];
    }
    case 'deleteOne': case 'deleteMany': case 'remove': {
      const targets = coll.filter((d) => matches(d, filter));
      const hit = new Set(head.name === 'deleteOne' ? targets.slice(0, 1) : targets);
      const keep = coll.filter((d) => !hit.has(d));
      coll.length = 0; coll.push(...keep);
      return [writeResult(hit.size, src)];
    }
    case 'drop': db.delete(collName); return [writeResult(0, src, [`Collection "${collName}" dropped`])];
    default: throw new BackendError('query', `db.${collName}.${head.name}() is not supported by the demo engine`);
  }
}

function applyUpdate(doc: Doc, upd: Record<string, Value>): void {
  if (!Object.keys(upd).some((k) => k.startsWith('$'))) { // replacement
    const id = doc._id;
    for (const k of Object.keys(doc)) delete doc[k];
    Object.assign(doc, { _id: id }, clone(upd));
    return;
  }
  for (const [op, arg] of Object.entries(upd)) {
    if (!isObj(arg)) throw new BackendError('query', `${op} expects an object`);
    for (const [path, v] of Object.entries(arg)) {
      switch (op) {
        case '$set': setPath(doc, path, clone(v)); break;
        case '$unset': unsetPath(doc, path); break;
        case '$inc': setPath(doc, path, (Number(getOne(doc, path)) || 0) + Number(v)); break;
        case '$push': { const a = getOne(doc, path); setPath(doc, path, [...(Array.isArray(a) ? a : []), clone(v)]); break; }
        case '$addToSet': { const a = getOne(doc, path); const arr = Array.isArray(a) ? a : []; if (!arr.some((x) => eqM(x, v))) arr.push(clone(v)); setPath(doc, path, arr); break; }
        case '$pull': { const a = getOne(doc, path); if (Array.isArray(a)) setPath(doc, path, a.filter((x) => !eqM(x, v))); break; }
        default: throw new BackendError('query', `Update operator ${op} is not supported by the demo engine`);
      }
    }
  }
}

export function mongoClassify(text: string): SafetyReport {
  const reasons: string[] = [];
  const destructiveRe = /\.\s*(deleteMany|remove|updateMany)\s*\(\s*(\{\s*\})?\s*[,)]/;
  const writes = /\.\s*(insert\w*|update\w*|delete\w*|replaceOne|remove|drop|bulkWrite|findOneAnd(?:Update|Delete|Replace)|createIndex|dropIndex|renameCollection)\s*\(/.test(text);
  let destructive = false;
  let m: RegExpExecArray | null;
  if ((m = /\.\s*(drop|dropDatabase)\s*\(/.exec(text))) { destructive = true; reasons.push(`${m[1]}() removes ${m[1] === 'drop' ? 'the whole collection' : 'the database'}`); }
  if ((m = destructiveRe.exec(text))) { destructive = true; reasons.push(`${m[1]}() with an empty filter affects every document`); }
  return { destructive, writes, reasons };
}

// ---------------------------------------------------------------------------------------------
// Schema, grid
// ---------------------------------------------------------------------------------------------
const collectionAt = (mdb: MongoDb, path: ObjectPath): Doc[] => {
  const docs = mdb.dbs.get(path[0])?.get(path[1]);
  if (!docs) throw new BackendError('not_found', `Collection ${path.join('.')} does not exist`);
  return docs;
};
const EXTRA_INDEXES: Record<string, [string, string[], boolean][]> = {
  users: [['email_1', ['email'], true], ['plan_1_createdAt_-1', ['plan', 'createdAt'], false]],
  sessions: [['token_1', ['token'], true], ['expiresAt_1', ['expiresAt'], false]],
  audit_log: [['ts_-1', ['ts'], false], ['actor_1_action_1', ['actor', 'action'], false]],
};

export function mongoListChildren(mdb: MongoDb, path: ObjectPath): SchemaNode[] {
  if (!path.length) return [...mdb.dbs.entries()].map(([name, c]) => ({ name, kind: 'database', path: [name], hasChildren: true, detail: `${c.size} collections` }));
  const db = mdb.dbs.get(path[0]);
  if (!db) throw new BackendError('not_found', `Unknown database "${path[0]}"`);
  if (path.length > 1) return [];
  return [...db.entries()].map(([name, d]) => ({ name, kind: 'collection', path: [path[0], name], hasChildren: false, detail: `${d.length.toLocaleString('en-US')} docs` }));
}

export function mongoDescribe(mdb: MongoDb, path: ObjectPath): TableInfo {
  const docs = collectionAt(mdb, path);
  const columns: ColumnInfo[] = columnsOf(docs).map((c) => ({ name: c.name, dataType: c.dataType, nullable: c.name !== '_id', isPrimaryKey: c.name === '_id' }));
  return {
    path, kind: 'collection', columns, primaryKey: ['_id'], rowEstimate: docs.length, ddl: null,
    indexes: [{ name: '_id_', columns: ['_id'], unique: true, primary: true }, ...(EXTRA_INDEXES[path[1]] ?? []).map(([name, cols, unique]) => ({ name, columns: cols, unique, primary: false }))],
  };
}
export const mongoDescribeSchema = (mdb: MongoDb, path: ObjectPath): TableInfo[] =>
  [...(mdb.dbs.get(path[0]) ?? new Map<string, Doc[]>()).keys()].map((c) => mongoDescribe(mdb, [path[0], c]));

function docPredicate(f: Filter): (d: Doc) => boolean {
  if (f.op === 'raw') { const q: Value = isObj(f.value ?? null) ? (f.value as Value) : (parseLit(String(f.value ?? '{}'))[0] ?? {}); return (d) => matches(d, q); }
  const parts = f.column.split('.');
  const val = f.value ?? null;
  const vals = (d: Doc): Value[] => getAll(d, parts);
  const str = (v: Value): string => String(unwrap(v) !== null && typeof unwrap(v) === 'object' ? JSON.stringify(unwrap(v)) : unwrap(v)).toLowerCase();
  const any = (fn: (x: Value) => boolean) => (d: Doc): boolean => vals(d).some((x) => x !== null && fn(x));
  switch (f.op) {
    case 'eq': return (d) => matchOps(vals(d), { $eq: val });
    case 'neq': return (d) => !matchOps(vals(d), { $eq: val });
    case 'gt': return any((x) => cmpM(x, val) > 0);
    case 'gte': return any((x) => cmpM(x, val) >= 0);
    case 'lt': return any((x) => cmpM(x, val) < 0);
    case 'lte': return any((x) => cmpM(x, val) <= 0);
    case 'contains': return any((x) => str(x).includes(str(val)));
    case 'starts_with': return any((x) => str(x).startsWith(str(val)));
    case 'ends_with': return any((x) => str(x).endsWith(str(val)));
    case 'is_null': return (d) => vals(d).every((x) => x === null);
    case 'not_null': return any(() => true);
    case 'in': { const list = Array.isArray(val) ? val : [val]; return (d) => matchOps(vals(d), { $in: list }); }
  }
}

export function mongoFetchRows(mdb: MongoDb, path: ObjectPath, req: BrowseRequest): BrowseResult {
  const t0 = performance.now();
  let docs = collectionAt(mdb, path);
  if (req.filters.length) { const ps = req.filters.map(docPredicate); docs = docs.filter((d) => ps.every((p) => p(d))); }
  if (req.sort.length) docs = sortDocs(docs, Object.fromEntries(req.sort.map((s) => [s.column, s.dir === 'desc' ? -1 : 1])));
  const cols = columnsOf(collectionAt(mdb, path));
  const page = docs.slice(req.offset, req.offset + req.limit);
  const filterText = req.filters.length ? JSON.stringify(Object.fromEntries(req.filters.filter((f) => f.op === 'eq').map((f) => [f.column, f.value]))) : '{}';
  return {
    columns: cols, rows: page.map((d) => cols.map((c) => (d[c.name] === undefined ? null : clone(d[c.name])))), totalRows: docs.length,
    durationMs: Math.round((performance.now() - t0) * 10) / 10, truncated: req.offset + req.limit < docs.length,
    statement: `db.${path[1]}.find(${filterText})${req.sort.length ? `.sort(${JSON.stringify(Object.fromEntries(req.sort.map((s) => [s.column, s.dir === 'desc' ? -1 : 1])))})` : ''}.skip(${req.offset}).limit(${req.limit})`,
  };
}

export function mongoApplyChanges(mdb: MongoDb, path: ObjectPath, changes: RowChange[], dryRun: boolean): ApplyResult {
  const docs = collectionAt(mdb, path);
  const c = `db.${path[1]}`;
  const statements = changes.map((ch) => ch.type === 'insert' ? `${c}.insertOne(${JSON.stringify(ch.values)});`
    : ch.type === 'update' ? `${c}.updateOne(${JSON.stringify(ch.key)}, ${JSON.stringify({ $set: ch.set })});` : `${c}.deleteOne(${JSON.stringify(ch.key)});`);
  if (dryRun) return { statements, applied: 0 };
  let applied = 0;
  const rnd = new Rand(Math.floor(Math.random() * 1e9));
  for (const ch of changes) {
    if (ch.type === 'insert') { docs.push({ _id: oid(objectId(REF_NOW, docs.length + 1, rnd)), ...clone(ch.values) }); applied++; continue; }
    const i = docs.findIndex((d) => matches(d, ch.key));
    if (i < 0) continue;
    if (ch.type === 'update') applyUpdate(docs[i], { $set: ch.set }); else docs.splice(i, 1);
    applied++;
  }
  return { statements, applied };
}

export { COUNTRY_NAMES };
