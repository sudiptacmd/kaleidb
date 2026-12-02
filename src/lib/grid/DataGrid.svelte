<script lang="ts">
  /**
   * Virtualized data grid. Rows and columns are windowed: only what is on screen (plus a little
   * overscan) exists in the DOM. Scrolling only moves one transformed layer and adds or removes
   * the rows entering or leaving the window.
   *
   * Data comes in through `rowCount` + `getRow(i)` (or a plain `rows` array). The grid never
   * owns data: edits are reported through `onEdit` and the parent decides what to show next.
   */
  import { onMount, untrack } from 'svelte';
  import {
    ArrowDown, ArrowUp, Ban, ChevronDown, Copy, CopyPlus, EyeOff, Funnel, FunnelX, KeyRound, PanelRight, Pin, PinOff,
    Ruler, Trash2, Undo2, ClipboardCopy,
  } from 'lucide-svelte';
  import type { DbKind, Value } from '../api';
  import { toast } from '../state/commands.svelte';
  import CellEditor from './CellEditor.svelte';
  import GridMenu from './GridMenu.svelte';
  import { cellKind, displayText, jsonPreview, kindOfType, linkOf, measureText, parseInput, plainText, valuesEqual } from './format';
  import { copyText, formatRows, type ExportFormat } from './export';
  import {
    emptyLayout, type ActionCtx, type CellEdit, type GridAction, type GridColumn, type GridLayout, type GridSelection, type MenuItem,
    type RowFlag, type SelectionInfo, type SortSpec,
  } from './types';

  let {
    columns,
    rows,
    rowCount = rows?.length ?? 0,
    getRow,
    editable = false,
    rowFlag,
    cellDirty,
    rowLabel,
    sort = [],
    onSort,
    layout = $bindable(emptyLayout()),
    onSelectionChange,
    onEdit,
    onAction,
    onRange,
    onOpenDetail,
    onScroll,
    scroll,
    dbKind,
    tablePath,
    loading = false,
    empty,
    maxAutofit = 520,
  }: {
    columns: GridColumn[];
    /** Simple data source: a plain array. Ignored when `getRow` is given. */
    rows?: Value[][];
    /** Total number of rows, including ones not loaded yet. */
    rowCount?: number;
    /** Row accessor. Return undefined for rows that are not loaded yet (drawn as skeletons). */
    getRow?: (i: number) => Value[] | undefined;
    /** Allows inline editing. Edits are reported via onEdit; the grid does not change data. */
    editable?: boolean;
    rowFlag?: (i: number) => RowFlag;
    /** True when the cell has an unsaved edit. */
    cellDirty?: (i: number, c: number) => boolean;
    /** Custom gutter text. Default is the 1-based row number. */
    rowLabel?: (i: number) => string;
    sort?: SortSpec[];
    onSort?: (sort: SortSpec[]) => void;
    layout?: GridLayout;
    onSelectionChange?: (info: SelectionInfo | null) => void;
    onEdit?: (edits: CellEdit[]) => void;
    onAction?: (action: GridAction, ctx: ActionCtx) => void;
    /** Visible row window, for lazy loading. */
    onRange?: (first: number, last: number) => void;
    onOpenDetail?: () => void;
    onScroll?: (top: number, left: number) => void;
    /** Scroll position restored on mount. */
    scroll?: { top: number; left: number };
    dbKind?: DbKind;
    tablePath?: string[];
    loading?: boolean;
    empty?: import('svelte').Snippet;
    maxAutofit?: number;
  } = $props();

  const OVERSCAN = 6;
  const HDR_H = 42;

  const get = (i: number): Value[] | undefined => (getRow ? getRow(i) : rows?.[i]);

  // ---- element + metrics -------------------------------------------------------------
  let scroller = $state<HTMLDivElement>();
  let wrap = $state<HTMLDivElement>();
  let vw = $state(800);
  let vh = $state(400);
  let st = $state(0);
  let sl = $state(0);
  let rowH = $state(28);

  onMount(() => {
    const readH = () => {
      const v = parseFloat(getComputedStyle(wrap!).getPropertyValue('--row-h'));
      if (v > 8) rowH = v;
    };
    readH();
    const mo = new MutationObserver(readH);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['data-density'] });
    const ro = new ResizeObserver(() => {
      if (!scroller) return;
      vw = scroller.clientWidth;
      vh = scroller.clientHeight;
    });
    ro.observe(scroller!);
    vw = scroller!.clientWidth;
    vh = scroller!.clientHeight;
    if (scroll) {
      scroller!.scrollTop = scroll.top;
      scroller!.scrollLeft = scroll.left;
      st = scroll.top;
      sl = scroll.left;
    }
    return () => { mo.disconnect(); ro.disconnect(); };
  });

  function onscroll() {
    if (!scroller) return;
    st = scroller.scrollTop;
    sl = scroller.scrollLeft;
    onScroll?.(st, sl);
    if (menu) menu = null;
  }

  // ---- columns -----------------------------------------------------------------------
  /** Data indexes of visible columns in display order. */
  const cols = $derived.by(() => {
    const hidden = new Set(layout.hidden);
    const byName = new Map(columns.map((c, i) => [c.name, i]));
    const seen = new Set<number>();
    const out: number[] = [];
    for (const n of layout.order) {
      const i = byName.get(n);
      if (i !== undefined && !seen.has(i)) { seen.add(i); if (!hidden.has(n)) out.push(i); }
    }
    columns.forEach((c, i) => { if (!seen.has(i) && !hidden.has(c.name)) out.push(i); });
    return out;
  });
  const typeKinds = $derived(columns.map((c) => kindOfType(c.dataType)));

  let autoW = $state<Record<string, number>>({});
  const widths = $derived(cols.map((d) => layout.widths[columns[d].name] ?? autoW[columns[d].name] ?? 160));
  const offs = $derived.by(() => {
    const o = new Array<number>(widths.length + 1);
    let x = 0;
    for (let i = 0; i < widths.length; i++) { o[i] = x; x += widths[i]; }
    o[widths.length] = x;
    return o;
  });
  const gutterW = $derived(Math.max(48, String(Math.max(rowCount, 1)).length * 8 + 28));
  const pinnedN = $derived(Math.min(layout.pinned, cols.length));
  const pinnedW = $derived(offs[pinnedN] ?? 0);
  const totalW = $derived(gutterW + (offs[cols.length] ?? 0) + 1);
  const bodyH = $derived(rowCount * rowH);

  function sampleRows(max = 120): Value[][] {
    const out: Value[][] = [];
    const n = rowCount;
    if (!n) return out;
    const step = Math.max(1, Math.floor(Math.min(n, 4000) / max));
    for (let i = 0; i < Math.min(n, 4000) && out.length < max; i += step) {
      const r = get(i);
      if (r) out.push(r);
    }
    return out;
  }

  function fitWidth(d: number, sample: Value[][]): number {
    const col = columns[d];
    const tk = typeKinds[d];
    let w = measureText(col.name, '500 12px "Inter Variable", system-ui, sans-serif') + (col.pk ? 40 : 28);
    w = Math.max(w, measureText(col.dataType, '11px "Inter Variable", system-ui, sans-serif') + 20);
    let m = 0;
    for (const r of sample) {
      const v = r[d];
      const k = cellKind(v, tk);
      const t = k === 'bool' ? 'false' : displayText(v, k);
      const tw = measureText(t.length > 80 ? t.slice(0, 80) : t);
      if (tw > m) m = tw;
    }
    return Math.round(Math.min(maxAutofit, Math.max(64, Math.max(w + 4, m + 24))));
  }

  // Initial widths: computed once per column set from a sample of rows.
  let autoKey = '';
  $effect(() => {
    const names = columns.map((c) => c.name + ':' + c.dataType).join('|');
    const has = rowCount > 0 && get(0) !== undefined;
    const key = names + (has ? '#1' : '#0');
    if (key === autoKey) return;
    untrack(() => {
      autoKey = key;
      const sample = has ? sampleRows(60) : [];
      const next: Record<string, number> = {};
      columns.forEach((c, d) => { next[c.name] = Math.min(360, fitWidth(d, sample)); });
      autoW = next;
    });
  });

  function autofit(p: number) {
    const d = cols[p];
    if (d === undefined) return;
    const w = fitWidth(d, sampleRows(300));
    layout = { ...layout, widths: { ...layout.widths, [columns[d].name]: w } };
  }
  function autofitAll() {
    const sample = sampleRows(300);
    const w: Record<string, number> = { ...layout.widths };
    for (const d of cols) w[columns[d].name] = fitWidth(d, sample);
    layout = { ...layout, widths: w };
  }

  // ---- visible window ----------------------------------------------------------------
  const firstRow = $derived(Math.max(0, Math.floor(st / rowH) - OVERSCAN));
  const lastRow = $derived(Math.min(rowCount - 1, Math.ceil((st + vh) / rowH) + OVERSCAN));
  const visRows = $derived.by(() => {
    const a: number[] = [];
    for (let i = firstRow; i <= lastRow; i++) a.push(i);
    return a;
  });
  const firstVisCol = $derived.by(() => {
    const left = sl + pinnedW;
    let lo = pinnedN, hi = cols.length - 1, ans = pinnedN;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (offs[mid + 1] > left) { ans = mid; hi = mid - 1; } else lo = mid + 1;
    }
    return Math.max(pinnedN, ans - 1);
  });
  const lastVisCol = $derived.by(() => {
    const right = sl + vw - gutterW;
    let p = firstVisCol;
    while (p < cols.length - 1 && offs[p + 1] < right) p++;
    return Math.min(cols.length - 1, p + 1);
  });
  const spacerW = $derived(Math.max(0, (offs[firstVisCol] ?? 0) - pinnedW));
  const pinPos = $derived(Array.from({ length: pinnedN }, (_, i) => i));
  const visPos = $derived.by(() => {
    const a: number[] = [];
    for (let p = firstVisCol; p <= lastVisCol; p++) a.push(p);
    return a;
  });

  $effect(() => {
    const f = Math.max(0, Math.floor(st / rowH));
    const l = Math.min(rowCount - 1, Math.ceil((st + vh) / rowH));
    untrack(() => onRange?.(f, l));
  });

  // ---- selection ---------------------------------------------------------------------
  let sel = $state.raw<GridSelection | null>(null);
  const sr = $derived.by(() => {
    if (!sel || !cols.length || !rowCount) return null;
    const maxC = cols.length - 1;
    return {
      r0: Math.min(sel.anchor.r, sel.focus.r), r1: Math.max(sel.anchor.r, sel.focus.r),
      c0: sel.rows ? 0 : Math.min(sel.anchor.c, sel.focus.c, maxC), c1: sel.rows ? maxC : Math.min(maxC, Math.max(sel.anchor.c, sel.focus.c)),
    };
  });

  $effect(() => {
    const s = sr;
    const f = sel?.focus;
    untrack(() => {
      if (!s || !f) return onSelectionChange?.(null);
      const sc: number[] = [];
      for (let p = s.c0; p <= s.c1; p++) sc.push(cols[p]);
      onSelectionChange?.({
        r0: s.r0, r1: s.r1, cols: sc, cells: (s.r1 - s.r0 + 1) * sc.length,
        wholeRows: !!sel?.rows, active: { r: f.r, c: cols[Math.min(f.c, cols.length - 1)] },
      });
    });
  });

  // Keep the selection valid when data shrinks or columns change.
  $effect(() => {
    const n = rowCount, m = cols.length;
    untrack(() => {
      if (!sel) return;
      if (!n || !m) { sel = null; return; }
      const clamp = (p: { r: number; c: number }) => ({ r: Math.min(p.r, n - 1), c: Math.min(p.c, m - 1) });
      if (sel.anchor.r >= n || sel.focus.r >= n || sel.anchor.c >= m || sel.focus.c >= m) sel = { ...sel, anchor: clamp(sel.anchor), focus: clamp(sel.focus) };
    });
  });

  function setSel(anchor: { r: number; c: number }, focus = anchor, rowsMode = false) {
    sel = { anchor, focus, rows: rowsMode };
  }

  const selectedRows = (): number[] => {
    if (!sr) return [];
    const a: number[] = [];
    for (let r = sr.r0; r <= sr.r1; r++) a.push(r);
    return a;
  };

  // ---- hit testing -------------------------------------------------------------------
  function colAtX(x: number): number {
    // x relative to the scroller's left edge (viewport px).
    if (x < gutterW) return -1;
    const xx = x - gutterW;
    const logical = xx < pinnedW ? xx : xx + sl;
    let lo = 0, hi = cols.length - 1;
    if (logical >= offs[cols.length]) return cols.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (offs[mid] <= logical) lo = mid; else hi = mid - 1;
    }
    return lo;
  }
  function rowAtY(y: number): number {
    return Math.max(0, Math.min(rowCount - 1, Math.floor((y - HDR_H + st) / rowH)));
  }
  function hit(e: { clientX: number; clientY: number }): { r: number; c: number; inHeader: boolean; inBar: boolean } {
    const rect = scroller!.getBoundingClientRect();
    const x = e.clientX - rect.left, y = e.clientY - rect.top;
    return { r: rowAtY(y), c: colAtX(x), inHeader: y < HDR_H, inBar: x > scroller!.clientWidth || y > scroller!.clientHeight };
  }

  // ---- scrolling into view -----------------------------------------------------------
  function reveal(r: number, p: number) {
    if (!scroller) return;
    const top = r * rowH;
    if (top < st) scroller.scrollTop = top;
    else if (top + rowH > st + vh - HDR_H) scroller.scrollTop = top + rowH - (vh - HDR_H);
    if (p >= pinnedN) {
      const left = offs[p], right = offs[p + 1];
      const viewL = sl + pinnedW, viewR = sl + vw - gutterW;
      if (left < viewL) scroller.scrollLeft = left - pinnedW;
      else if (right > viewR) scroller.scrollLeft = right - (vw - gutterW);
    }
  }

  // ---- pointer: selection ------------------------------------------------------------
  let dragging = $state<{ rowsMode: boolean } | null>(null);
  let lastPtr = { clientX: 0, clientY: 0 };
  let raf = 0;

  function autoscroll() {
    raf = 0;
    if (!dragging || !scroller) return;
    const rect = scroller.getBoundingClientRect();
    const dy = lastPtr.clientY < rect.top + HDR_H + 16 ? -(rect.top + HDR_H + 16 - lastPtr.clientY) : lastPtr.clientY > rect.bottom - 16 ? lastPtr.clientY - (rect.bottom - 16) : 0;
    const dx = lastPtr.clientX < rect.left + gutterW + pinnedW + 16 ? -(rect.left + gutterW + pinnedW + 16 - lastPtr.clientX) : lastPtr.clientX > rect.right - 16 ? lastPtr.clientX - (rect.right - 16) : 0;
    if (dx || dy) {
      scroller.scrollTop += Math.max(-40, Math.min(40, dy / 2));
      if (!dragging.rowsMode) scroller.scrollLeft += Math.max(-40, Math.min(40, dx / 2));
      extendTo(lastPtr);
      raf = requestAnimationFrame(autoscroll);
    }
  }
  function extendTo(e: { clientX: number; clientY: number }) {
    if (!sel || !dragging) return;
    const h = hit(e);
    const c = dragging.rowsMode ? sel.focus.c : Math.max(0, h.c);
    if (h.r !== sel.focus.r || c !== sel.focus.c) sel = { ...sel, focus: { r: h.r, c } };
  }

  function pdown(e: PointerEvent) {
    if (!scroller) return;
    const t = e.target as HTMLElement;
    if (t.closest('.hdr') || t.closest('[data-editor]')) return;
    const h = hit(e);
    if (h.inBar || h.inHeader || !rowCount || !cols.length) return;
    scroller.focus({ preventScroll: true });
    if (e.button === 2 && sr && h.r >= sr.r0 && h.r <= sr.r1 && (h.c < 0 || (h.c >= sr.c0 && h.c <= sr.c1))) return;
    if (e.button !== 0 && e.button !== 2) return;
    const rowsMode = h.c < 0;
    const c = rowsMode ? 0 : h.c;
    // Cmd/Ctrl+click on a link opens it.
    if (e.button === 0 && (e.metaKey || e.ctrlKey) && !rowsMode) {
      const v = get(h.r)?.[cols[c]];
      const link = typeof v === 'string' ? linkOf(v) : null;
      if (link) { window.open(link, '_blank', 'noopener'); return; }
    }
    // A plain click on the cell that's already the only selection starts editing at the click point (on pointer up, so drags still select).
    pendingClickEdit = e.button === 0 && !e.shiftKey && !e.metaKey && !e.ctrlKey && !rowsMode && !!sel && !editing &&
      sel.anchor.r === sel.focus.r && sel.anchor.c === sel.focus.c && sel.focus.r === h.r && sel.focus.c === c
      ? { r: h.r, p: c, x: e.clientX } : null;
    if (e.shiftKey && sel) sel = { anchor: sel.anchor, focus: { r: h.r, c: rowsMode ? sel.focus.c : c }, rows: rowsMode ? true : sel.rows && false };
    else sel = { anchor: { r: h.r, c }, focus: { r: h.r, c }, rows: rowsMode };
    if (e.button === 0) {
      dragging = { rowsMode };
      lastPtr = e;
      scroller.setPointerCapture(e.pointerId);
    }
  }
  function pmove(e: PointerEvent) {
    if (!dragging) return;
    lastPtr = e;
    extendTo(e);
    if (!raf) raf = requestAnimationFrame(autoscroll);
  }
  let pendingClickEdit: { r: number; p: number; x: number } | null = null;
  function pup(e: PointerEvent) {
    const pce = pendingClickEdit;
    pendingClickEdit = null;
    if (!dragging) return;
    dragging = null;
    if (scroller?.hasPointerCapture(e.pointerId)) scroller.releasePointerCapture(e.pointerId);
    if (pce && editable && sel && sel.focus.r === pce.r && sel.focus.c === pce.p && sel.anchor.r === pce.r && sel.anchor.c === pce.p) {
      const v = get(pce.r)?.[cols[pce.p]];
      // Booleans toggle on double-click / Enter instead, so a stray click never flips them.
      if (!(typeof v === 'boolean' && cellKind(v, typeKinds[cols[pce.p]]) === 'bool')) startEdit(pce.r, pce.p, undefined, e.clientX);
    }
  }
  function dblclick(e: MouseEvent) {
    const t = e.target as HTMLElement;
    if (t.closest('.hdr') || t.closest('[data-editor]')) return;
    const h = hit(e);
    if (h.inBar || h.inHeader || h.c < 0 || !rowCount) return;
    if (editing && editing.r === h.r && editing.p === h.c) return;
    if (editable) startEdit(h.r, h.c, undefined, e.clientX);
    else onOpenDetail?.();
  }

  // ---- editing -----------------------------------------------------------------------
  let editing = $state<{ r: number; p: number; initial?: string; caretX?: number } | null>(null);

  export function startEdit(r: number, p: number, initial?: string, caretX?: number) {
    if (!editable || r < 0 || p < 0 || p >= cols.length) return;
    if (rowFlag?.(r) === 'deleted') return;
    const row = get(r);
    if (!row) return;
    const d = cols[p];
    const v = row[d];
    const col = columns[d];
    if (cellKind(v, typeKinds[d]) === 'bool' && typeof v === 'boolean' && initial === undefined) {
      emitEdits([{ r, c: d, column: col, value: !v, old: v }]);
      return;
    }
    setSel({ r, c: p });
    reveal(r, p);
    editing = { r, p, initial, caretX };
  }

  function emitEdits(list: CellEdit[]) {
    const real = list.filter((e) => !valuesEqual(e.value, e.old));
    if (real.length) onEdit?.(real);
  }

  function finishEdit(value: Value, move: 'down' | 'right' | 'left' | 'none') {
    const ed = editing;
    if (!ed) return;
    editing = null;
    const d = cols[ed.p];
    emitEdits([{ r: ed.r, c: d, column: columns[d], value, old: get(ed.r)?.[d] }]);
    let { r, p } = ed;
    if (move === 'down') r = Math.min(rowCount - 1, r + 1);
    else if (move === 'right') p = Math.min(cols.length - 1, p + 1);
    else if (move === 'left') p = Math.max(0, p - 1);
    setSel({ r, c: p });
    reveal(r, p);
    scroller?.focus({ preventScroll: true });
  }
  function abortEdit() {
    editing = null;
    scroller?.focus({ preventScroll: true });
  }

  function setNullSelection() {
    if (!editable || !sr) return;
    const list: CellEdit[] = [];
    for (let r = sr.r0; r <= sr.r1 && list.length < 5000; r++) {
      const row = get(r);
      if (!row || rowFlag?.(r) === 'deleted') continue;
      for (let p = sr.c0; p <= sr.c1; p++) {
        const d = cols[p];
        if (columns[d].nullable === false) continue;
        list.push({ r, c: d, column: columns[d], value: null, old: row[d] });
      }
    }
    if (!list.length) toast('info', 'These columns do not allow NULL');
    emitEdits(list);
  }

  // ---- copy / paste ------------------------------------------------------------------
  function gather(withRows = true): { names: string[]; data: Value[][] } | null {
    if (!sr) return null;
    const names: string[] = [];
    for (let p = sr.c0; p <= sr.c1; p++) names.push(columns[cols[p]].name);
    const data: Value[][] = [];
    if (withRows) {
      for (let r = sr.r0; r <= sr.r1; r++) {
        const row = get(r);
        if (!row) continue;
        const out: Value[] = [];
        for (let p = sr.c0; p <= sr.c1; p++) out.push(row[cols[p]] ?? null);
        data.push(out);
      }
    }
    return { names, data };
  }

  export async function copySelection(fmt: ExportFormat | 'tsv-header' = 'tsv') {
    const g = gather();
    if (!g) return;
    const f: ExportFormat = fmt === 'tsv-header' ? 'tsv' : fmt;
    let text: string;
    if (f === 'tsv' && fmt === 'tsv') text = formatRows('tsv', g.names, g.data, { header: false });
    else text = formatRows(f, g.names, g.data, { path: tablePath, dbKind, header: true });
    if (f === 'tsv' && fmt === 'tsv') text = text.replace(/\n$/, '');
    const ok = await copyText(text);
    const nCells = g.data.length * g.names.length;
    if (ok) toast('success', nCells === 1 ? 'Copied cell' : `Copied ${g.data.length.toLocaleString()} ${g.data.length === 1 ? 'row' : 'rows'} × ${g.names.length} ${g.names.length === 1 ? 'column' : 'columns'}`);
    else toast('error', 'Could not copy. The browser blocked clipboard access.');
  }

  function parseClipboard(text: string): string[][] {
    const t = text.replace(/\r\n/g, '\n').replace(/\n$/, '');
    return t.split('\n').map((l) => l.split('\t'));
  }

  function paste(e: ClipboardEvent) {
    if (!editable || !sel || editing) return;
    const text = e.clipboardData?.getData('text/plain');
    if (!text) return;
    e.preventDefault();
    const grid = parseClipboard(text);
    const r0 = sr!.r0, p0 = sr!.c0;
    const list: CellEdit[] = [];
    let bad = 0;
    // A single value pasted over a larger selection fills the selection.
    const fill = grid.length === 1 && grid[0].length === 1 && (sr!.r1 > sr!.r0 || sr!.c1 > sr!.c0);
    const nR = fill ? sr!.r1 - sr!.r0 + 1 : grid.length;
    const nC = fill ? sr!.c1 - sr!.c0 + 1 : Math.max(...grid.map((g) => g.length));
    for (let i = 0; i < nR && list.length < 5000; i++) {
      const r = r0 + i;
      const row = r < rowCount ? get(r) : undefined;
      if (!row || rowFlag?.(r) === 'deleted') continue;
      for (let j = 0; j < nC; j++) {
        const p = p0 + j;
        if (p >= cols.length) break;
        const d = cols[p];
        const raw = fill ? grid[0][0] : grid[i][j];
        if (raw === undefined) continue;
        const col = columns[d];
        const nullable = col.nullable !== false;
        const res = raw === '' && nullable ? { ok: true as const, value: null } : parseInput(raw, typeKinds[d], nullable, col.dataType);
        if (!res.ok) { bad++; continue; }
        list.push({ r, c: d, column: col, value: res.value, old: row[d] });
      }
    }
    emitEdits(list);
    if (bad) toast('warning', `${bad} pasted ${bad === 1 ? 'value was' : 'values were'} skipped because they do not fit the column type`);
  }

  // ---- keyboard ----------------------------------------------------------------------
  function move(dr: number, dp: number, extend: boolean) {
    if (!rowCount || !cols.length) return;
    if (!sel) { setSel({ r: 0, c: 0 }); reveal(0, 0); return; }
    const f = sel.focus;
    const nf = { r: Math.max(0, Math.min(rowCount - 1, f.r + dr)), c: Math.max(0, Math.min(cols.length - 1, f.c + dp)) };
    if (extend) sel = { anchor: sel.anchor, focus: nf, rows: sel.rows };
    else sel = { anchor: nf, focus: nf };
    reveal(nf.r, nf.c);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.target !== scroller) return;
    const mod = e.metaKey || e.ctrlKey;
    const page = Math.max(1, Math.floor((vh - HDR_H) / rowH) - 1);
    switch (e.key) {
      case 'ArrowDown': e.preventDefault(); return mod ? jump(rowCount - 1, null, e.shiftKey) : move(1, 0, e.shiftKey);
      case 'ArrowUp': e.preventDefault(); return mod ? jump(0, null, e.shiftKey) : move(-1, 0, e.shiftKey);
      case 'ArrowRight': e.preventDefault(); return mod ? jump(null, cols.length - 1, e.shiftKey) : move(0, 1, e.shiftKey);
      case 'ArrowLeft': e.preventDefault(); return mod ? jump(null, 0, e.shiftKey) : move(0, -1, e.shiftKey);
      case 'PageDown': e.preventDefault(); return move(page, 0, e.shiftKey);
      case 'PageUp': e.preventDefault(); return move(-page, 0, e.shiftKey);
      case 'Home': e.preventDefault(); return mod ? jump(0, 0, e.shiftKey) : jump(null, 0, e.shiftKey);
      case 'End': e.preventDefault(); return mod ? jump(rowCount - 1, cols.length - 1, e.shiftKey) : jump(null, cols.length - 1, e.shiftKey);
      case 'Tab': {
        e.preventDefault();
        if (!sel) return move(0, 0, false);
        const f = sel.focus;
        if (!e.shiftKey) {
          if (f.c < cols.length - 1) return move(0, 1, false);
          if (f.r < rowCount - 1) { const nf = { r: f.r + 1, c: 0 }; setSel(nf); reveal(nf.r, 0); }
        } else if (f.c > 0) return move(0, -1, false);
        else if (f.r > 0) { const nf = { r: f.r - 1, c: cols.length - 1 }; setSel(nf); reveal(nf.r, nf.c); }
        return;
      }
      case 'Enter':
      case 'F2':
        if (sel) { e.preventDefault(); if (editable) startEdit(sel.focus.r, sel.focus.c); else onOpenDetail?.(); }
        return;
      case 'Escape':
        if (sel && (sr!.r0 !== sr!.r1 || sr!.c0 !== sr!.c1)) { e.preventDefault(); setSel(sel.focus); }
        return;
      case ' ':
        if (!mod && sel) { e.preventDefault(); onOpenDetail?.(); }
        return;
      case 'Delete':
        if (editable && sr) { e.preventDefault(); fire('delete'); }
        return;
      case 'Backspace':
        if (mod && editable) { e.preventDefault(); setNullSelection(); }
        return;
      case 'a':
      case 'A':
        if (mod && rowCount) { e.preventDefault(); sel = { anchor: { r: 0, c: 0 }, focus: { r: rowCount - 1, c: cols.length - 1 } }; }
        return;
      case 'c':
      case 'C':
        if (mod) { e.preventDefault(); copySelection(e.shiftKey ? 'tsv-header' : 'tsv'); }
        return;
    }
    if (editable && !mod && !e.altKey && e.key.length === 1 && sel) {
      e.preventDefault();
      startEdit(sel.focus.r, sel.focus.c, e.key);
    }
  }

  function jump(r: number | null, p: number | null, extend: boolean) {
    if (!sel) { if (rowCount && cols.length) { setSel({ r: r ?? 0, c: p ?? 0 }); } return; }
    const nf = { r: r ?? sel.focus.r, c: p ?? sel.focus.c };
    sel = extend ? { anchor: sel.anchor, focus: nf, rows: sel.rows } : { anchor: nf, focus: nf };
    reveal(nf.r, nf.c);
  }

  // ---- actions and menus -------------------------------------------------------------
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  function ctxFor(r: number, p: number): ActionCtx {
    const d = cols[Math.max(0, p)] ?? 0;
    const inSel = sr && r >= sr.r0 && r <= sr.r1;
    return { rows: inSel ? selectedRows() : [r], r, c: d, column: columns[d], value: get(r)?.[d] };
  }

  function fire(a: GridAction) {
    if (!sel) return;
    onAction?.(a, ctxFor(sel.focus.r, sel.focus.c));
  }

  function contextmenu(e: MouseEvent) {
    const t = e.target as HTMLElement;
    if (t.closest('.hdr') || t.closest('[data-editor]')) return;
    e.preventDefault();
    const h = hit(e);
    if (h.inBar || h.inHeader || !rowCount || h.c < 0 && false) return;
    if (!sr || h.r < sr.r0 || h.r > sr.r1 || (h.c >= 0 && (h.c < sr.c0 || h.c > sr.c1))) setSel({ r: h.r, c: Math.max(0, h.c) }, { r: h.r, c: Math.max(0, h.c) }, h.c < 0);
    const ctx = ctxFor(h.r, Math.max(0, h.c));
    const single = sr!.r0 === sr!.r1 && sr!.c0 === sr!.c1;
    const flagged = rowFlag?.(h.r);
    const plural = ctx.rows.length > 1;
    const copyAs = (label: string, f: ExportFormat, hint?: string): MenuItem => ({ label, hint, run: () => copySelection(f) });
    const items: MenuItem[] = [
      { label: 'Copy', icon: Copy, shortcut: 'Mod+C', run: () => copySelection('tsv') },
      { label: 'Copy with headers', shortcut: 'Mod+Shift+C', run: () => copySelection('tsv-header') },
      {
        label: 'Copy as', icon: ClipboardCopy,
        children: [
          copyAs('CSV', 'csv'), copyAs('JSON', 'json'), copyAs('Markdown table', 'markdown'),
          copyAs('SQL INSERT', 'sql-insert'), copyAs('SQL IN list', 'sql-in'),
        ],
      },
      { separator: true },
    ];
    if (editable) {
      items.push({ label: 'Set NULL', icon: Ban, shortcut: 'Mod+Backspace', disabled: flagged === 'deleted', run: setNullSelection });
    }
    if (single || ctx.rows.length === 1) {
      items.push({ label: 'Filter by this value', icon: Funnel, run: () => onAction?.('filter-eq', ctx) });
      items.push({ label: 'Exclude this value', icon: FunnelX, run: () => onAction?.('filter-neq', ctx) });
    }
    items.push({ separator: true });
    items.push({ label: 'Open row detail', icon: PanelRight, shortcut: 'Space', run: () => onOpenDetail?.() });
    if (editable) {
      items.push({ label: plural ? `Duplicate ${ctx.rows.length} rows` : 'Duplicate row', icon: CopyPlus, run: () => onAction?.('duplicate', ctx) });
      items.push(flagged === 'deleted'
        ? { label: plural ? 'Restore rows' : 'Restore row', icon: Undo2, run: () => onAction?.('restore', ctx) }
        : { label: plural ? `Delete ${ctx.rows.length} rows` : 'Delete row', icon: Trash2, danger: true, shortcut: 'Delete', run: () => onAction?.('delete', ctx) });
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  // ---- header ------------------------------------------------------------------------
  let hdrDrag = $state<{ from: number; active: boolean; over: number } | null>(null);
  let resizing = $state<{ p: number } | null>(null);

  function nextSort(name: string, additive: boolean): SortSpec[] {
    const cur = sort.find((s) => s.column === name);
    const next: 'asc' | 'desc' | null = !cur ? 'asc' : cur.dir === 'asc' ? 'desc' : null;
    if (additive) {
      const rest = sort.filter((s) => s.column !== name);
      return next ? [...rest, { column: name, dir: next }] : rest;
    }
    return next ? [{ column: name, dir: next }] : [];
  }
  function setSort(name: string, dir: 'asc' | 'desc' | null) {
    onSort?.(dir ? [{ column: name, dir }] : sort.filter((s) => s.column !== name));
  }

  function overFromX(clientX: number): number {
    const rect = scroller!.getBoundingClientRect();
    const x = clientX - rect.left;
    const c = Math.max(0, colAtX(Math.max(x, gutterW)));
    const logicalLeft = c < pinnedN ? gutterW + offs[c] : gutterW + offs[c] - sl;
    const mid = logicalLeft + widths[c] / 2;
    return x > mid ? c + 1 : c;
  }

  function hdown(e: PointerEvent, p: number) {
    if (e.button !== 0) return;
    const t = e.target as HTMLElement;
    if (t.closest('.rz') || t.closest('.hm')) return;
    const sx = e.clientX;
    let started = false;
    const mv = (ev: PointerEvent) => {
      if (!started && Math.abs(ev.clientX - sx) < 5) return;
      started = true;
      hdrDrag = { from: p, active: true, over: overFromX(ev.clientX) };
    };
    const up = (ev: PointerEvent) => {
      removeEventListener('pointermove', mv);
      removeEventListener('pointerup', up);
      if (started && hdrDrag) {
        const over = hdrDrag.over;
        hdrDrag = null;
        reorder(p, over);
      } else {
        hdrDrag = null;
        const name = columns[cols[p]].name;
        onSort?.(nextSort(name, ev.shiftKey));
      }
    };
    addEventListener('pointermove', mv);
    addEventListener('pointerup', up);
    scroller?.focus({ preventScroll: true });
  }

  function reorder(from: number, over: number) {
    const to = over > from ? over - 1 : over;
    if (to === from) return;
    const names = cols.map((d) => columns[d].name);
    const [n] = names.splice(from, 1);
    names.splice(to, 0, n);
    const hiddenOrder = layout.order.filter((x) => !names.includes(x));
    layout = { ...layout, order: [...names, ...hiddenOrder] };
  }

  function rzdown(e: PointerEvent, p: number) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const name = columns[cols[p]].name;
    const sx = e.clientX;
    const w0 = widths[p];
    resizing = { p };
    const mv = (ev: PointerEvent) => {
      layout = { ...layout, widths: { ...layout.widths, [name]: Math.round(Math.max(44, Math.min(1600, w0 + ev.clientX - sx))) } };
    };
    const up = () => {
      removeEventListener('pointermove', mv);
      removeEventListener('pointerup', up);
      resizing = null;
    };
    addEventListener('pointermove', mv);
    addEventListener('pointerup', up);
  }

  function headerMenu(e: MouseEvent, p: number, anchor?: HTMLElement) {
    e.preventDefault();
    e.stopPropagation();
    const d = cols[p];
    const name = columns[d].name;
    const cur = sort.find((s) => s.column === name);
    const r = anchor?.getBoundingClientRect();
    const hiddenCols = layout.hidden;
    const items: MenuItem[] = [
      { label: 'Sort ascending', icon: ArrowUp, run: () => setSort(name, 'asc'), hint: cur?.dir === 'asc' ? 'on' : undefined },
      { label: 'Sort descending', icon: ArrowDown, run: () => setSort(name, 'desc'), hint: cur?.dir === 'desc' ? 'on' : undefined },
      { label: 'Clear sort', disabled: !cur, run: () => setSort(name, null) },
      { separator: true },
      pinnedN === p + 1
        ? { label: 'Unpin columns', icon: PinOff, run: () => (layout = { ...layout, pinned: 0 }) }
        : { label: p === 0 ? 'Pin this column' : `Pin columns up to ${name}`, icon: Pin, run: () => (layout = { ...layout, pinned: p + 1 }) },
      { label: 'Autofit width', icon: Ruler, run: () => autofit(p) },
      { label: 'Autofit all columns', run: autofitAll },
      { separator: true },
      { label: 'Copy column name', icon: Copy, run: () => { copyText(name); toast('success', 'Copied column name'); } },
      { label: 'Hide column', icon: EyeOff, disabled: cols.length < 2, run: () => (layout = { ...layout, hidden: [...layout.hidden, name], pinned: Math.min(layout.pinned, cols.length - 2) }) },
    ];
    if (hiddenCols.length) {
      items.push({
        label: `Show hidden (${hiddenCols.length})`,
        children: [
          ...hiddenCols.map((h) => ({ label: h, run: () => (layout = { ...layout, hidden: layout.hidden.filter((x) => x !== h) }) })),
          { separator: true },
          { label: 'Show all', run: () => (layout = { ...layout, hidden: [] }) },
        ],
      });
    }
    menu = { x: r ? r.left : e.clientX, y: r ? r.bottom + 2 : e.clientY, items };
  }

  // ---- exports for parents -----------------------------------------------------------
  export function focus() { scroller?.focus({ preventScroll: true }); }
  export function scrollToRow(r: number) { if (scroller) { scroller.scrollTop = Math.max(0, r * rowH - 2 * rowH); } }
  export function selectCell(r: number, p = 0) { if (r >= 0 && r < rowCount) { setSel({ r, c: p }); reveal(r, p); } }
  export function selectAll() { if (rowCount) sel = { anchor: { r: 0, c: 0 }, focus: { r: rowCount - 1, c: cols.length - 1 } }; }
  export function clearSelection() { sel = null; }
  export function autofitColumns() { autofitAll(); }
  export function getSelection(): SelectionInfo | null {
    if (!sr || !sel) return null;
    return { r0: sr.r0, r1: sr.r1, cols: cols.slice(sr.c0, sr.c1 + 1), cells: (sr.r1 - sr.r0 + 1) * (sr.c1 - sr.c0 + 1), wholeRows: !!sel.rows, active: { r: sel.focus.r, c: cols[sel.focus.c] } };
  }
  /** Visible, display-ordered column data indexes. */
  export function visibleColumns() { return cols.slice(); }

  // ---- render helpers ----------------------------------------------------------------
  const sortIndex = $derived(new Map(sort.map((s, i) => [s.column, { dir: s.dir, n: i + 1 }])));
  const dropX = $derived.by(() => {
    if (!hdrDrag?.active) return -1;
    const o = Math.min(hdrDrag.over, cols.length);
    return o <= pinnedN ? gutterW + (offs[o] ?? 0) : gutterW + (offs[o] ?? 0) - sl;
  });
  const isNumKind = (d: number) => typeKinds[d] === 'number';
</script>

<div class="wrap" bind:this={wrap}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="scroller" class:dragging={!!dragging} class:resizing={!!resizing}
    bind:this={scroller} tabindex="0" role="grid" aria-rowcount={rowCount + 1} aria-colcount={cols.length}
    aria-multiselectable="true" aria-label="Data grid"
    {onscroll} onpointerdown={pdown} onpointermove={pmove} onpointerup={pup} onpointercancel={pup}
    ondblclick={dblclick} oncontextmenu={contextmenu} {onkeydown} onpaste={paste}
    oncopy={(e) => { if (e.target === scroller) { e.preventDefault(); copySelection('tsv'); } }}
  >
    <div class="sizer" style:width="{totalW}px">
      <!-- Header -->
      <div class="hrow" style:height="{HDR_H}px" style:width="{totalW}px" role="row">
        <div class="corner" style:width="{gutterW}px" role="columnheader" aria-label="Select all">
          <button type="button" class="corner-btn" aria-label="Select all rows" onclick={() => { selectAll(); focus(); }}>#</button>
        </div>
        {#snippet hcell(p: number, pin: boolean)}
          {@const d = cols[p]}
          {@const col = columns[d]}
          {@const so = sortIndex.get(col.name)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="hdr" class:pin class:r={isNumKind(d)} class:sorted={!!so} class:lifted={hdrDrag?.active && hdrDrag.from === p}
            role="columnheader" tabindex="-1" aria-sort={so ? (so.dir === 'asc' ? 'ascending' : 'descending') : 'none'}
            style:width="{widths[p]}px" style:left={pin ? `${gutterW + offs[p]}px` : undefined}
            onpointerdown={(e) => hdown(e, p)} oncontextmenu={(e) => headerMenu(e, p)}
          >
            <div class="hl">
              {#if col.pk}<span class="pk" title="Primary key"><KeyRound size={11} strokeWidth={2} /></span>{/if}
              <span class="hn" title={col.name}>{col.name}</span>
              {#if so}
                <span class="sa" title="Sorted {so.dir === 'asc' ? 'ascending' : 'descending'}">
                  {#if so.dir === 'asc'}<ArrowUp size={12} strokeWidth={2} />{:else}<ArrowDown size={12} strokeWidth={2} />{/if}{#if sort.length > 1}<sub>{so.n}</sub>{/if}
                </span>
              {/if}
            </div>
            <div class="ht" title={col.dataType}>{col.dataType}</div>
            <button type="button" class="hm" aria-label="Column menu for {col.name}" onclick={(e) => headerMenu(e, p, e.currentTarget)}><ChevronDown size={13} strokeWidth={2} /></button>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="rz" onpointerdown={(e) => rzdown(e, p)} ondblclick={(e) => { e.stopPropagation(); autofit(p); }}></div>
          </div>
        {/snippet}
        {#each pinPos as p (p)}{@render hcell(p, true)}{/each}
        {#if spacerW > 0}<div class="sp" style:width="{spacerW}px"></div>{/if}
        {#each visPos as p (p)}{@render hcell(p, false)}{/each}
      </div>

      <!-- Body -->
      <div class="body" style:height="{bodyH}px" style:width="{totalW}px">
        <div class="layer" style:transform="translateY({firstRow * rowH}px)" style:width="{totalW}px">
          {#each visRows as i (i)}
            {@const row = get(i)}
            {@const flag = rowFlag?.(i)}
            {@const rowSel = sr !== null && i >= sr.r0 && i <= sr.r1}
            {#snippet cell(p: number, pin: boolean)}
              {@const d = cols[p]}
              {@const v = row ? row[d] : undefined}
              {@const k = cellKind(v, typeKinds[d])}
              {@const isSel = rowSel && p >= sr!.c0 && p <= sr!.c1}
              {@const isActive = !!sel && sel.focus.r === i && sel.focus.c === p}
              {@const dirty = !!cellDirty && cellDirty(i, d)}
              {@const txt = k === 'bool' ? '' : displayText(v, k)}
              {@const link = k === 'text' && typeof v === 'string' ? linkOf(v) : null}
              <div
                class="cell {k}" class:pin class:sel={isSel} class:active={isActive} class:dirty class:link={!!link}
                role="gridcell" aria-selected={isSel}
                style:width="{widths[p]}px" style:left={pin ? `${gutterW + offs[p]}px` : undefined}
                title={k === 'json' ? jsonPreview(v as Value) : txt.length > 40 ? txt : undefined}
              >
                {#if editing && editing.r === i && editing.p === p}
                  <CellEditor value={v} column={columns[d]} initial={editing.initial} caretX={editing.caretX} onCommit={finishEdit} onCancel={abortEdit} />
                {:else if k === 'bool'}
                  <span class="bchip" class:t={v === true || v === 'true'}>{String(v)}</span>
                {:else}{txt}{/if}
              </div>
            {/snippet}
            <div
              class="row" class:new={flag === 'new'} class:deleted={flag === 'deleted'} class:rowsel={rowSel && !!sel?.rows}
              style:height="{rowH}px" style:width="{totalW}px" role="row" aria-rowindex={i + 2}
            >
              <div class="gut" class:on={rowSel} style:width="{gutterW}px" aria-hidden="true">{#if flag === 'new'}<span class="gflag">+</span>{:else}{rowLabel ? rowLabel(i) : i + 1}{/if}</div>
              {#if row}
                {#each pinPos as p (p)}{@render cell(p, true)}{/each}
                {#if spacerW > 0}<div class="sp" style:width="{spacerW}px"></div>{/if}
                {#each visPos as p (p)}{@render cell(p, false)}{/each}
              {:else}
                {#if spacerW > 0}<div class="sp" style:width="{spacerW}px"></div>{/if}
                {#each visPos as p (p)}<div class="cell skel" style:width="{widths[p]}px"><span style:width="{30 + ((i * 7 + p * 13) % 50)}%"></span></div>{/each}
              {/if}
            </div>
          {/each}
        </div>
      </div>
    </div>
  </div>

  {#if dropX >= 0}<div class="drop" style:left="{dropX}px" style:height="{HDR_H}px"></div>{/if}
  {#if loading}<div class="loadbar" role="progressbar" aria-label="Loading"></div>{/if}
  {#if !rowCount && !loading}
    <div class="empty" style:top="{HDR_H}px">{#if empty}{@render empty()}{:else}<span class="muted">No rows</span>{/if}</div>
  {/if}
</div>

{#if menu}
  <GridMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .wrap { position: relative; width: 100%; height: 100%; min-height: 0; background: var(--surface-2); overflow: hidden; contain: layout paint; }
  .scroller { position: absolute; inset: 0; overflow: auto; outline: none; overscroll-behavior: contain; font-family: var(--font-mono); font-size: var(--fs-mono); }
  .scroller:focus-visible { outline: none; }
  .scroller.dragging { cursor: cell; }
  .scroller.resizing { cursor: col-resize; user-select: none; }
  .sizer { position: relative; min-height: 100%; }

  /* Header */
  .hrow { position: sticky; top: 0; z-index: 6; display: flex; background: var(--surface-1); border-bottom: 1px solid var(--line-strong); font-family: var(--font-ui); }
  .corner { position: sticky; left: 0; z-index: 8; flex: none; background: var(--surface-1); border-right: 1px solid var(--line); display: flex; }
  .corner-btn { flex: 1; border: 0; background: transparent; color: var(--faint); cursor: pointer; font-size: var(--fs-micro); }
  .corner-btn:hover { color: var(--text); background: var(--hover); }
  .hdr {
    position: relative; flex: none; height: 100%; padding: 4px 8px 0; border-right: 1px solid var(--line); background: var(--surface-1);
    display: flex; flex-direction: column; justify-content: center; gap: 1px; cursor: pointer; min-width: 0;
  }
  .hdr:hover { background: var(--hover); }
  .hdr.pin { position: sticky; z-index: 7; }
  .hdr.lifted { opacity: 0.45; }
  .hdr.r .hl, .hdr.r .ht { justify-content: flex-end; text-align: right; }
  .hl { display: flex; align-items: center; gap: 4px; min-width: 0; font-size: var(--fs-sm); font-weight: 500; color: var(--text); }
  .hn { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pk { color: var(--warning); display: inline-flex; flex: none; }
  .sa { display: inline-flex; align-items: center; color: var(--accent); flex: none; }
  .sa sub { font-size: 9px; margin-left: 1px; line-height: 1; }
  .ht { font-size: var(--fs-micro); color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; display: flex; line-height: 1.2; }
  .hm { position: absolute; right: 6px; top: 6px; width: 18px; height: 18px; padding: 0; border: 0; border-radius: var(--r-sm); background: var(--hover); color: var(--muted); display: none; align-items: center; justify-content: center; cursor: pointer; }
  .hdr:hover .hm { display: inline-flex; }
  .hm:hover { color: var(--text); background: var(--line-strong); }
  .rz { position: absolute; right: -3px; top: 0; bottom: 0; width: 7px; cursor: col-resize; z-index: 2; }
  .rz:hover, .resizing .rz:hover { background: linear-gradient(to right, transparent 3px, var(--accent) 3px, var(--accent) 5px, transparent 5px); }
  .sp { flex: none; }
  .drop { position: absolute; top: 0; width: 2px; margin-left: -1px; background: var(--accent); z-index: 20; pointer-events: none; }

  /* Body */
  .body { position: relative; }
  .layer { position: absolute; top: 0; left: 0; will-change: transform; }
  .row { display: flex; position: relative; border-bottom: 1px solid var(--line); background: var(--surface-2); }
  .row:hover { background: var(--hover); }
  .gut {
    position: sticky; left: 0; z-index: 3; flex: none; background: var(--surface-1); color: var(--faint); border-right: 1px solid var(--line);
    padding-right: 8px; text-align: right; line-height: calc(var(--row-h) - 1px); font-variant-numeric: tabular-nums; font-size: var(--fs-micro);
    overflow: hidden; font-family: var(--font-ui);
  }
  .gut.on { color: var(--text); background: var(--selection); }
  .gflag { color: var(--accent); font-weight: 600; }
  .cell {
    position: relative; flex: none; height: 100%; padding: 0 8px; border-right: 1px solid var(--line); line-height: calc(var(--row-h) - 1px);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-variant-ligatures: none; color: var(--text);
  }
  .cell.pin { position: sticky; z-index: 2; background: var(--surface-2); }
  .row:hover .cell.pin { background: var(--hover); }
  .cell.sel { background-image: linear-gradient(var(--accent-soft), var(--accent-soft)); }
  .cell.pin.sel { background-image: linear-gradient(var(--accent-soft), var(--accent-soft)); }
  .cell.active { box-shadow: inset 0 0 0 2px var(--accent); background-color: var(--surface-2); background-image: none; }
  .cell.dirty::after { content: ''; position: absolute; top: 0; right: 0; border-style: solid; border-width: 0 7px 7px 0; border-color: transparent var(--accent) transparent transparent; pointer-events: none; }
  .cell.dirty { background-image: linear-gradient(var(--accent-soft), var(--accent-soft)); }
  .cell.dirty.sel { background-image: linear-gradient(var(--accent-soft), var(--accent-soft)), linear-gradient(var(--accent-soft), var(--accent-soft)); }

  .cell.number { text-align: right; font-variant-numeric: tabular-nums; color: var(--syn-num); }
  .cell.null, .cell.default { color: var(--faint); font-style: italic; }
  .cell.default { font-size: var(--fs-sm); }
  .cell.date { color: var(--text-2); }
  .cell.oid, .cell.uuid { color: var(--text-2); }
  .cell.json { color: var(--text-2); }
  .cell.binary { color: var(--muted); font-style: italic; }
  .cell.text { color: var(--text); }
  .cell.link:hover { text-decoration: underline; text-decoration-color: var(--muted); text-underline-offset: 3px; cursor: alias; }
  .bchip { display: inline-flex; align-items: center; height: 18px; padding: 0 7px; border-radius: var(--r-sm); background: var(--hover); color: var(--muted); font-size: var(--fs-micro); line-height: 1; font-family: var(--font-ui); vertical-align: middle; }
  .bchip.t { background: var(--accent-soft); color: var(--accent); }

  .row.new { background: var(--accent-soft); }
  .row.new .cell.pin, .row.new .gut { background: color-mix(in srgb, var(--accent) 10%, var(--surface-2)); }
  .row.deleted { background: var(--danger-soft); }
  .row.deleted .cell { text-decoration: line-through; text-decoration-color: color-mix(in srgb, var(--danger) 70%, transparent); color: var(--muted); }
  .row.deleted .cell.pin, .row.deleted .gut { background: color-mix(in srgb, var(--danger) 10%, var(--surface-2)); }
  .row.rowsel .cell { background-image: linear-gradient(var(--accent-soft), var(--accent-soft)); }

  .skel { display: flex; align-items: center; }
  .skel span { height: 8px; border-radius: 4px; background: var(--hover); display: block; }

  .loadbar { position: absolute; top: 0; left: 0; right: 0; height: 2px; z-index: 30; overflow: hidden; pointer-events: none; }
  .loadbar::after { content: ''; position: absolute; inset: 0; width: 35%; background: var(--accent); animation: slide 1.1s var(--ease) infinite; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(300%); } }
  .empty { position: absolute; left: 0; right: 0; bottom: 0; display: flex; align-items: center; justify-content: center; pointer-events: none; font-family: var(--font-ui); }
  .empty :global(*) { pointer-events: auto; }
  @media (prefers-reduced-motion: reduce) { .loadbar::after { animation: none; width: 100%; opacity: 0.5; } }
</style>
