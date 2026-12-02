// In-memory Redis: demo keys, glob scanning, key inspection/editing and a command interpreter.
import { BackendError } from '../types';
import type { BrowseRequest, BrowseResult, KeyInspect, ObjectPath, QueryResult, SafetyReport, SchemaNode, TableInfo, Value } from '../types';
import type { RedisDb, RedisEntry, RedisType, RedisValue, StreamEntry } from './model';
import { COUNTRIES, FIRST, LAST, REF_NOW, Rand, slug } from './rand';

const HOUR = 3600;
const NOW0 = Date.now();

export function buildRedis(): RedisDb {
  const r = new Rand(81);
  const d0 = new Map<string, RedisEntry>();
  const put = (key: string, type: RedisType, value: RedisValue, ttl: number | null = null): void => { d0.set(key, { type, value, expiresAt: ttl === null ? null : NOW0 + ttl * 1000 }); };
  for (let i = 0; i < 80; i++) {
    const first = r.pick(FIRST), last = r.pick(LAST);
    put(`user:${1001 + i}:profile`, 'hash', { id: String(1001 + i), name: `${first} ${last}`, email: `${slug(first + ' ' + last)}@example.com`, plan: r.pick(['free', 'pro', 'team']), country: r.weighted(COUNTRIES), last_login: new Date(REF_NOW - r.int(0, 20) * 86_400_000).toISOString() });
  }
  for (let i = 0; i < 60; i++) {
    const tok = r.hex(16);
    put(`session:${tok}`, 'string', JSON.stringify({ userId: 1001 + r.int(0, 79), ip: `${r.int(11, 203)}.${r.int(0, 255)}.${r.int(0, 255)}.${r.int(1, 254)}`, createdAt: new Date(REF_NOW - r.int(0, 3600) * 1000).toISOString(), scopes: ['read', ...(r.bool(0.3) ? ['write'] : [])] }), r.int(1, 24) * HOUR);
  }
  const job = (kind: string): string => JSON.stringify({ id: r.hex(8), kind, to: `${slug(r.pick(FIRST))}@example.com`, attempts: r.int(0, 2), enqueuedAt: new Date(REF_NOW - r.int(0, 600) * 1000).toISOString() });
  put('queue:emails', 'list', Array.from({ length: 40 }, () => job(r.pick(['welcome', 'receipt', 'password_reset', 'digest']))));
  put('queue:webhooks', 'list', Array.from({ length: 15 }, () => JSON.stringify({ id: r.hex(8), url: 'https://hooks.example.com/' + r.hex(6), event: r.pick(['order.paid', 'user.created']) })));
  put('queue:dead', 'list', Array.from({ length: 3 }, () => job('welcome')));
  const HANDLE_A = ['Shadow', 'Pixel', 'Nova', 'Turbo', 'Cosmic', 'Neon', 'Frost', 'Rogue', 'Blaze', 'Echo', 'Vortex', 'Lunar', 'Iron', 'Swift', 'Hyper', 'Mystic'];
  const HANDLE_B = ['Fox', 'Wolf', 'Ninja', 'Falcon', 'Drift', 'Knight', 'Viper', 'Raven', 'Comet', 'Golem', 'Tiger', 'Pilot', 'Racer', 'Mage', 'Ghost', 'Hawk'];
  const players = [...new Set(Array.from({ length: 80 }, () => `${r.pick(HANDLE_A)}${r.pick(HANDLE_B)}${r.bool(0.5) ? r.int(1, 99) : ''}`))].slice(0, 50);
  put('leaderboard:weekly', 'zset', players.map((p): [string, number] => [p, r.int(100, 9800)]).sort((a, b) => a[1] - b[1]));
  put('leaderboard:alltime', 'zset', players.map((p): [string, number] => [p, r.int(5000, 250000)]).sort((a, b) => a[1] - b[1]));
  const tags = ['javascript', 'rust', 'postgres', 'svelte', 'devops', 'ai', 'databases', 'design', 'security', 'cloud', 'testing', 'mobile', 'open-source', 'performance', 'typescript', 'kubernetes', 'redis', 'graphql', 'linux', 'career', 'data', 'ux', 'api', 'ci', 'wasm'];
  put('tags:popular', 'set', tags);
  for (let i = 0; i < 4; i++) put(`tags:user:${1001 + i}`, 'set', r.sample(tags, 5));
  const entries: StreamEntry[] = Array.from({ length: 40 }, (_x, i) => ({ id: `${REF_NOW - (40 - i) * 60_000}-0`, fields: { order_id: String(19960 + i), user_id: String(1001 + r.int(0, 79)), total: (r.float(9, 400)).toFixed(2), status: r.pick(['paid', 'paid', 'pending']) } }));
  put('stream:orders', 'stream', entries);
  put('config:feature_flags', 'string', JSON.stringify({ newCheckout: true, aiSearch: false, darkMode: true, betaExports: { enabled: true, rollout: 0.25 } }));
  put('config:maintenance', 'string', 'false');
  put('config:version', 'string', '2026.12.1');
  for (let i = 0; i < 45; i++) put(`rate:ip:${r.int(11, 203)}.${r.int(0, 255)}.${r.int(0, 255)}.${r.int(1, 254)}`, 'string', String(r.int(1, 120)), r.int(10, 60) * 60);
  for (let i = 0; i < 40; i++) put(`cache:product:${i + 1}`, 'string', JSON.stringify({ id: i + 1, name: `Product ${i + 1}`, price: r.int(900, 34000) / 100 }), r.int(5, 90) * 60);
  for (let i = 0; i < 14; i++) put(`counter:pageviews:${new Date(REF_NOW - i * 86_400_000).toISOString().slice(0, 10).replace(/-/g, '')}`, 'string', String(r.int(2000, 90000)));
  put('lock:billing-run', 'string', r.hex(12), 90);
  put('lock:report-export', 'string', r.hex(12), 240);
  put('version', 'string', '1');
  const d1 = new Map<string, RedisEntry>();
  for (let i = 0; i < 6; i++) d1.set(`celery:task:${r.hex(6)}`, { type: 'string', value: JSON.stringify({ state: r.pick(['SUCCESS', 'PENDING', 'FAILURE']) }), expiresAt: NOW0 + 3600_000 });
  return { dbs: new Map([['0', d0], ['1', d1]]) };
}

