import type { Value } from '../../api';

const q = (s: unknown) => (/^[\w:.\-]+$/.test(String(s)) ? String(s) : JSON.stringify(String(s)));

/** Human-readable Redis commands describing what saving will do. */
export function describeChange(type: string, key: string, a: any, b: any): string[] {
  const K = q(key);
  const out: string[] = [];
  switch (type) {
    case 'string': out.push(`SET ${K} ${JSON.stringify(String(b)).slice(0, 200)}`); break;
    case 'hash': {
      const A = a as Record<string, string>, B = b as Record<string, string>;
      for (const f of Object.keys(B)) if (!(f in A) || A[f] !== B[f]) out.push(`HSET ${K} ${q(f)} ${JSON.stringify(B[f])}`);
      for (const f of Object.keys(A)) if (!(f in B)) out.push(`HDEL ${K} ${q(f)}`);
      break;
    }
    case 'list': {
      const A = a as string[], B = b as string[];
      const common = Math.min(A.length, B.length);
      const prefixSame = A.slice(0, common).every((v, i) => v === B[i]);
      const edits = A.slice(0, common).map((v, i) => (v !== B[i] ? i : -1)).filter((i) => i >= 0);
      if (B.length >= A.length && edits.length <= 20) {
        for (const i of edits) out.push(`LSET ${K} ${i} ${JSON.stringify(B[i])}`);
        if (B.length > A.length) out.push(`RPUSH ${K} ${B.slice(A.length).map((v) => JSON.stringify(v)).join(' ')}`);
      } else if (prefixSame && B.length < A.length) {
        out.push(`RPOP ${K} ${A.length - B.length}`);
      } else {
        out.push(`DEL ${K}`, `RPUSH ${K} … (${B.length} items)`);
      }
      break;
    }
    case 'set': {
      const A = new Set(a as string[]), B = new Set(b as string[]);
      const add = [...B].filter((x) => !A.has(x)), rem = [...A].filter((x) => !B.has(x));
      if (add.length) out.push(`SADD ${K} ${add.map(q).join(' ')}`);
      if (rem.length) out.push(`SREM ${K} ${rem.map(q).join(' ')}`);
      break;
    }
    case 'zset': {
      const A = new Map((a as [string, number][]).map(([m, s]) => [m, s])), B = new Map((b as [string, number][]).map(([m, s]) => [m, s]));
      for (const [m, s] of B) if (!A.has(m) || A.get(m) !== s) out.push(`ZADD ${K} ${s} ${q(m)}`);
      for (const m of A.keys()) if (!B.has(m)) out.push(`ZREM ${K} ${q(m)}`);
      break;
    }
    case 'json': out.push(`JSON.SET ${K} $ ${JSON.stringify(b as Value).slice(0, 200)}`); break;
  }
  return out;
}

export interface StreamEntry { id: string; fields: [string, string][] }

/** Accepts [{id, fields}], [[id, {..}]], [[id, [k, v, ...]]] and {id: {...}}. */
export function normalizeStream(v: any): StreamEntry[] {
  const list: any[] = Array.isArray(v) ? v : v && typeof v === 'object' ? Object.entries(v) : [];
  return list.map((e) => {
    let id = '', f: any = {};
    if (Array.isArray(e)) { id = String(e[0]); f = e[1]; }
    else if (e && typeof e === 'object') { id = String(e.id ?? e.ID ?? ''); f = e.fields ?? e.values ?? e.data ?? {}; }
    let fields: [string, string][] = [];
    if (Array.isArray(f)) {
      if (f.length && Array.isArray(f[0])) fields = f.map((p: any) => [String(p[0]), fmt(p[1])]);
      else for (let i = 0; i < f.length; i += 2) fields.push([String(f[i]), fmt(f[i + 1])]);
    } else if (f && typeof f === 'object') fields = Object.entries(f).map(([k, x]) => [k, fmt(x)]);
    return { id, fields };
  });
}
const fmt = (x: any) => (typeof x === 'string' ? x : JSON.stringify(x));

export function streamTime(id: string): Date | null {
  const ms = Number(id.split('-')[0]);
  return Number.isFinite(ms) && ms > 1e11 ? new Date(ms) : null;
}
