<script lang="ts">
  import { onMount } from 'svelte';
  import type { Value } from '../api';
  import { toast, formatShortcut } from '../state/commands.svelte';
  import { cellKind, editText, kindOfType, parseInput } from './format';
  import type { GridColumn } from './types';
  import { portal } from './portal';

  type Move = 'down' | 'right' | 'left' | 'none';
  let { value, column, initial, caretX, onCommit, onCancel }: {
    value: Value | undefined;
    column: GridColumn;
    /** Text typed to start the edit; it's added to the end of the existing content, never replaces it. */
    initial?: string;
    /** Viewport x of the click that started the edit: the caret goes to the nearest character there. */
    caretX?: number;
    onCommit: (v: Value, move: Move) => void;
    onCancel: () => void;
  } = $props();

  const tk = kindOfType(column.dataType);
  const ck = cellKind(value, tk);
  const ek: ReturnType<typeof kindOfType> = ck === 'json' ? 'json' : ck === 'number' && tk !== 'number' ? 'number' : tk;
  const nullable = column.nullable !== false;
  const original = editText(value);
  const popover = ek === 'json' || original.length > 70 || original.includes('\n') || (initial ?? '').includes('\n');

  let text = $state(initial !== undefined ? original + initial : original);
  let err = $state('');
  let host = $state<HTMLElement>();
  let popEl = $state<HTMLElement>();
  let field = $state<HTMLInputElement | HTMLTextAreaElement>();
  let box = $state({ x: 0, y: 0, w: 0, h: 0 });
  let done = false;

  onMount(() => {
    const r = host?.parentElement?.getBoundingClientRect();
    if (r) {
      const w = Math.max(340, r.width);
      box = { x: Math.max(8, Math.min(r.left, innerWidth - w - 8)), y: Math.min(r.bottom + 2, innerHeight - 260), w, h: r.height };
    }
    if (!field) return;
    field.focus();
    if (caretX !== undefined && field instanceof HTMLInputElement) {
      const i = indexAtX(field, caretX);
      field.setSelectionRange(i, i);
    } else {
      // Caret at the end, never select-all: typing must add to the value, not wipe it.
      field.setSelectionRange(text.length, text.length);
    }
  });

  let measureCtx: CanvasRenderingContext2D | null = null;
  /** Index of the character boundary closest to viewport x inside a single-line input. */
  function indexAtX(el: HTMLInputElement, clientX: number): number {
    const s = el.value;
    if (!s) return 0;
    const cs = getComputedStyle(el);
    measureCtx ??= document.createElement('canvas').getContext('2d');
    if (!measureCtx) return s.length;
    measureCtx.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
    const rect = el.getBoundingClientRect();
    const padL = parseFloat(cs.paddingLeft) || 0, padR = parseFloat(cs.paddingRight) || 0;
    const right = cs.textAlign === 'right' || cs.textAlign === 'end';
    const start = right ? rect.right - padR - measureCtx.measureText(s).width : rect.left + padL;
    const x = clientX - start + el.scrollLeft;
    let best = 0, bestD = Infinity;
    for (let i = 0; i <= s.length; i++) {
      const w = measureCtx.measureText(s.slice(0, i)).width;
      const d = Math.abs(w - x);
      if (d < bestD) { bestD = d; best = i; } else if (w > x) break;
    }
    return best;
  }

  function commit(move: Move) {
    if (done) return;
    const res = parseInput(text, ek, nullable, column.dataType);
    if (!res.ok) { err = res.error; return false; }
    done = true;
    onCommit(res.value, move);
  }
  function setNull() {
    if (done) return;
    done = true;
    onCommit(null, 'none');
  }
  function cancel() {
    if (done) return;
    done = true;
    onCancel();
  }
  function onblur(e: FocusEvent) {
    if (done) return;
    const next = e.relatedTarget as Node | null;
    if (popover && next && popEl?.contains(next)) return;
    if (text === original && initial === undefined) return cancel();
    if (commit('none') === false) { toast('error', `Could not save ${column.name}: ${err}`); cancel(); }
  }
  function onkey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); cancel(); return; }
    if (e.key === 'Enter' && (!popover || e.ctrlKey || e.metaKey)) { e.preventDefault(); commit(e.shiftKey ? 'none' : 'down'); return; }
    if (e.key === 'Tab') { e.preventDefault(); commit(e.shiftKey ? 'left' : 'right'); return; }
  }