const WRONGTYPE = (): BackendError => new BackendError('query', 'WRONGTYPE Operation against a key holding the wrong kind of value');

function purge(m: Map<string, RedisEntry>): void {
  const now = Date.now();
  for (const [k, e] of m) if (e.expiresAt !== null && e.expiresAt <= now) m.delete(k);
}
function keyspace(rdb: RedisDb, db: string, create = false): Map<string, RedisEntry> {
  let m = rdb.dbs.get(db);
  if (!m) { if (!create && !/^\d+$/.test(db)) throw new BackendError('not_found', `Unknown Redis database "${db}"`); m = new Map(); rdb.dbs.set(db, m); }
  purge(m);
  return m;
}
const ttlOf = (e: RedisEntry): number | null => (e.expiresAt === null ? null : Math.max(0, Math.round((e.expiresAt - Date.now()) / 1000)));

export function globRe(pattern: string): RegExp {
  let re = '';
  for (let i = 0; i < pattern.length; i++) {
    const ch = pattern[i];
    if (ch === '*') re += '.*';
    else if (ch === '?') re += '.';
    else if (ch === '[') { const e = pattern.indexOf(']', i); if (e < 0) re += '\\['; else { re += '[' + pattern.slice(i + 1, e).replace(/^\^/, '^').replace(/\\/g, '\\\\') + ']'; i = e; } }
    else if (ch === '\\' && i + 1 < pattern.length) re += pattern[++i].replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    else re += ch.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  }
  return new RegExp('^' + re + '$', 's');
}

