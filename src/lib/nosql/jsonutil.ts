export type Path = (string | number)[];
export type JType = 'null' | 'boolean' | 'number' | 'string' | 'array' | 'object';

export function jtype(v: unknown): JType {
  if (v === null || v === undefined) return 'null';
  if (Array.isArray(v)) return 'array';
  const t = typeof v;
  if (t === 'object') return 'object';
  if (t === 'boolean' || t === 'number' || t === 'string') return t;
  return 'string';
}

export interface Bson {
  kind: 'oid' | 'date' | 'binary' | 'number' | 'uuid';
  /** Text inside the wrapper (editable when `editable`). */
  inner: string;
  /** Wrapper key, e.g. "$oid". */
  wrapper: string;
  label: string;
  editable: boolean;
}

/** Detects Extended JSON wrappers such as {"$oid": "..."} and {"$date": "..."}. */
export function bsonKind(v: unknown): Bson | null {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return null;
  const keys = Object.keys(v as object);
  if (keys.length !== 1 || keys[0][0] !== '$') return null;
  const k = keys[0];
  const x = (v as any)[k];
  switch (k) {
    case '$oid':
      if (typeof x === 'string') return { kind: 'oid', inner: x, wrapper: k, label: `ObjectId("${x}")`, editable: true };
      return null;
    case '$date': {
      let s: string | null = null;
      if (typeof x === 'string') s = x;
      else if (typeof x === 'number') s = new Date(x).toISOString();
      else if (x && typeof x === 'object' && typeof x.$numberLong === 'string') s = new Date(Number(x.$numberLong)).toISOString();
      if (s === null) return null;
      return { kind: 'date', inner: s, wrapper: k, label: `ISODate("${s}")`, editable: typeof x === 'string' };
    }
    case '$binary': {
      let len = 0;
      const b64 = typeof x === 'string' ? x : x && typeof x.base64 === 'string' ? x.base64 : '';
      len = Math.floor((b64.replace(/=+$/, '').length * 3) / 4);
      return { kind: 'binary', inner: b64, wrapper: k, label: `Binary(${formatBytes(len)})`, editable: false };
    }
    case '$uuid':
      if (typeof x === 'string') return { kind: 'uuid', inner: x, wrapper: k, label: `UUID("${x}")`, editable: true };
      return null;
    case '$numberLong': case '$numberInt': case '$numberDouble': case '$numberDecimal':
      if (typeof x === 'string') return { kind: 'number', inner: x, wrapper: k, label: x, editable: true };
      return null;
  }
  return null;
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

const IDENT = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
export function pathString(path: Path, root = ''): string {
  let s = root;
  for (const p of path) {
    if (typeof p === 'number') s += `[${p}]`;
    else if (IDENT.test(p)) s += s ? `.${p}` : p;
    else s += `[${JSON.stringify(p)}]`;
  }
  return s || '$';
}

/** Tries JSON first (numbers, booleans, null, objects); falls back to a plain string. */
export function parseLoose(text: string): unknown {
  const t = text.trim();
  if (t === '') return '';
  try { return JSON.parse(t); } catch { return text; }
}

export function coerce(text: string, type: JType): { ok: true; value: unknown } | { ok: false; error: string } {
  switch (type) {
    case 'string': return { ok: true, value: text };
    case 'number': {
      const n = Number(text.trim());
      return text.trim() !== '' && Number.isFinite(n) ? { ok: true, value: n } : { ok: false, error: 'Not a number' };
    }
    case 'boolean':
      if (/^true$/i.test(text.trim())) return { ok: true, value: true };
      if (/^false$/i.test(text.trim())) return { ok: true, value: false };
      return { ok: false, error: 'Use true or false' };
    case 'null': return { ok: true, value: null };
    case 'object': case 'array':
      try {
        const v = JSON.parse(text);
        if (jtype(v) !== type) return { ok: false, error: `Expected ${type}` };
        return { ok: true, value: v };
      } catch (e: any) { return { ok: false, error: e.message }; }
  }
}

function shallow(c: any): any {
  return Array.isArray(c) ? c.slice() : { ...c };
}

export function setIn(root: any, path: Path, val: unknown): any {
  if (path.length === 0) return val;
  const out = shallow(root);
  let cur = out;
  for (let i = 0; i < path.length - 1; i++) {
    cur[path[i] as any] = shallow(cur[path[i] as any]);
    cur = cur[path[i] as any];
  }
  cur[path[path.length - 1] as any] = val;
  return out;
}

export function removeIn(root: any, path: Path): any {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const key = path[path.length - 1];
  let parent = parentPath.reduce((a: any, k) => a?.[k as any], root);
  const next = shallow(parent);
  if (Array.isArray(next)) next.splice(key as number, 1);
  else delete next[key as any];
  return setIn(root, parentPath, next);
}

export function addIn(root: any, path: Path, key: string | null, val: unknown): any {
  const parent = path.reduce((a: any, k) => a?.[k as any], root);
  const next = shallow(parent);
  if (Array.isArray(next)) next.push(val);
  else next[key as string] = val;
  return setIn(root, path, next);
}

export function deepEqual(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Short description of an arbitrary value's type (BSON aware). */
export function typeName(v: unknown): string {
  const b = bsonKind(v);
  if (b) return b.kind === 'oid' ? 'ObjectId' : b.kind === 'date' ? 'Date' : b.kind === 'binary' ? 'Binary' : b.kind === 'uuid' ? 'UUID' : b.wrapper === '$numberDecimal' ? 'Decimal' : 'Long';
  const t = jtype(v);
  if (t === 'number') return Number.isInteger(v as number) ? 'int' : 'double';
  return t;
}

export function parseJsonText(text: string): { ok: true; value: any } | { ok: false; error: string } {
  if (text.trim() === '') return { ok: false, error: 'Enter some JSON' };
  try {
    return { ok: true, value: JSON.parse(text) };
  } catch (e: any) {
    let msg: string = e?.message ?? 'Invalid JSON';
    const m = /position (\d+)/.exec(msg);
    if (m) {
      const pos = Number(m[1]);
      const before = text.slice(0, pos).split('\n');
      msg = msg.replace(/ in JSON at position \d+.*/, '').replace(/ \(line.*\)/, '') + ` at line ${before.length}, column ${before[before.length - 1].length + 1}`;
    }
    return { ok: false, error: msg };
  }
}