</script>

<div class="host" data-editor bind:this={host}>
  {#if popover}
    <div class="pop popover" data-editor bind:this={popEl} use:portal style:left="{box.x}px" style:top="{box.y}px" style:width="{box.w}px">
      <textarea
        bind:this={field} bind:value={text} class="ta mono selectable" spellcheck="false" rows="7"
        oninput={() => (err = '')} onkeydown={onkey} {onblur}
        aria-label="Edit {column.name}"
      ></textarea>
      <div class="foot">
        <span class="err" role="alert">{err}</span>
        {#if nullable}<button type="button" class="btn btn-ghost sm" onclick={setNull}>Set NULL</button>{/if}
        <button type="button" class="btn sm" onclick={cancel}>Cancel</button>
        <button type="button" class="btn btn-primary sm" onclick={() => commit('none')}>Apply <kbd class="k">{formatShortcut('Mod+Enter').join('+')}</kbd></button>
      </div>
    </div>
    <div class="ph mono">{original.slice(0, 40)}</div>
  {:else}
    <input
      bind:this={field} bind:value={text} class="in mono selectable" class:bad={!!err} class:num={ek === 'number'}
      spellcheck="false" autocomplete="off"
      inputmode={ek === 'number' ? 'decimal' : undefined}
      placeholder={ek === 'date' ? 'YYYY-MM-DD HH:MM:SS' : ''}
      oninput={() => (err = '')} onkeydown={onkey} {onblur}
      aria-label="Edit {column.name}" aria-invalid={!!err}
    />
    {#if err}<div class="tip" role="alert">{err}</div>{/if}
  {/if}
</div>

<style>
  .host { position: absolute; inset: 0; z-index: 3; }
  .in {
    position: absolute; inset: 0; width: 100%; height: 100%; border: 0; outline: 0; padding: 0 8px;
    background: var(--surface-3); color: var(--text); box-shadow: inset 0 0 0 2px var(--accent);
    border-radius: 2px; user-select: text;
  }
  .in.num { text-align: right; font-variant-numeric: tabular-nums; }
  .in.bad { box-shadow: inset 0 0 0 2px var(--danger); }
  .tip { position: absolute; top: 100%; left: 0; margin-top: 2px; background: var(--danger); color: #fff; font-size: var(--fs-sm); padding: 2px 8px; border-radius: var(--r-sm); white-space: nowrap; z-index: 5; }
  .ph { position: absolute; inset: 0; box-shadow: inset 0 0 0 2px var(--accent); padding: 0 8px; line-height: var(--row-h); color: var(--faint); overflow: hidden; }
  .pop { position: fixed; z-index: 1001; padding: 8px; display: flex; flex-direction: column; gap: 8px; }
  .ta { width: 100%; resize: vertical; min-height: 96px; max-height: 50vh; background: var(--surface-1); border: 1px solid var(--line-strong); border-radius: var(--r); color: var(--text); padding: 8px; outline: none; user-select: text; tab-size: 2; }
  .ta:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .foot { display: flex; align-items: center; gap: 6px; }
  .err { flex: 1; color: var(--danger); font-size: var(--fs-sm); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sm { height: 24px; padding: 0 8px; font-size: var(--fs-sm); }
  .k { margin-left: 2px; color: inherit; border-color: currentColor; opacity: 0.7; height: 16px; font-size: 10px; }
</style>
