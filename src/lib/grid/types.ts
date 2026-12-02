import type { Component } from 'svelte';
import type { FilterOp, Value } from '../api';

export interface MenuItem {
  label?: string;
  icon?: Component<any> | any;
  /** Shortcut string in registry syntax, e.g. 'Mod+C'. */
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  separator?: boolean;
  /** Small muted text on the right when there is no shortcut. */
  hint?: string;
  children?: MenuItem[];
  run?: () => void;
}

export interface GridColumn {
  name: string;
  dataType: string;
  pk?: boolean;
  nullable?: boolean;
}

export interface GridLayout {
  /** Pixel widths by column name. */
  widths: Record<string, number>;
  /** Display order by column name. Missing names are appended. */
  order: string[];
  /** Number of leading display columns pinned to the left. */
  pinned: number;
  hidden: string[];
}

export interface CellPos { r: number; c: number }
/** Selection in data coordinates (c indexes `columns`, not the display order). */
export interface GridSelection {
  anchor: CellPos;
  focus: CellPos;
  /** Selected via the row gutter: spans all columns. */
  rows?: boolean;
}

export interface SortSpec { column: string; dir: 'asc' | 'desc' }

export type RowFlag = 'new' | 'deleted' | undefined;

export interface CellContext {
  r: number;
  c: number;
  column: GridColumn;
  value: Value | undefined;
}

export type GridAction =
  | 'filter-eq' | 'filter-neq' | 'duplicate' | 'delete' | 'restore' | 'detail' | 'set-null' | 'set-default';

export const emptyLayout = (): GridLayout => ({ widths: {}, order: [], pinned: 0, hidden: [] });

export interface CellEdit {
  /** Row index in the grid's coordinates. */
  r: number;
  /** Column index into `columns`. */
  c: number;
  column: GridColumn;
  value: Value;
  old: Value | undefined;
}

export interface SelectionInfo {
  r0: number; r1: number;
  /** Data column indexes covered, in display order. */
  cols: number[];
  /** Number of cells. */
  cells: number;
  wholeRows: boolean;
  /** Active cell in data coordinates. */
  active: { r: number; c: number };
}

export interface ActionCtx {
  /** Affected row indexes (the selected rows, or the clicked row when outside the selection). */
  rows: number[];
  r: number;
  c: number;
  column: GridColumn;
  value: Value | undefined;
}

export interface FilterItem { id: string; column: string; op: FilterOp; value?: Value }
