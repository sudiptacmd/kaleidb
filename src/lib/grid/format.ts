// Value classification and formatting shared by the grid, row detail, export and import.
import type { Value } from '../api';

export type CellKind = 'null' | 'default' | 'number' | 'bool' | 'date' | 'json' | 'text' | 'binary' | 'oid' | 'uuid';

const NUM_RE = /^(u?int|tinyint|smallint|mediumint|bigint|integer|serial|bigserial|smallserial|numeric|decimal|number|float|double|real|money|int\d|float\d|uint\d|dec|fixed|long|short|byte)/i;
const DATE_RE = /^(date|time|timestamp|datetime|interval|year)/i;
const JSON_RE = /^(json|jsonb|object|array|document|map|variant|struct|tuple)/i;
const BIN_RE = /(bytea|blob|binary|varbinary|bytes)/i;

export function kindOfType(dataType: string): 'number' | 'bool' | 'date' | 'json' | 'binary' | 'uuid' | 'text' {
  const t = (dataType || '').trim();
  if (/^(bool|boolean|bit)\b/i.test(t) || /^tinyint\(1\)/i.test(t)) return 'bool';
  if (BIN_RE.test(t)) return 'binary';
  if (/^uuid/i.test(t)) return 'uuid';
  if (DATE_RE.test(t)) return 'date';
  if (JSON_RE.test(t) || /\[\]$/.test(t)) return 'json';
  if (NUM_RE.test(t)) return 'number';
  return 'text';
}

