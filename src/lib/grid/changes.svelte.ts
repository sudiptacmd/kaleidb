// Pending changes for a table: edits, inserts and deletes keyed by primary key, with undo/redo.
import type { RowChange, Value } from '../api';
import { valuesEqual } from './format';

export interface PendingUpdate { key: Record<string, Value>; set: Record<string, Value>; orig: Record<string, Value> }
export interface ChangeState {
  updates: Record<string, PendingUpdate>;
  deletes: Record<string, Record<string, Value>>;
  /** New rows. A column missing from the record is left to the database default. */
  inserts: Record<string, Value>[];
}

const empty = (): ChangeState => ({ updates: {}, deletes: {}, inserts: [] });

export class ChangeSet {
  state = $state.raw<ChangeState>(empty());
  undoStack = $state.raw<ChangeState[]>([]);
  redoStack = $state.raw<ChangeState[]>([]);

  nUpdates = $derived(Object.keys(this.state.updates).length);
  nDeletes = $derived(Object.keys(this.state.deletes).length);
  nInserts = $derived(this.state.inserts.length);
  count = $derived(this.nUpdates + this.nDeletes + this.nInserts);
  canUndo = $derived(this.undoStack.length > 0);
  canRedo = $derived(this.redoStack.length > 0);

  /** Run a mutation on a cloned state; records one undo step. */
  private mutate(fn: (s: ChangeState) => void) {
    const next = $state.snapshot(this.state as unknown as object) as unknown as ChangeState;
    fn(next);
    this.undoStack = [...this.undoStack.slice(-99), this.state];
    this.redoStack = [];
    this.state = next;
  }

  undo() {
    const prev = this.undoStack.at(-1);
    if (!prev) return false;
    this.redoStack = [...this.redoStack, this.state];
    this.undoStack = this.undoStack.slice(0, -1);
    this.state = prev;
    return true;
  }
  redo() {
    const nxt = this.redoStack.at(-1);
    if (!nxt) return false;
    this.undoStack = [...this.undoStack, this.state];
    this.redoStack = this.redoStack.slice(0, -1);
    this.state = nxt;
    return true;
  }

  clear() {
    this.state = empty();
    this.undoStack = [];
    this.redoStack = [];
  }

  /** Edit a cell of an existing row. `orig` is the stored value; setting it back removes the edit. */
  setCell(keyStr: string, key: Record<string, Value>, col: string, value: Value, orig: Value) {
    this.mutate((s) => {
      const u = s.updates[keyStr] ?? (s.updates[keyStr] = { key, set: {}, orig: {} });
      if (valuesEqual(value, orig)) {
        delete u.set[col]; delete u.orig[col];
      } else {
        u.set[col] = value; u.orig[col] = orig;
      }
      if (!Object.keys(u.set).length) delete s.updates[keyStr];
    });
  }

  /** Several cells in one undo step. */
  setCells(cells: { keyStr: string; key: Record<string, Value>; col: string; value: Value; orig: Value }[], newRowCells: { index: number; col: string; value: Value }[] = []) {
    if (!cells.length && !newRowCells.length) return;
    this.mutate((s) => {
      for (const c of cells) {
        const u = s.updates[c.keyStr] ?? (s.updates[c.keyStr] = { key: c.key, set: {}, orig: {} });
        if (valuesEqual(c.value, c.orig)) { delete u.set[c.col]; delete u.orig[c.col]; } else { u.set[c.col] = c.value; u.orig[c.col] = c.orig; }
        if (!Object.keys(u.set).length) delete s.updates[c.keyStr];
      }
      for (const n of newRowCells) if (s.inserts[n.index]) s.inserts[n.index][n.col] = n.value;
    });
  }

  setInsertCell(index: number, col: string, value: Value) {
    this.mutate((s) => { if (s.inserts[index]) s.inserts[index][col] = value; });
  }

  addInsert(values: Record<string, Value> = {}) {
    this.mutate((s) => { s.inserts.push(values); });
    return this.state.inserts.length - 1;
  }

  removeInsert(index: number) {
    this.mutate((s) => { s.inserts.splice(index, 1); });
  }

  markDelete(rows: { keyStr: string; key: Record<string, Value> }[]) {
    if (!rows.length) return;
    this.mutate((s) => {
      for (const r of rows) { s.deletes[r.keyStr] = r.key; delete s.updates[r.keyStr]; }
    });
  }

  unmarkDelete(keyStrs: string[]) {
    this.mutate((s) => { for (const k of keyStrs) delete s.deletes[k]; });
  }

  /** Revert one pending update/delete/insert entry. */
  revert(kind: 'update' | 'delete' | 'insert', id: string | number) {
    this.mutate((s) => {
      if (kind === 'update') delete s.updates[id as string];
      else if (kind === 'delete') delete s.deletes[id as string];
      else s.inserts.splice(id as number, 1);
    });
  }

  toChanges(): RowChange[] {
    const s = this.state;
    const out: RowChange[] = [];
    for (const u of Object.values(s.updates)) out.push({ type: 'update', key: u.key, set: u.set });
    for (const i of s.inserts) out.push({ type: 'insert', values: i });
    for (const k of Object.values(s.deletes)) out.push({ type: 'delete', key: k });
    return out;
  }

  summary(): string {
    const p: string[] = [];
    if (this.nUpdates) p.push(`${this.nUpdates} ${this.nUpdates === 1 ? 'edit' : 'edits'}`);
    if (this.nInserts) p.push(`${this.nInserts} ${this.nInserts === 1 ? 'new row' : 'new rows'}`);
    if (this.nDeletes) p.push(`${this.nDeletes} ${this.nDeletes === 1 ? 'deletion' : 'deletions'}`);
    return p.join(' · ');
  }
}
