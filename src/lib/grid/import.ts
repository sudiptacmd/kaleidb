// Parsing CSV / TSV / JSON / NDJSON files and inserting them in batches.
import { api, type ObjectPath, type RowChange, type Value } from '../api';
import { kindOfType, parseInput } from './format';
import type { GridColumn } from './types';

export interface ParsedFile { headers: string[]; rows: Value[][]; format: 'csv' | 'json' | 'ndjson' }

/** RFC 4180 tolerant parser. Handles quoted fields, doubled quotes, CRLF and embedded newlines. */
export function parseDelimited(text: string, delimiter: string): string[][] {
  const out: string[][] = [];
  let row: string[] = [];
  let field = '';
  let i = 0, inQ = false;
  const n = text.length;
  if (text.charCodeAt(0) === 0xfeff) i = 1;
  while (i < n) {
    const ch = text[i];
    if (inQ) {
      if (ch === '"') {
        if (text[i + 1] === '"') { field += '"'; i += 2; continue; }
        inQ = false; i++; continue;
      }
      field += ch; i++; continue;
    }
    if (ch === '"' && field === '') { inQ = true; i++; continue; }
    if (ch === delimiter) { row.push(field); field = ''; i++; continue; }
    if (ch === '\r' || ch === '\n') {
      if (ch === '\r' && text[i + 1] === '\n') i++;
      row.push(field); field = ''; out.push(row); row = []; i++; continue;
    }
    field += ch; i++;
  }
  if (field !== '' || row.length) { row.push(field); out.push(row); }
  return out.filter((r) => !(r.length === 1 && r[0] === ''));
}

export function detectDelimiter(text: string): string {
  const head = text.slice(0, 4000).split(/\r?\n/).slice(0, 5).join('\n');
  const counts = [',', '\t', ';', '|'].map((d) => [d, head.split(d).length - 1] as const);
  counts.sort((a, b) => b[1] - a[1]);
  return counts[0][1] > 0 ? counts[0][0] : ',';
}

export function parseFile(name: string, contents: string, opts: { header?: boolean } = {}): ParsedFile {
  const lower = name.toLowerCase();
  const trimmed = contents.replace(/^﻿/, '').trimStart();
  const header = opts.header ?? true;
  if (lower.endsWith('.ndjson') || lower.endsWith('.jsonl') || (lower.endsWith('.json') && /^\{.*\}\s*\n\s*\{/s.test(trimmed))) {
    const objs = trimmed.split(/\r?\n/).filter((l) => l.trim()).map((l) => JSON.parse(l));
    return fromObjects(objs, 'ndjson');
  }
  if (lower.endsWith('.json') || trimmed.startsWith('[') || trimmed.startsWith('{')) {
    let data = JSON.parse(trimmed);
    if (!Array.isArray(data)) {
      const arr = Object.values(data).find((v) => Array.isArray(v));
      data = arr ?? [data];
    }
    return fromObjects(data, 'json');
  }
  const delim = lower.endsWith('.tsv') ? '\t' : detectDelimiter(trimmed);
  const grid = parseDelimited(trimmed, delim);
  if (!grid.length) return { headers: [], rows: [], format: 'csv' };
  const width = Math.max(...grid.slice(0, 200).map((r) => r.length));
  const headers = header ? grid[0].map((h, i) => h.trim() || `column_${i + 1}`) : Array.from({ length: width }, (_, i) => `column_${i + 1}`);
  const body = header ? grid.slice(1) : grid;
  return { headers, rows: body.map((r) => headers.map((_, i) => r[i] ?? '')), format: 'csv' };
}

function fromObjects(objs: any[], format: 'json' | 'ndjson'): ParsedFile {
  const headers: string[] = [];
  const seen = new Set<string>();
  for (const o of objs.slice(0, 2000)) {
    if (o && typeof o === 'object') for (const k of Object.keys(o)) if (!seen.has(k)) { seen.add(k); headers.push(k); }
  }
  return { headers, rows: objs.map((o) => headers.map((h) => (o && typeof o === 'object' && h in o ? (o[h] as Value) : null))), format };
}

const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, '');

/** Maps each source header to a table column (case and punctuation insensitive) or null to skip. */
export function autoMap(headers: string[], columns: GridColumn[]): (string | null)[] {
  const exact = new Map(columns.map((c) => [c.name.toLowerCase(), c.name]));
  const fuzzy = new Map(columns.map((c) => [norm(c.name), c.name]));
  const used = new Set<string>();
  return headers.map((h) => {
    const m = exact.get(h.trim().toLowerCase()) ?? fuzzy.get(norm(h)) ?? null;
    if (m && !used.has(m)) { used.add(m); return m; }
    return null;
  });
}

export function coerceCell(v: Value, col: GridColumn, emptyAsNull: boolean): Value {
  if (typeof v !== 'string') return v;
  const nullable = col.nullable !== false;
  if (v === '' && (emptyAsNull || kindOfType(col.dataType) !== 'text') && nullable) return null;
  if (emptyAsNull && v.toUpperCase() === 'NULL' && nullable) return null;
  const tk = kindOfType(col.dataType);
  if (tk === 'text' || tk === 'uuid' || tk === 'binary') return v;
  const r = parseInput(v, tk, nullable, col.dataType);
  return r.ok ? r.value : v; // let the database reject what we cannot read
}

export interface ImportPlan {
  columns: GridColumn[];
  mapping: (string | null)[];
  rows: Value[][];
  emptyAsNull: boolean;
}

export function buildInserts(plan: ImportPlan, from: number, to: number): RowChange[] {
  const byName = new Map(plan.columns.map((c) => [c.name, c]));
  const out: RowChange[] = [];
  for (let i = from; i < Math.min(to, plan.rows.length); i++) {
    const values: Record<string, Value> = {};
    plan.mapping.forEach((m, j) => {
      if (m) values[m] = coerceCell(plan.rows[i][j] ?? null, byName.get(m)!, plan.emptyAsNull);
    });
    out.push({ type: 'insert', values });
  }
  return out;
}

export interface ImportSummary { inserted: number; total: number; cancelled: boolean; error?: string; failedAt?: number }

export async function runImport(args: {
  connectionId: string; path: ObjectPath; plan: ImportPlan; batchSize?: number;
  onProgress: (done: number, total: number) => void; isCancelled: () => boolean;
}): Promise<ImportSummary> {
  const { connectionId, path, plan, onProgress, isCancelled } = args;
  const size = args.batchSize ?? 500;
  const total = plan.rows.length;
  let done = 0;
  for (let i = 0; i < total; i += size) {
    if (isCancelled()) return { inserted: done, total, cancelled: true };
    try {
      await api.applyChanges({ connectionId, path, changes: buildInserts(plan, i, i + size), dryRun: false });
    } catch (e: any) {
      return { inserted: done, total, cancelled: false, error: e?.message ?? String(e), failedAt: i + 1 };
    }
    done = Math.min(total, i + size);
    onProgress(done, total);
  }
  return { inserted: done, total, cancelled: false };
}
