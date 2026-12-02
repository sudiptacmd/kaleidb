<script lang="ts">
  import JsonTree from '../JsonTree.svelte';
  import { parseJsonText } from '../jsonutil';

  let { value = $bindable(''), readOnly = false }: { value: string; readOnly?: boolean } = $props();
  let mode = $state<'auto' | 'raw'>('auto');

  const parsed = $derived.by(() => {
    const t = value.trim();
    if (!(t.startsWith('{') || t.startsWith('['))) return null;
    const r = parseJsonText(value);
    return r.ok && typeof r.value === 'object' ? r : null;
  });
  const showTree = $derived(parsed !== null && mode === 'auto');
</script>

<div class="se">
  <div class="bar">
    <span class="muted info">{parsed ? 'Looks like JSON' : 'Plain text'} · {value.length.toLocaleString()} chars</span>
    <span class="sp"></span>
    {#if parsed}
      <div class="seg">
        <button class:on={mode === 'auto'} onclick={() => (mode = 'auto')}>Tree</button>
        <button class:on={mode === 'raw'} onclick={() => (mode = 'raw')}>Raw</button>
      </div>
    {/if}
  </div>
  {#if showTree && parsed}
    <div class="tree panel">
      <JsonTree value={parsed.value} editable={!readOnly} onchange={(n) => (value = JSON.stringify(n))} expandDepth={2} />
    </div>
  {:else}
    <textarea class="ta mono selectable" spellcheck="false" bind:value readonly={readOnly} aria-label="String value"></textarea>
  {/if}
</div>

<style>
  .se { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .bar { display: flex; align-items: center; gap: 8px; }
  .sp { flex: 1; }
  .info { font-size: var(--fs-sm); }
  .seg { display: inline-flex; padding: 2px; border-radius: var(--r); background: var(--surface-1); border: 1px solid var(--line); }
  .seg button { height: 20px; padding: 0 8px; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--text-2); cursor: pointer; font-size: var(--fs-sm); }
  .seg button.on { background: var(--accent-soft); color: var(--accent); }
  .tree { flex: 1; min-height: 0; overflow: hidden; display: flex; flex-direction: column; }
  .ta { flex: 1; min-height: 160px; resize: none; background: var(--surface-1); border: 1px solid var(--line-strong); border-radius: var(--r); padding: 10px; color: var(--text); outline: none; line-height: 1.5; }
  .ta:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
</style>
