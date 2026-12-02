// Serialising rows to CSV, TSV, JSON, NDJSON, Markdown and SQL, plus saving through the backend.
import { api, type DbKind, type Value } from '../api';
import { isObj, plainText } from './format';
import { qualified, quoteIdent, sqlLiteral } from './sqlgen';

export type ExportFormat = 'csv' | 'csv-excel' | 'tsv' | 'json' | 'ndjson' | 'markdown' | 'sql-insert' | 'sql-in';

export interface FormatInfo { id: ExportFormat; label: string; ext: string; mime: string }
export const FORMATS: FormatInfo[] = [
  { id: 'csv', label: 'CSV', ext: 'csv', mime: 'text/csv' },
  { id: 'csv-excel', label: 'CSV for Excel (UTF-8 BOM)', ext: 'csv', mime: 'text/csv' },
  { id: 'tsv', label: 'TSV', ext: 'tsv', mime: 'text/tab-separated-values' },
  { id: 'json', label: 'JSON', ext: 'json', mime: 'application/json' },
  { id: 'ndjson', label: 'NDJSON', ext: 'ndjson', mime: 'application/x-ndjson' },
  { id: 'markdown', label: 'Markdown table', ext: 'md', mime: 'text/markdown' },
  { id: 'sql-insert', label: 'SQL INSERT', ext: 'sql', mime: 'text/plain' },
  { id: 'sql-in', label: 'SQL IN list', ext: 'sql', mime: 'text/plain' },
];

export interface FormatOptions {
  /** Table path for SQL INSERT. */
  path?: string[];
  dbKind?: DbKind;
  /** Include header row for csv/tsv. Default true. */
  header?: boolean;
}

export function csvCell(v: Value | undefined, sep = ','): string {
  const s = plainText(v);
  return s === '' || !/["\r\n]/.test(s) && !s.includes(sep) && s === s.trim() ? s : `"${s.replace(/"/g, '""')}"`;
}

/** RFC 4180: CRLF row ends, quotes doubled. Leading/trailing spaces force quoting. */
export function toCsv(columns: string[], rows: Value[][], header = true, sep = ','): string {
  const out: string[] = [];
  if (header) out.push(columns.map((c) => csvCell(c, sep)).join(sep));
  for (const r of rows) out.push(r.map((v) => csvCell(v, sep)).join(sep));
  return out.join('\r\n') + (out.length ? '\r\n' : '');
}

export function toTsv(columns: string[], rows: Value[][], header = false): string {
  const clean = (v: Value | undefined) => plainText(v).replace(/\t/g, ' ').replace(/\r?\n/g, ' ');
  const out: string[] = [];
  if (header) out.push(columns.join('\t'));
  for (const r of rows) out.push(r.map(clean).join('\t'));
  return out.join('\n');
}

function jsonVal(v: Value | undefined): Value { return v === undefined ? null : v; }
export function toObjects(columns: string[], rows: Value[][]): Record<string, Value>[] {
  return rows.map((r) => Object.fromEntries(columns.map((c, i) => [c, jsonVal(r[i])])));
}
export function toJson(columns: string[], rows: Value[][], pretty = true): string {
  return JSON.stringify(toObjects(columns, rows), null, pretty ? 2 : 0);
}
export function toNdjson(columns: string[], rows: Value[][]): string {
  return toObjects(columns, rows).map((o) => JSON.stringify(o)).join('\n') + '\n';
}

export function toMarkdown(columns: string[], rows: Value[][]): string {
  const esc = (v: Value | undefined) => (v === null || v === undefined ? '' : plainText(v)).replace(/\|/g, '\\|').replace(/\r?\n/g, '<br>');
  const line = (cells: string[]) => `| ${cells.join(' | ')} |`;
  return [line(columns.map((c) => esc(c))), line(columns.map(() => '---')), ...rows.map((r) => line(r.map(esc)))].join('\n') + '\n';
}

export function toSqlInsert(columns: string[], rows: Value[][], path: string[] | undefined, kind?: DbKind): string {
  if (!rows.length) return '';
  const cols = columns.map((c) => quoteIdent(c, kind)).join(', ');
  const target = qualified(path, kind);
  return rows.map((r) => `INSERT INTO ${target} (${cols}) VALUES (${r.map((v) => sqlLiteral(v, kind)).join(', ')});`).join('\n') + '\n';
}

export function toSqlIn(rows: Value[][], kind?: DbKind): string {
  const seen = new Set<string>();
  const vals: string[] = [];
  for (const r of rows) for (const v of r) {
    const l = sqlLiteral(v ?? null, kind);
    if (!seen.has(l)) { seen.add(l); vals.push(l); }
  }
  return `IN (${vals.join(', ')})`;
}

export function formatRows(fmt: ExportFormat, columns: string[], rows: Value[][], opts: FormatOptions = {}): string {
  switch (fmt) {
    case 'csv': return toCsv(columns, rows, opts.header ?? true);
    case 'csv-excel': return '﻿' + toCsv(columns, rows, opts.header ?? true);
    case 'tsv': return toTsv(columns, rows, opts.header ?? true);
    case 'json': return toJson(columns, rows);
    case 'ndjson': return toNdjson(columns, rows);
    case 'markdown': return toMarkdown(columns, rows);
    case 'sql-insert': return toSqlInsert(columns, rows, opts.path, opts.dbKind);
    case 'sql-in': return toSqlIn(rows, opts.dbKind);
  }
}

export function formatInfo(fmt: ExportFormat): FormatInfo { return FORMATS.find((f) => f.id === fmt)!; }

/** Saves through api.saveFile. Returns the saved path (or null if cancelled). */
export async function exportToFile(fmt: ExportFormat, baseName: string, columns: string[], rows: Value[][], opts: FormatOptions = {}): Promise<string | null> {
  const info = formatInfo(fmt);
  const contents = formatRows(fmt, columns, rows, opts);
  const safe = baseName.replace(/[^\w.-]+/g, '_') || 'export';
  return api.saveFile({ suggestedName: `${safe}.${info.ext}`, contents });
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.style.cssText = 'position:fixed;opacity:0;pointer-events:none';
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand('copy');
      ta.remove();
      return ok;
    } catch { return false; }
  }
}

export { isObj };