const size = (e: RedisEntry): number => (typeof e.value === 'string' ? e.value.length : JSON.stringify(e.value).length);
const length = (e: RedisEntry): number | null => (typeof e.value === 'string' ? e.value.length : Array.isArray(e.value) ? e.value.length : Object.keys(e.value).length);

function keyNode(db: string, key: string, e: RedisEntry, name = key): SchemaNode {
  const len = length(e), t = ttlOf(e);
  const detail = [e.type === 'string' ? `${len} B` : `${len} ${e.type === 'hash' ? 'fields' : 'items'}`, t === null ? null : `ttl ${fmtTtl(t)}`].filter(Boolean).join(' · ');
  return { name, kind: 'key', path: [db, key], hasChildren: false, subtype: e.type, detail };
}
export const fmtTtl = (s: number): string => (s >= 3600 ? `${Math.round(s / 3600)}h` : s >= 60 ? `${Math.round(s / 60)}m` : `${s}s`);

export function redisListChildren(rdb: RedisDb, path: ObjectPath): SchemaNode[] {
  if (!path.length) return [...rdb.dbs.keys()].filter((k) => { purge(rdb.dbs.get(k)!); return rdb.dbs.get(k)!.size > 0; }).map((k) => ({ name: k, kind: 'keyspace', path: [k], hasChildren: true, detail: `${rdb.dbs.get(k)!.size} keys` }));
  const [db, ...segs] = path;
  const ks = keyspace(rdb, db);
  const prefix = segs.length ? segs.join(':') + ':' : '';
  const groups = new Map<string, number>();
  const leaves: SchemaNode[] = [];
  for (const [key, e] of [...ks.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    if (!key.startsWith(prefix)) continue;
    const rest = key.slice(prefix.length), i = rest.indexOf(':');
    if (i < 0) leaves.push(keyNode(db, key, e, prefix ? rest : key));
    else groups.set(rest.slice(0, i), (groups.get(rest.slice(0, i)) ?? 0) + 1);
  }
  const g: SchemaNode[] = [...groups.entries()].map(([name, n]) => ({ name, kind: 'keygroup', path: [db, ...segs, name], hasChildren: true, detail: `${n} keys` }));
  return [...g, ...leaves].slice(0, 500);
}

export function redisScan(rdb: RedisDb, db: string, pattern: string, cursor: string, count: number): { keys: SchemaNode[]; cursor: string } {
  const ks = keyspace(rdb, db);
  const re = globRe(pattern || '*');
  const all = [...ks.keys()].sort();
  let i = Number(cursor) || 0;
  const keys: SchemaNode[] = [];
  while (i < all.length && keys.length < Math.max(1, count)) { if (re.test(all[i])) keys.push(keyNode(db, all[i], ks.get(all[i])!)); i++; }
  return { keys, cursor: i >= all.length ? '0' : String(i) };
}

function toInspect(key: string, e: RedisEntry): KeyInspect {
  return { key, type: e.type, ttl: ttlOf(e), sizeBytes: size(e), length: length(e), value: e.value as Value };
}
export function redisInspect(rdb: RedisDb, path: ObjectPath): KeyInspect {
  const e = keyspace(rdb, path[0]).get(path[1]);
  if (!e) return { key: path[1], type: 'none', ttl: null, value: null };
  return toInspect(path[1], e);
}
export function redisSetKey(rdb: RedisDb, path: ObjectPath, v: KeyInspect): void {
  const ks = keyspace(rdb, path[0], true);
  let type: RedisType, value: RedisValue;
  const raw = v.value;
  switch (v.type) {
    case 'string': type = 'string'; value = typeof raw === 'string' ? raw : JSON.stringify(raw); break;
    case 'json': type = 'string'; value = JSON.stringify(raw); break;
    case 'hash': type = 'hash'; value = Object.fromEntries(Object.entries((raw ?? {}) as Record<string, Value>).map(([k, x]) => [k, typeof x === 'string' ? x : JSON.stringify(x)])); break;
    case 'list': type = 'list'; value = (raw as Value[]).map((x) => (typeof x === 'string' ? x : JSON.stringify(x))); break;
    case 'set': type = 'set'; value = [...new Set((raw as Value[]).map((x) => (typeof x === 'string' ? x : JSON.stringify(x))))]; break;
    case 'zset': type = 'zset'; value = (raw as Value[][]).map((p): [string, number] => [String(p[0]), Number(p[1])]).sort((a, b) => a[1] - b[1]); break;
    case 'stream': type = 'stream'; value = raw as unknown as StreamEntry[]; break;
    default: throw new BackendError('unsupported', 'Cannot store a key of type "none"');
  }
  ks.set(path[1], { type, value, expiresAt: v.ttl === null || v.ttl === undefined ? null : Date.now() + v.ttl * 1000 });
}
export function redisDeleteKey(rdb: RedisDb, path: ObjectPath): void {
  if (!keyspace(rdb, path[0]).delete(path[1])) throw new BackendError('not_found', `Key "${path[1]}" does not exist`);
}

export function redisDescribe(rdb: RedisDb, path: ObjectPath): TableInfo {
  const ks = keyspace(rdb, path[0]);
  const cols = ['key', 'type', 'ttl', 'size'].map((name, i) => ({ name, dataType: ['string', 'string', 'integer', 'integer'][i], nullable: i === 2, isPrimaryKey: i === 0 }));
  return { path, kind: path.length > 1 ? 'key' : 'keyspace', columns: cols, indexes: [], primaryKey: ['key'], rowEstimate: ks.size, ddl: null };
}

/** Browsing a keyspace as a table: one row per key. */
export function redisFetchRows(rdb: RedisDb, path: ObjectPath, req: BrowseRequest): BrowseResult {
  const ks = keyspace(rdb, path[0]);
  let rows: Value[][] = [...ks.entries()].map(([k, e]) => [k, e.type, ttlOf(e), size(e)]);
  for (const f of req.filters) {
    const i = ['key', 'type', 'ttl', 'size'].indexOf(f.column);
    if (f.op === 'raw') { const re = globRe(String(f.value)); rows = rows.filter((r) => re.test(String(r[0]))); continue; }
    if (i < 0) continue;
    const v = String(f.value ?? '').toLowerCase();
    rows = rows.filter((r) => { const x = String(r[i] ?? '').toLowerCase(); return f.op === 'eq' ? x === v : f.op === 'neq' ? x !== v : f.op === 'contains' ? x.includes(v) : f.op === 'starts_with' ? x.startsWith(v) : f.op === 'ends_with' ? x.endsWith(v) : f.op === 'is_null' ? r[i] === null : f.op === 'not_null' ? r[i] !== null : true; });
  }
  for (const s of req.sort.slice().reverse()) {
    const i = ['key', 'type', 'ttl', 'size'].indexOf(s.column);
    if (i >= 0) rows.sort((a, b) => ((a[i] ?? -1) < (b[i] ?? -1) ? -1 : (a[i] ?? -1) > (b[i] ?? -1) ? 1 : 0) * (s.dir === 'desc' ? -1 : 1));
  }
  const total = rows.length;
  return { columns: [{ name: 'key', dataType: 'string' }, { name: 'type', dataType: 'string' }, { name: 'ttl', dataType: 'integer' }, { name: 'size', dataType: 'integer' }], rows: rows.slice(req.offset, req.offset + req.limit), totalRows: total, durationMs: 1, truncated: req.offset + req.limit < total, statement: `SCAN 0 MATCH * COUNT ${req.limit}` };
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------
function tokenizeCmd(line: string): string[] {
  const out: string[] = [];
  const re = /"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|(\S+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(line))) out.push((m[1] ?? m[2] ?? m[3]).replace(/\\(["'\\])/g, '$1').replace(/\\n/g, '\n'));
  return out;
}
const table = (cols: string[], rows: Value[][], statement: string): QueryResult =>
  ({ columns: cols.map((name) => ({ name, dataType: 'string' })), rows, durationMs: 0, truncated: false, statement });
const one = (v: Value, statement: string): QueryResult => table(['result'], [[v]], statement);
const status = (s: string, statement: string): QueryResult => one(s, statement);
const WRITE_CMDS = new Set(['SET', 'SETEX', 'SETNX', 'DEL', 'UNLINK', 'EXPIRE', 'PEXPIRE', 'PERSIST', 'INCR', 'INCRBY', 'DECR', 'DECRBY', 'APPEND', 'HSET', 'HMSET', 'HDEL', 'HINCRBY', 'LPUSH', 'RPUSH', 'LPOP', 'RPOP',
  'LSET', 'LREM', 'SADD', 'SREM', 'SPOP', 'ZADD', 'ZREM', 'ZINCRBY', 'XADD', 'XDEL', 'FLUSHALL', 'FLUSHDB', 'RENAME', 'GETSET', 'MSET']);

export function redisClassify(text: string): SafetyReport {
  const reasons: string[] = [];
  let writes = false, destructive = false;
  for (const line of text.split(/\n/).map((l) => l.trim()).filter(Boolean)) {
    const [c, ...a] = tokenizeCmd(line), cmd = (c ?? '').toUpperCase();
    if (WRITE_CMDS.has(cmd)) writes = true;
    if (cmd === 'FLUSHALL' || cmd === 'FLUSHDB') { destructive = true; reasons.push(`${cmd} removes ${cmd === 'FLUSHALL' ? 'every key in every database' : 'every key in this database'}`); }
    if ((cmd === 'DEL' || cmd === 'UNLINK') && a.length > 5) { destructive = true; reasons.push(`${cmd} of ${a.length} keys`); }
  }
  return { destructive, writes, reasons };
}

export function redisExecute(rdb: RedisDb, text: string, db: string, limit: number): QueryResult[] {
  const lines = text.split(/\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith('#'));
  if (!lines.length) throw new BackendError('query', 'Empty command');
  let cur = db;
  return lines.map((line) => {
    const [c, ...a] = tokenizeCmd(line);
    const cmd = c.toUpperCase();
    if (cmd === 'SELECT') { cur = a[0] ?? '0'; keyspace(rdb, cur, true); return status('OK', line); }
    return runCmd(rdb, keyspace(rdb, cur, true), cmd, a, line, limit);
  });
}

const typed = <T extends RedisValue>(e: RedisEntry | undefined, type: RedisType): T | undefined => { if (!e) return undefined; if (e.type !== type) throw WRONGTYPE(); return e.value as T; };
const argErr = (cmd: string): BackendError => new BackendError('query', `ERR wrong number of arguments for '${cmd.toLowerCase()}' command`);
const range = (len: number, s: number, e: number): [number, number] => { const a = s < 0 ? Math.max(0, len + s) : s; const b = e < 0 ? len + e : e; return [a, Math.min(b, len - 1)]; };
const int = (s: string | undefined): number => { const n = Number(s); if (s === undefined || !Number.isInteger(n)) throw new BackendError('query', 'ERR value is not an integer or out of range'); return n; };

function runCmd(rdb: RedisDb, ks: Map<string, RedisEntry>, cmd: string, a: string[], line: string, limit: number): QueryResult {
  const need = (n: number): void => { if (a.length < n) throw argErr(cmd); };
  const entry = (k = a[0]): RedisEntry | undefined => ks.get(k);
  switch (cmd) {
    case 'PING': return status(a[0] ?? 'PONG', line);
    case 'ECHO': need(1); return one(a[0], line);
    case 'DBSIZE': return one(ks.size, line);
    case 'GET': { need(1); const v = typed<string>(entry(), 'string'); return one(v ?? null, line); }
    case 'MGET': need(1); return table(['key', 'value'], a.map((k) => [k, ks.get(k)?.type === 'string' ? (ks.get(k)!.value as string) : null]), line);
    case 'SET': case 'SETEX': case 'SETNX': case 'GETSET': {
      need(2);
      let key = a[0], val = a[1], ttl: number | null = null;
      if (cmd === 'SETEX') { need(3); ttl = int(a[1]); val = a[2]; }
      let nx = cmd === 'SETNX', xx = false;
      for (let i = 2; i < a.length && cmd === 'SET'; i++) {
        const o = a[i].toUpperCase();
        if (o === 'EX') ttl = int(a[++i]); else if (o === 'PX') ttl = int(a[++i]) / 1000; else if (o === 'NX') nx = true; else if (o === 'XX') xx = true;
      }
      const prev = ks.get(key);
      if ((nx && prev) || (xx && !prev)) return one(cmd === 'SETNX' ? 0 : null, line);
      ks.set(key, { type: 'string', value: val, expiresAt: ttl === null ? null : Date.now() + ttl * 1000 });
      return cmd === 'SETNX' ? one(1, line) : cmd === 'GETSET' ? one((prev?.value as string) ?? null, line) : status('OK', line);
    }
    case 'DEL': case 'UNLINK': { need(1); let n = 0; for (const k of a) if (ks.delete(k)) n++; return one(n, line); }
    case 'EXISTS': need(1); return one(a.filter((k) => ks.has(k)).length, line);
    case 'TYPE': need(1); return status(entry()?.type ?? 'none', line);
    case 'TTL': case 'PTTL': { need(1); const e = entry(); if (!e) return one(-2, line); const t = ttlOf(e); return one(t === null ? -1 : cmd === 'TTL' ? t : t * 1000, line); }
    case 'EXPIRE': case 'PEXPIRE': { need(2); const e = entry(); if (!e) return one(0, line); e.expiresAt = Date.now() + int(a[1]) * (cmd === 'EXPIRE' ? 1000 : 1); return one(1, line); }
    case 'PERSIST': { need(1); const e = entry(); if (!e || e.expiresAt === null) return one(0, line); e.expiresAt = null; return one(1, line); }
    case 'INCR': case 'DECR': case 'INCRBY': case 'DECRBY': {
      need(1);
      const e = entry(); const cur = e ? Number(typed<string>(e, 'string')) : 0;
      if (isNaN(cur)) throw new BackendError('query', 'ERR value is not an integer or out of range');
      const by = cmd.endsWith('BY') ? int(a[1]) : 1;
      const next = cmd.startsWith('INC') ? cur + by : cur - by;
      ks.set(a[0], { type: 'string', value: String(next), expiresAt: e?.expiresAt ?? null });
      return one(next, line);
    }
    case 'APPEND': { need(2); const e = entry(); const v = (typed<string>(e, 'string') ?? '') + a[1]; ks.set(a[0], { type: 'string', value: v, expiresAt: e?.expiresAt ?? null }); return one(v.length, line); }
    case 'RENAME': { need(2); const e = entry(); if (!e) throw new BackendError('query', 'ERR no such key'); ks.delete(a[0]); ks.set(a[1], e); return status('OK', line); }
    case 'KEYS': {
      need(1); const re = globRe(a[0]);
      const keys = [...ks.keys()].filter((k) => re.test(k)).sort();
      return { ...table(['key'], keys.slice(0, limit).map((k) => [k]), line), truncated: keys.length > limit };
    }
    case 'SCAN': {
      need(1);
      let pat = '*', count = 10;
      for (let i = 1; i < a.length; i++) { const o = a[i].toUpperCase(); if (o === 'MATCH') pat = a[++i]; else if (o === 'COUNT') count = int(a[++i]); }
      const keys = [...ks.keys()].sort(); const re = globRe(pat);
      let i = Number(a[0]) || 0; const out: string[] = [];
      while (i < keys.length && out.length < count) { if (re.test(keys[i])) out.push(keys[i]); i++; }
      const res = table(['key'], out.map((k) => [k]), line);
      res.notices = [`next cursor: ${i >= keys.length ? 0 : i}`];
      return res;
    }
    case 'HGETALL': { need(1); const h = typed<Record<string, string>>(entry(), 'hash') ?? {}; return table(['field', 'value'], Object.entries(h), line); }
    case 'HGET': { need(2); return one(typed<Record<string, string>>(entry(), 'hash')?.[a[1]] ?? null, line); }
    case 'HKEYS': { need(1); return table(['field'], Object.keys(typed<Record<string, string>>(entry(), 'hash') ?? {}).map((k) => [k]), line); }
    case 'HLEN': { need(1); return one(Object.keys(typed<Record<string, string>>(entry(), 'hash') ?? {}).length, line); }
    case 'HSET': case 'HMSET': {
      need(3); if ((a.length - 1) % 2) throw argErr(cmd);
      const e = entry(); const h = typed<Record<string, string>>(e, 'hash') ?? {};
      let added = 0;
      for (let i = 1; i < a.length; i += 2) { if (!(a[i] in h)) added++; h[a[i]] = a[i + 1]; }
      if (!e) ks.set(a[0], { type: 'hash', value: h, expiresAt: null });
      return cmd === 'HMSET' ? status('OK', line) : one(added, line);
    }
    case 'HDEL': { need(2); const h = typed<Record<string, string>>(entry(), 'hash'); let n = 0; for (const f of a.slice(1)) if (h && f in h) { delete h[f]; n++; } return one(n, line); }
    case 'LRANGE': {
      need(3); const l = typed<string[]>(entry(), 'list') ?? []; const [s, e] = range(l.length, int(a[1]), int(a[2]));
      return table(['index', 'value'], l.slice(s, e + 1).map((v, i) => [s + i, v]), line);
    }
    case 'LLEN': need(1); return one((typed<string[]>(entry(), 'list') ?? []).length, line);
    case 'LPUSH': case 'RPUSH': {
      need(2); const e = entry(); const l = typed<string[]>(e, 'list') ?? [];
      for (const v of a.slice(1)) { if (cmd === 'LPUSH') l.unshift(v); else l.push(v); }
      if (!e) ks.set(a[0], { type: 'list', value: l, expiresAt: null });
      return one(l.length, line);
    }
    case 'LPOP': case 'RPOP': { need(1); const l = typed<string[]>(entry(), 'list'); const v = l?.length ? (cmd === 'LPOP' ? l.shift()! : l.pop()!) : null; if (l && !l.length) ks.delete(a[0]); return one(v, line); }
    case 'SMEMBERS': { need(1); return table(['member'], (typed<string[]>(entry(), 'set') ?? []).map((m) => [m]), line); }
    case 'SCARD': need(1); return one((typed<string[]>(entry(), 'set') ?? []).length, line);
    case 'SISMEMBER': need(2); return one((typed<string[]>(entry(), 'set') ?? []).includes(a[1]) ? 1 : 0, line);
    case 'SADD': { need(2); const e = entry(); const s = typed<string[]>(e, 'set') ?? []; let n = 0; for (const v of a.slice(1)) if (!s.includes(v)) { s.push(v); n++; } if (!e) ks.set(a[0], { type: 'set', value: s, expiresAt: null }); return one(n, line); }
    case 'SREM': { need(2); const s = typed<string[]>(entry(), 'set'); let n = 0; if (s) for (const v of a.slice(1)) { const i = s.indexOf(v); if (i >= 0) { s.splice(i, 1); n++; } } return one(n, line); }
    case 'ZRANGE': case 'ZREVRANGE': {
      need(3); let z = (typed<[string, number][]>(entry(), 'zset') ?? []).slice();
      if (cmd === 'ZREVRANGE' || a.some((x) => x.toUpperCase() === 'REV')) z = z.reverse();
      const [s, e] = range(z.length, int(a[1]), int(a[2]));
      const withScores = a.some((x) => x.toUpperCase() === 'WITHSCORES');
      return withScores ? table(['member', 'score'], z.slice(s, e + 1).map(([m, sc]) => [m, sc]), line) : table(['member'], z.slice(s, e + 1).map(([m]) => [m]), line);
    }
    case 'ZCARD': need(1); return one((typed<[string, number][]>(entry(), 'zset') ?? []).length, line);
    case 'ZSCORE': { need(2); return one((typed<[string, number][]>(entry(), 'zset') ?? []).find((p) => p[0] === a[1])?.[1] ?? null, line); }
    case 'ZADD': case 'ZINCRBY': {
      need(3); const e = entry(); const z = typed<[string, number][]>(e, 'zset') ?? [];
      const pairs: [number, string][] = cmd === 'ZINCRBY' ? [[Number(a[1]), a[2]]] : [];
      if (cmd === 'ZADD') for (let i = 1; i + 1 < a.length; i += 2) pairs.push([Number(a[i]), a[i + 1]]);
      let added = 0, last = 0;
      for (const [sc, m] of pairs) {
        if (isNaN(sc)) throw new BackendError('query', 'ERR value is not a valid float');
        const p = z.find((x) => x[0] === m);
        if (p) p[1] = cmd === 'ZINCRBY' ? p[1] + sc : sc; else { z.push([m, sc]); added++; }
        last = z.find((x) => x[0] === m)![1];
      }
      z.sort((x, y) => x[1] - y[1]);
      if (!e) ks.set(a[0], { type: 'zset', value: z, expiresAt: null });
      return one(cmd === 'ZINCRBY' ? last : added, line);
    }
    case 'ZREM': { need(2); const z = typed<[string, number][]>(entry(), 'zset'); let n = 0; if (z) for (const m of a.slice(1)) { const i = z.findIndex((p) => p[0] === m); if (i >= 0) { z.splice(i, 1); n++; } } return one(n, line); }
    case 'XLEN': need(1); return one((typed<StreamEntry[]>(entry(), 'stream') ?? []).length, line);
    case 'XRANGE': {
      need(3); const s = typed<StreamEntry[]>(entry(), 'stream') ?? [];
      const cIdx = a.findIndex((x) => x.toUpperCase() === 'COUNT'); const cnt = cIdx >= 0 ? int(a[cIdx + 1]) : limit;
      return table(['id', 'fields'], s.slice(0, cnt).map((x) => [x.id, x.fields]), line);
    }
    case 'XADD': {
      need(4); const e = entry(); const s = typed<StreamEntry[]>(e, 'stream') ?? [];
      const fields: Record<string, string> = {}; for (let i = 2; i + 1 < a.length; i += 2) fields[a[i]] = a[i + 1];
      const id = a[1] === '*' ? `${Date.now()}-0` : a[1]; s.push({ id, fields });
      if (!e) ks.set(a[0], { type: 'stream', value: s, expiresAt: null });
      return one(id, line);
    }
    case 'FLUSHDB': ks.clear(); return status('OK', line);
    case 'FLUSHALL': for (const m of rdb.dbs.values()) m.clear(); return status('OK', line);
    case 'INFO': {
      const rows: Value[][] = [['redis_version', '7.2.4'], ['redis_mode', 'standalone'], ['os', 'Linux 6.5.0 x86_64'], ['uptime_in_days', 12], ['connected_clients', 3], ['used_memory_human', '2.41M'], ['used_memory_peak_human', '3.02M'],
        ['total_commands_processed', 1_482_913], ['instantaneous_ops_per_sec', 42], ['keyspace_hits', 902_113], ['keyspace_misses', 41_377], ['role', 'master'], ...[...rdb.dbs.entries()].filter(([, m]) => m.size).map(([k, m]): Value[] => [`db${k}`, `keys=${m.size},expires=${[...m.values()].filter((e) => e.expiresAt !== null).length},avg_ttl=0`])];
      const sec = a[0]?.toLowerCase();
      return table(['property', 'value'], sec === 'keyspace' ? rows.filter((r) => String(r[0]).startsWith('db')) : rows, line);
    }
    default: throw new BackendError('query', `ERR unknown command '${cmd.toLowerCase()}' (the demo engine supports GET, SET, DEL, HGETALL, LRANGE, ZRANGE, SMEMBERS, KEYS, SCAN, TTL, INFO and a few more)`);
  }
}
