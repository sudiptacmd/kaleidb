// Dependency-free helpers for charts: number parsing, nice ticks, time ticks, formatting, LTTB.
import type { QueryResult, Value } from '../api';

export type ColType = 'number' | 'date' | 'text';

const NUM_RE = /^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/;
const DATE_RE = /^\d{4}-\d{2}(-\d{2})?([T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?)?(Z|[-+]\d{2}:?\d{2})?$/;

export function toNumber(v: Value | undefined): number | null {
  if (v === null || v === undefined || v === '') return null;
  if (typeof v === 'number') return Number.isFinite(v) ? v : null;
  if (typeof v === 'boolean') return v ? 1 : 0;
  if (typeof v === 'string') {
    const s = v.trim();
    if (NUM_RE.test(s)) {
      const n = Number(s);
      return Number.isFinite(n) ? n : null;
    }
  }
  return null;
}

/** Parses ISO-like dates as UTC milliseconds. */
export function toTime(v: Value | undefined): number | null {
  if (v === null || v === undefined) return null;
  if (typeof v === 'number') return null;
  if (typeof v !== 'string') return null;
  const s = v.trim();
  if (!DATE_RE.test(s)) return null;
  let iso = s.replace(' ', 'T');
  if (iso.length === 7) iso += '-01';
  if (!/(Z|[-+]\d{2}:?\d{2})$/.test(iso)) iso += iso.includes('T') ? 'Z' : 'T00:00:00Z';
  const t = Date.parse(iso);
  return Number.isFinite(t) ? t : null;
}

export function detectTypes(result: QueryResult): ColType[] {
  const sample = result.rows.slice(0, 200);
  return result.columns.map((c, i) => {
    let n = 0, num = 0, dt = 0;
    for (const r of sample) {
      const v = r[i];
      if (v === null || v === undefined) continue;
      n++;
      if (toNumber(v) !== null) num++;
      else if (toTime(v) !== null) dt++;
    }
    const hinted = /date|time/i.test(c.dataType);
    if (n === 0) return hinted ? 'date' : 'text';
    if (hinted && (dt + (typeof sample.find((r) => r[i] != null)?.[i] === 'number' ? 0 : 0)) / n > 0.8) return 'date';
    if (num / n >= 0.9) return 'number';
    if (dt / n >= 0.9) return 'date';
    return 'text';
  });
}

export function niceNum(range: number, round: boolean): number {
  const exp = Math.floor(Math.log10(range));
  const f = range / Math.pow(10, exp);
  let nf: number;
  if (round) nf = f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10;
  else nf = f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10;
  return nf * Math.pow(10, exp);
}

export function niceScale(min: number, max: number, count = 5): { min: number; max: number; ticks: number[]; step: number } {
  if (!Number.isFinite(min) || !Number.isFinite(max)) { min = 0; max = 1; }
  if (min === max) {
    if (min === 0) max = 1;
    else { const d = Math.abs(min) * 0.1; min -= d; max += d; }
  }
  const range = niceNum(max - min, false);
  const step = niceNum(range / Math.max(1, count - 1), true);
  const lo = Math.floor(min / step) * step;
  const hi = Math.ceil(max / step) * step;
  const dec = Math.max(0, -Math.floor(Math.log10(step)) + 1);
  const ticks: number[] = [];
  for (let v = lo, i = 0; v <= hi + step / 2 && i < 100; v += step, i++) ticks.push(+v.toFixed(dec));
  return { min: lo, max: hi, ticks, step };
}

const MS = { s: 1e3, m: 6e4, h: 36e5, d: 864e5 };
const FIXED = [MS.s, 5 * MS.s, 15 * MS.s, 30 * MS.s, MS.m, 5 * MS.m, 15 * MS.m, 30 * MS.m, MS.h, 3 * MS.h, 6 * MS.h, 12 * MS.h, MS.d, 2 * MS.d, 7 * MS.d];
const MONTHS = [1, 3, 6, 12, 24, 60, 120, 240, 600, 1200];
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const p2 = (n: number) => String(n).padStart(2, '0');

export interface TimeTick { t: number; label: string; major: boolean }

export function timeTicks(t0: number, t1: number, count: number): TimeTick[] {
  if (t1 <= t0) t1 = t0 + MS.d;
  const target = (t1 - t0) / Math.max(1, count);
  const out: TimeTick[] = [];
  const fixed = FIXED.find((s) => s >= target);
  if (fixed) {
    for (let t = Math.ceil(t0 / fixed) * fixed, i = 0; t <= t1 && i < 200; t += fixed, i++) {
      const d = new Date(t);
      let label: string;
      if (fixed < MS.m) label = `${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}:${p2(d.getUTCSeconds())}`;
      else if (fixed < MS.d) label = `${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}`;
      else label = `${MON[d.getUTCMonth()]} ${d.getUTCDate()}`;
      out.push({ t, label, major: fixed >= MS.d ? d.getUTCDate() === 1 : d.getUTCHours() === 0 && d.getUTCMinutes() === 0 });
    }
    return out;
  }
  const mstep = MONTHS.find((m) => m * 30.4 * MS.d >= target) ?? 2400;
  const s = new Date(t0);
  let y = s.getUTCFullYear(), mo = s.getUTCMonth();
  if (mstep >= 12) { y = Math.floor(y / (mstep / 12)) * (mstep / 12); mo = 0; }
  else mo = Math.floor(mo / mstep) * mstep;
  for (let i = 0; i < 200; i++) {
    const t = Date.UTC(y, mo, 1);
    if (t > t1) break;
    if (t >= t0) out.push({ t, label: mstep >= 12 ? String(y) : `${MON[mo]} ${y}`, major: mo === 0 });
    mo += mstep >= 12 ? 0 : mstep;
    if (mstep >= 12) y += mstep / 12;
    else if (mo >= 12) { y += Math.floor(mo / 12); mo %= 12; }
  }
  return out;
}

export function fmtDate(t: number, withTime?: boolean): string {
  const d = new Date(t);
  const base = `${d.getUTCFullYear()}-${p2(d.getUTCMonth() + 1)}-${p2(d.getUTCDate())}`;
  const hasTime = withTime ?? (d.getUTCHours() || d.getUTCMinutes() || d.getUTCSeconds());
  return hasTime ? `${base} ${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}` : base;
}

export function fmtCompact(n: number): string {
  if (!Number.isFinite(n)) return '';
  const a = Math.abs(n);
  const trim = (v: number, d: number) => String(+v.toFixed(d));
  if (a >= 1e12) return trim(n / 1e12, 1) + 'T';
  if (a >= 1e9) return trim(n / 1e9, 1) + 'B';
  if (a >= 1e6) return trim(n / 1e6, 1) + 'M';
  if (a >= 1e3) return trim(n / 1e3, 1) + 'k';
  if (a === 0) return '0';
  if (a < 0.01) return n.toPrecision(2);
  return trim(n, a < 10 ? 2 : 1);
}

export function fmtFull(n: number): string {
  if (!Number.isFinite(n)) return '';
  return n.toLocaleString('en-US', { maximumFractionDigits: Math.abs(n) < 1 ? 6 : 4 });
}

/** Largest-Triangle-Three-Buckets downsampling. Returns indices into the input. */
export function lttb(xs: ArrayLike<number>, ys: ArrayLike<number>, threshold: number): number[] {
  const n = xs.length;
  if (threshold >= n || threshold < 3) return Array.from({ length: n }, (_, i) => i);
  const out: number[] = [0];
  const every = (n - 2) / (threshold - 2);
  let a = 0;
  for (let i = 0; i < threshold - 2; i++) {
    const rs = Math.floor((i + 1) * every) + 1;
    const re = Math.min(Math.floor((i + 2) * every) + 1, n);
    let ax = 0, ay = 0;
    for (let j = rs; j < re; j++) { ax += xs[j]; ay += ys[j]; }
    const len = Math.max(1, re - rs);
    ax /= len; ay /= len;
    const s = Math.floor(i * every) + 1;
    const e = Math.floor((i + 1) * every) + 1;
    let best = -1, bi = s;
    for (let j = s; j < e; j++) {
      const area = Math.abs((xs[a] - ax) * (ys[j] - ys[a]) - (xs[a] - xs[j]) * (ay - ys[a]));
      if (area > best) { best = area; bi = j; }
    }
    out.push(bi);
    a = bi;
  }
  out.push(n - 1);
  return out;
}

/**
 * Categorical series colors, as CSS variables set on a chart root (see chartPalette.css below).
 * Slot 1 is the app accent; the other five are stepped separately for Graphite and Daylight.
 */
export const SERIES_VARS = ['--s1', '--s2', '--s3', '--s4', '--s5', '--s6'];
export const OTHER_VAR = '--s-other';
export const seriesColor = (i: number) => `var(${SERIES_VARS[i % SERIES_VARS.length]})`;