export function isObj(v: Value | undefined): v is { [k: string]: Value } {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

/** Kind used for rendering one concrete value. Falls back to the column type for strings and numbers. */
export function cellKind(v: Value | undefined, typeKind: ReturnType<typeof kindOfType>): CellKind {
  if (v === undefined) return 'default';
  if (v === null) return 'null';
  if (typeof v === 'boolean') return 'bool';
  if (typeof v === 'number') return 'number';
  if (typeof v === 'string') {
    if (typeKind === 'number') return 'number';
    if (typeKind === 'bool') return 'bool';
    if (typeKind === 'date') return 'date';
    if (typeKind === 'uuid') return 'uuid';
    return 'text';
  }
  if (Array.isArray(v)) return 'json';
  if ('$oid' in v) return 'oid';
  if ('$binary' in v) return 'binary';
  if ('$date' in v) return 'date';
  if ('$numberLong' in v || '$numberDecimal' in v || '$numberInt' in v || '$numberDouble' in v) return 'number';
  return 'json';
}

export function binarySize(v: Value): number {
  if (isObj(v) && typeof v.$binary === 'string') {
    const b = v.$binary;
    return Math.max(0, Math.floor((b.length * 3) / 4) - (b.endsWith('==') ? 2 : b.endsWith('=') ? 1 : 0));
  }
  if (isObj(v) && isObj(v.$binary) && typeof (v.$binary as any).base64 === 'string') return binarySize({ $binary: (v.$binary as any).base64 });
  return 0;
}

export function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

function mongoScalar(v: { [k: string]: Value }): string | null {
  if ('$oid' in v) return String(v.$oid);
  if ('$date' in v) {
    const d = v.$date;
    if (isObj(d) && '$numberLong' in d) return new Date(Number(d.$numberLong)).toISOString();
    return String(d);
  }
  for (const k of ['$numberLong', '$numberDecimal', '$numberInt', '$numberDouble']) if (k in v) return String(v[k]);
  return null;
}

/** Short one-line text for the grid. Never longer than ~300 chars so long cells stay cheap. */
export function displayText(v: Value | undefined, kind: CellKind): string {
  switch (kind) {
    case 'default': return 'DEFAULT';
    case 'null': return 'NULL';
    case 'bool': return typeof v === 'boolean' ? String(v) : String(v ?? '');
    case 'binary': return `<binary ${fmtBytes(binarySize(v as Value))}>`;
    case 'oid':
    case 'date':
    case 'number':
      if (isObj(v as Value)) return mongoScalar(v as any) ?? JSON.stringify(v);
      return String(v);
    case 'json': {
      if (Array.isArray(v)) return `[…] ${v.length} ${v.length === 1 ? 'item' : 'items'}`;
      const n = Object.keys(v as object).length;
      return `{…} ${n} ${n === 1 ? 'key' : 'keys'}`;
    }
    default: {
      const s = String(v);
      const cut = s.length > 300 ? s.slice(0, 300) : s;
      return /[\n\r\t]/.test(cut) ? cut.replace(/\s*[\r\n]+\s*/g, ' ↵ ').replace(/\t/g, ' ') : cut;
    }
  }
}

/** Compact preview of a JSON value for tooltips and widths. */
export function jsonPreview(v: Value, max = 120): string {
  try {
    const s = JSON.stringify(v);
    return s.length > max ? s.slice(0, max) + '…' : s;
  } catch { return String(v); }
}

/** Plain text of a value for copy/export. NULL becomes empty unless nullText given. */
export function plainText(v: Value | undefined, nullText = ''): string {
  if (v === undefined || v === null) return nullText;
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  if (isObj(v)) {
    const m = mongoScalar(v);
    if (m !== null && Object.keys(v).length === 1) return m;
    if ('$binary' in v && Object.keys(v).length === 1) return typeof v.$binary === 'string' ? v.$binary : JSON.stringify(v.$binary);
  }
  return JSON.stringify(v);
}

const URL_RE = /^https?:\/\/[^\s]+$/i;
const MAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
export function linkOf(s: string): string | null {
  if (s.length > 2048 || s.length < 5) return null;
  if (s.includes('://')) return URL_RE.test(s) ? s : null;
  if (s.includes('@') && MAIL_RE.test(s)) return 'mailto:' + s;
  return null;
}

export function valuesEqual(a: Value | undefined, b: Value | undefined): boolean {
  if (a === b) return true;
  if (a === undefined || b === undefined || a === null || b === null) return false;
  if (typeof a === 'object' || typeof b === 'object') return JSON.stringify(a) === JSON.stringify(b);
  return false;
}

export function isUnsafeNumberString(s: string): boolean {
  const n = Number(s);
  return !Number.isFinite(n) || (Number.isInteger(n) && !Number.isSafeInteger(n)) || /^[-+]?0\d/.test(s);
}

/** Parse editor text into a value for a column type. Returns an Error message string on failure. */
export function parseInput(text: string, typeKind: ReturnType<typeof kindOfType>, nullable: boolean, dataType = ''): { ok: true; value: Value } | { ok: false; error: string } {
  switch (typeKind) {
    case 'number': {
      const t = text.trim();
      if (t === '') return nullable ? { ok: true, value: null } : { ok: false, error: 'A number is required' };
      if (!/^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/.test(t)) return { ok: false, error: 'Not a number' };
      const isInt = /^(u?int|tinyint|smallint|mediumint|bigint|integer|serial|bigserial|smallserial)/i.test(dataType);
      if (isInt && !/^[-+]?\d+$/.test(t)) return { ok: false, error: 'Whole number expected' };
      // Keep precision for big ints and decimals: send as string.
      if (isUnsafeNumberString(t) || /^(numeric|decimal|money)/i.test(dataType)) return { ok: true, value: t.replace(/^\+/, '') };
      return { ok: true, value: Number(t) };
    }
    case 'bool': {
      const t = text.trim().toLowerCase();
      if (t === '' && nullable) return { ok: true, value: null };
      if (['true', 't', '1', 'yes', 'y'].includes(t)) return { ok: true, value: true };
      if (['false', 'f', '0', 'no', 'n'].includes(t)) return { ok: true, value: false };
      return { ok: false, error: 'Use true or false' };
    }
    case 'json': {
      const t = text.trim();
      if (t === '') return nullable ? { ok: true, value: null } : { ok: false, error: 'JSON is required' };
      try { return { ok: true, value: JSON.parse(t) }; } catch (e: any) { return { ok: false, error: 'Invalid JSON: ' + (e?.message ?? '') }; }
    }
    case 'date': {
      const t = text.trim();
      if (t === '') return nullable ? { ok: true, value: null } : { ok: false, error: 'A date is required' };
      if (!/^\d{4}-\d{2}-\d{2}|^\d{1,2}:\d{2}|^now|^today|^[-+]?infinity/i.test(t) && Number.isNaN(Date.parse(t))) return { ok: false, error: 'Not a date. Try 2024-01-31 or 2024-01-31 14:05:00' };
      return { ok: true, value: t };
    }
    default:
      return { ok: true, value: text };
  }
}

export function editText(v: Value | undefined): string {
  if (v === undefined || v === null) return '';
  if (typeof v === 'string') return v;
  if (typeof v === 'object') return plainText(v) === JSON.stringify(v) ? JSON.stringify(v, null, 2) : plainText(v);
  return String(v);
}

let _ctx: CanvasRenderingContext2D | null = null;
/** Text width in px using the grid cell font. Cached canvas. */
export function measureText(s: string, font = '12.5px "JetBrains Mono Variable", ui-monospace, monospace'): number {
  if (!_ctx) {
    if (typeof document === 'undefined') return s.length * 7.5;
    _ctx = document.createElement('canvas').getContext('2d');
  }
  if (!_ctx) return s.length * 7.5;
  _ctx.font = font;
  return _ctx.measureText(s).width;
}
