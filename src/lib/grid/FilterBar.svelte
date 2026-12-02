<script lang="ts">
  import { Plus, X, Search, Code, ListFilter } from 'lucide-svelte';
  import type { FilterOp, Value } from '../api';
  import { kindOfType, parseInput, plainText } from './format';
  import { portal } from './portal';
  import type { FilterItem, GridColumn } from './types';

  let { columns, filters, where, mode, onChange }: {
    columns: GridColumn[];
    filters: FilterItem[];
    where: string;
    mode: 'chips' | 'sql';
    onChange: (next: { filters: FilterItem[]; where: string; mode: 'chips' | 'sql' }) => void;
  } = $props();

  const OP_LABEL: Record<string, string> = {
    eq: 'is', neq: 'is not', gt: '>', gte: '≥', lt: '<', lte: '≤', contains: 'contains', starts_with: 'starts with',
    ends_with: 'ends with', is_null: 'is NULL', not_null: 'is not NULL', in: 'is one of',
  };
  const NO_VALUE = new Set<FilterOp>(['is_null', 'not_null']);

  function opsFor(col: GridColumn | undefined): { op: FilterOp; label: string; bool?: boolean }[] {
    const k = col ? kindOfType(col.dataType) : 'text';
    if (k === 'bool') return [
      { op: 'eq', label: 'is true', bool: true }, { op: 'neq', label: 'is false', bool: true },
      { op: 'is_null', label: 'is NULL' }, { op: 'not_null', label: 'is not NULL' },
    ];
    const cmp: FilterOp[] = ['eq', 'neq', 'gt', 'gte', 'lt', 'lte'];
    const txt: FilterOp[] = ['contains', 'starts_with', 'ends_with', 'eq', 'neq'];
    const base = k === 'number' || k === 'date' ? cmp : k === 'text' || k === 'uuid' ? txt : ['eq', 'neq', 'contains'] as FilterOp[];
    return [...base, 'in' as FilterOp, 'is_null' as FilterOp, 'not_null' as FilterOp].map((op) => ({ op, label: OP_LABEL[op] }));
  }

  type Pop = { x: number; y: number; id: string | null; step: 'col' | 'op' | 'val'; column: string; op: FilterOp; text: string; q: string; err: string };
  let pop = $state<Pop | null>(null);
  let addBtn = $state<HTMLButtonElement>();
  let sqlInput = $state<HTMLInputElement>();

  export function focusFilter() {
    if (mode === 'sql') sqlInput?.focus();
    else openAdd(addBtn!);
  }

  function place(el: HTMLElement) {
    const r = el.getBoundingClientRect();
    return { x: Math.min(r.left, innerWidth - 300), y: r.bottom + 4 };
  }
  function openAdd(el: HTMLElement) {
    pop = { ...place(el), id: null, step: 'col', column: '', op: 'eq', text: '', q: '', err: '' };
  }
  function openEdit(f: FilterItem, el: HTMLElement) {
    pop = { ...place(el), id: f.id, step: 'val', column: f.column, op: f.op, text: Array.isArray(f.value) ? f.value.map((v) => plainText(v)).join(', ') : f.value === undefined || f.value === null ? '' : plainText(f.value), q: '', err: '' };
  }

  const popCol = $derived(columns.find((c) => c.name === pop?.column));
  const popOps = $derived(opsFor(popCol));
  const shown = $derived(columns.filter((c) => !pop?.q || c.name.toLowerCase().includes(pop.q.toLowerCase())));

  function coerce(text: string, col: GridColumn | undefined): { ok: true; v: Value } | { ok: false; error: string } {
    const k = col ? kindOfType(col.dataType) : 'text';
    if (k === 'number') { const r = parseInput(text, 'number', false, col?.dataType); return r.ok ? { ok: true, v: r.value } : { ok: false, error: 'Enter a number' }; }
    return { ok: true, v: text };
  }

  function commit(column: string, op: FilterOp, text: string, boolVal?: boolean) {
    const col = columns.find((c) => c.name === column);
    let value: Value | undefined;
    if (NO_VALUE.has(op)) value = undefined;
    else if (boolVal !== undefined) value = op === 'neq' ? false : true;
    else if (op === 'in') {
      const parts = text.split(',').map((s) => s.trim()).filter((s) => s !== '');
      if (!parts.length) { pop!.err = 'Enter at least one value, separated by commas'; return; }
      const out: Value[] = [];
      for (const p of parts) { const r = coerce(p, col); if (!r.ok) { pop!.err = r.error; return; } out.push(r.v); }
      value = out;
    } else {
      const r = coerce(text, col);
      if (!r.ok) { pop!.err = r.error; return; }
      value = r.v;
    }
    let item: FilterItem;
    if (boolVal !== undefined) item = { id: pop?.id ?? crypto.randomUUID(), column, op: 'eq', value: op === 'neq' ? false : true };
    else item = { id: pop?.id ?? crypto.randomUUID(), column, op, ...(value === undefined ? {} : { value }) };
    const next = pop?.id ? filters.map((f) => (f.id === pop!.id ? item : f)) : [...filters, item];
    pop = null;
    onChange({ filters: next, where, mode });
  }

  function chooseOp(o: { op: FilterOp; label: string; bool?: boolean }) {
    if (!pop) return;
    pop.op = o.op;
    if (NO_VALUE.has(o.op) || o.bool) commit(pop.column, o.op, '', o.bool ? true : undefined);
    else pop.step = 'val';
  }

  function chipText(f: FilterItem): string {
    const col = columns.find((c) => c.name === f.column);
    if (col && kindOfType(col.dataType) === 'bool' && (f.op === 'eq' || f.op === 'neq')) return f.value === false ? 'is false' : 'is true';
    return OP_LABEL[f.op] ?? f.op;
  }
  function chipVal(f: FilterItem): string {
    if (NO_VALUE.has(f.op)) return '';
    const col = columns.find((c) => c.name === f.column);
    if (col && kindOfType(col.dataType) === 'bool' && (f.op === 'eq' || f.op === 'neq')) return '';
    if (Array.isArray(f.value)) return f.value.map((v) => plainText(v)).join(', ');
    return f.value === null || f.value === undefined ? 'NULL' : plainText(f.value);
  }

  const focusIt = (n: HTMLElement) => { n.focus(); };
  function popKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.stopPropagation(); pop = null; addBtn?.focus(); }
  }
