<script lang="ts">
  import type { Snippet } from 'svelte';

  /** Two panes with a draggable divider. `size` is the pixel size of the first pane; persisted under `storageKey`. */
  let {
    size = $bindable(240), min = 160, max = 520, direction = 'horizontal', storageKey, first, second, collapsed = false, label = 'Resize',
  }: {
    size?: number; min?: number; max?: number; direction?: 'horizontal' | 'vertical'; storageKey?: string;
    first: Snippet; second: Snippet; collapsed?: boolean; label?: string;
  } = $props();

  let dragging = $state(false);
  let root = $state<HTMLDivElement>();

  const clamp = (n: number) => Math.round(Math.max(min, Math.min(max, n)));

  // svelte-ignore state_referenced_locally
  try {
    if (storageKey) {
      const raw = localStorage.getItem('kaleidb.split.' + storageKey);
      if (raw && !Number.isNaN(+raw)) size = clamp(+raw);
    }
  } catch {}

  function persist() {
    try { if (storageKey) localStorage.setItem('kaleidb.split.' + storageKey, String(size)); } catch {}
  }

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    const start = direction === 'horizontal' ? e.clientX : e.clientY;
    const startSize = size;
    const move = (ev: PointerEvent) => {
      const cur = direction === 'horizontal' ? ev.clientX : ev.clientY;
      size = clamp(startSize + cur - start);
    };
    const up = () => {
      dragging = false;
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      persist();
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  }
  function key(e: KeyboardEvent) {
    const h = direction === 'horizontal';
    const step = e.shiftKey ? 32 : 8;
    if (e.key === (h ? 'ArrowLeft' : 'ArrowUp')) size = clamp(size - step);
    else if (e.key === (h ? 'ArrowRight' : 'ArrowDown')) size = clamp(size + step);
    else if (e.key === 'Home') size = min;
    else if (e.key === 'End') size = max;
    else return;
    e.preventDefault();
    persist();
  }
</script>

<div bind:this={root} class="split {direction}" class:dragging>
  {#if !collapsed}
    <div class="pane first" style:flex="0 0 {size}px">{@render first()}</div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="bar" role="separator" tabindex="0" aria-label={label} aria-orientation={direction === 'horizontal' ? 'vertical' : 'horizontal'}
      aria-valuenow={size} aria-valuemin={min} aria-valuemax={max}
      onpointerdown={down} onkeydown={key} ondblclick={() => { size = clamp(240); persist(); }}
    ></div>
  {/if}
  <div class="pane second">{@render second()}</div>
</div>

<style>
  .split { display: flex; min-width: 0; min-height: 0; flex: 1; height: 100%; }
  .split.vertical { flex-direction: column; }
  .pane { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .second { flex: 1; }
  .bar { position: relative; flex: none; background: var(--line); z-index: 5; outline-offset: -1px; }
  .horizontal > .bar { width: 1px; cursor: col-resize; }
  .vertical > .bar { height: 1px; cursor: row-resize; }
  .bar::after { content: ''; position: absolute; inset: 0; transition: background var(--dur-fast) var(--ease); }
  .horizontal > .bar::after { left: -3px; right: -3px; }
  .vertical > .bar::after { top: -3px; bottom: -3px; }
  .bar:hover::after, .dragging > .bar::after { background: var(--accent); opacity: 0.55; }
  .horizontal > .bar:hover::after, .horizontal.dragging > .bar::after { left: -1px; right: -1px; }
  .dragging { user-select: none; }
  .horizontal.dragging { cursor: col-resize; }
</style>
