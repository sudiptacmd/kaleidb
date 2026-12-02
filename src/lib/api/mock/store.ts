// localStorage-backed persistence for connections, history, saved queries, workbooks and approvals.
import type { ConnectionConfig, HistoryEntry, PendingApproval, SavedQuery, Workbook } from '../types';
import { seedApprovals, seedConnections, seedHistory, seedSaved, seedWorkbooks } from './seed';

const PREFIX = 'kaleidb.mock.';
const memory = new Map<string, string>();

function read(key: string): string | null {
  try { const v = localStorage.getItem(PREFIX + key); if (v !== null) return v; } catch { /* unavailable */ }
  return memory.get(key) ?? null;
}
function write(key: string, value: string): void {
  memory.set(key, value);
  try { localStorage.setItem(PREFIX + key, value); } catch { /* unavailable or full */ }
}
function load<T>(key: string, seed: () => T): T {
  const raw = read(key);
  if (raw !== null) {
    try { return JSON.parse(raw) as T; } catch { /* corrupt, reseed */ }
  }
  const v = seed();
  write(key, JSON.stringify(v));
  return v;
}

export function uid(prefix = ''): string {
  return prefix + Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4);
}

export const state = {
  connections: load<ConnectionConfig[]>('connections', seedConnections),
  history: load<HistoryEntry[]>('history', seedHistory),
  saved: load<SavedQuery[]>('saved', seedSaved),
  workbooks: load<Workbook[]>('workbooks', seedWorkbooks),
  approvals: load<PendingApproval[]>('approvals', seedApprovals),
};
export type StoreKey = keyof typeof state;

export function persist(key: StoreKey): void {
  write(key, JSON.stringify(state[key]));
}

export const HISTORY_CAP = 500;