</script>

<svelte:window onpointerdown={(e) => { if (pop && !(e.target as HTMLElement).closest('.fpop') && !(e.target as HTMLElement).closest('.chipf, .addf')) pop = null; }} />

<div class="fb">
  <div class="seg" role="group" aria-label="Filter mode">
    <button type="button" class:on={mode === 'chips'} aria-pressed={mode === 'chips'} title="Point-and-click filters" onclick={() => onChange({ filters, where, mode: 'chips' })}><ListFilter size={13} /> Filters</button>
    <button type="button" class:on={mode === 'sql'} aria-pressed={mode === 'sql'} title="Write a WHERE clause" onclick={() => onChange({ filters, where, mode: 'sql' })}><Code size={13} /> WHERE</button>
  </div>

  {#if mode === 'chips'}
    <div class="chips">
      {#each filters as f (f.id)}
        <span class="chipf">
          <button type="button" class="cb" aria-label="Edit filter on {f.column}" onclick={(e) => openEdit(f, e.currentTarget.parentElement!)}>
            <span class="cc">{f.column}</span><span class="co">{chipText(f)}</span>{#if chipVal(f)}<span class="cv mono">{chipVal(f)}</span>{/if}
          </button>
          <button type="button" class="cx" aria-label="Remove filter on {f.column}" onclick={() => onChange({ filters: filters.filter((x) => x.id !== f.id), where, mode })}><X size={12} /></button>
        </span>
      {/each}
      <button bind:this={addBtn} type="button" class="addf" onclick={(e) => openAdd(e.currentTarget)}><Plus size={13} /> Filter</button>
      {#if filters.length > 1}<button type="button" class="clr" onclick={() => onChange({ filters: [], where, mode })}>Clear all</button>{/if}
    </div>
  {:else}
    <div class="sqlw">
      <span class="kw mono">WHERE</span>
      <input
        bind:this={sqlInput} class="input mono selectable" spellcheck="false" autocomplete="off" placeholder="status = 'active' AND created_at > '2024-01-01'"
        value={where} aria-label="WHERE clause"
        onkeydown={(e) => { if (e.key === 'Enter') onChange({ filters, where: e.currentTarget.value.trim(), mode }); e.stopPropagation(); }}
        onblur={(e) => { if (e.currentTarget.value.trim() !== where) onChange({ filters, where: e.currentTarget.value.trim(), mode }); }}
      />
      {#if where}<button type="button" class="btn btn-icon" aria-label="Clear WHERE" onclick={() => onChange({ filters, where: '', mode })}><X size={14} /></button>{/if}
    </div>
  {/if}
</div>

{#if pop}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fpop popover" use:portal style:left="{pop.x}px" style:top="{pop.y}px" onkeydown={popKey}>
    {#if pop.step === 'col'}
      <div class="ph"><Search size={13} /><input use:focusIt class="pin" placeholder="Filter by column…" bind:value={pop.q} aria-label="Search columns" onkeydown={(e) => { if (e.key === 'Enter' && shown[0]) { pop!.column = shown[0].name; pop!.step = 'op'; } }} /></div>
      <div class="pl" role="listbox" aria-label="Columns">
        {#each shown as c}
          <button type="button" role="option" aria-selected="false" class="po" onclick={() => { pop!.column = c.name; pop!.step = 'op'; }}>
            <span>{c.name}</span><span class="pt">{c.dataType}</span>
          </button>
        {:else}<div class="pe">No matching column</div>{/each}
      </div>
    {:else if pop.step === 'op'}
      <div class="ph strong"><button type="button" class="back" onclick={() => (pop!.step = 'col')} aria-label="Back to columns">‹</button>{pop.column}</div>
      <div class="pl" role="listbox" aria-label="Operators">
        {#each popOps as o}<button type="button" role="option" aria-selected="false" class="po" onclick={() => chooseOp(o)}>{o.label}</button>{/each}
      </div>
    {:else}
      <div class="ph strong">{#if !pop.id}<button type="button" class="back" onclick={() => (pop!.step = 'op')} aria-label="Back to operators">‹</button>{/if}{pop.column}
        <select class="opsel" aria-label="Operator" value={pop.op} onchange={(e) => { const o = e.currentTarget.value as FilterOp; if (NO_VALUE.has(o)) commit(pop!.column, o, ''); else pop!.op = o; }}>
          {#each popOps.filter((o) => !o.bool) as o}<option value={o.op}>{o.label}</option>{/each}
        </select>
      </div>
      <div class="pv">
        <input use:focusIt class="input mono selectable" bind:value={pop.text} placeholder={pop.op === 'in' ? 'a, b, c' : 'Value'} aria-label="Filter value" oninput={() => (pop!.err = '')} onkeydown={(e) => { if (e.key === 'Enter') commit(pop!.column, pop!.op, pop!.text); }} />
        <button type="button" class="btn btn-primary" onclick={() => commit(pop!.column, pop!.op, pop!.text)}>Apply</button>
      </div>
      {#if pop.err}<div class="pe err" role="alert">{pop.err}</div>{/if}
    {/if}
  </div>
{/if}

<style>
  .fb { display: flex; align-items: center; gap: 8px; min-width: 0; flex: 1; }
  .seg { display: inline-flex; background: var(--hover); border-radius: var(--r); padding: 2px; flex: none; }
  .seg button { display: inline-flex; align-items: center; gap: 4px; border: 0; background: transparent; color: var(--muted); height: 22px; padding: 0 8px; border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--surface-3); color: var(--text); box-shadow: 0 0 0 1px var(--line-strong); }
  .chips { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; min-width: 0; }
  .chipf { display: inline-flex; align-items: center; height: 24px; border-radius: var(--r-sm); background: var(--accent-soft); color: var(--text); font-size: var(--fs-sm); overflow: hidden; max-width: 380px; }
  .cb { display: inline-flex; align-items: center; gap: 5px; height: 100%; padding: 0 4px 0 8px; border: 0; background: transparent; cursor: pointer; color: inherit; min-width: 0; }
  .cb:hover { background: var(--accent-soft); }
  .cc { font-weight: 500; }
  .co { color: var(--muted); }
  .cv { color: var(--accent); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-sm); }
  .cx { width: 22px; height: 100%; border: 0; background: transparent; color: var(--muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .cx:hover { color: var(--danger); }
  .addf { display: inline-flex; align-items: center; gap: 4px; height: 24px; padding: 0 8px; border: 1px dashed var(--line-strong); border-radius: var(--r-sm); background: transparent; color: var(--text-2); cursor: pointer; font-size: var(--fs-sm); }
  .addf:hover { border-color: var(--accent); color: var(--accent); }
  .clr { border: 0; background: transparent; color: var(--muted); cursor: pointer; font-size: var(--fs-sm); }
  .clr:hover { color: var(--text); text-decoration: underline; }
  .sqlw { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; }
  .sqlw .input { flex: 1; height: 24px; }
  .kw { color: var(--syn-kw); }
  .fpop { position: fixed; z-index: 1000; width: 280px; padding: 4px; }
  .ph { display: flex; align-items: center; gap: 6px; padding: 4px 8px; color: var(--muted); }
  .ph.strong { color: var(--text); font-weight: 500; font-size: var(--fs-sm); }
  .pin { flex: 1; border: 0; background: transparent; outline: none; color: var(--text); height: 24px; user-select: text; }
  .back { border: 0; background: transparent; color: var(--muted); cursor: pointer; font-size: 16px; line-height: 1; padding: 0 4px; }
  .pl { max-height: 260px; overflow: auto; }
  .po { display: flex; justify-content: space-between; width: 100%; height: 28px; align-items: center; padding: 0 8px; border: 0; background: transparent; color: var(--text); border-radius: var(--r-sm); cursor: pointer; text-align: left; }
  .po:hover, .po:focus-visible { background: var(--hover); }
  .pt { color: var(--faint); font-size: var(--fs-micro); }
  .pe { padding: 8px; color: var(--muted); font-size: var(--fs-sm); }
  .pe.err { color: var(--danger); }
  .pv { display: flex; gap: 6px; padding: 4px; }
  .pv .input { flex: 1; }
  .opsel { margin-left: auto; background: var(--hover); border: 0; color: var(--text-2); border-radius: var(--r-sm); height: 22px; font-size: var(--fs-sm); }
</style>
