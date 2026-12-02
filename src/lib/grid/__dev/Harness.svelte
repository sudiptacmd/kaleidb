<script lang="ts">
  // Dev-only perf harness. Not imported anywhere. Mount temporarily to test:
  //   import Harness from './lib/grid/__dev/Harness.svelte'
  import type { QueryResult, Value } from '../../api';
  import ResultGrid from '../ResultGrid.svelte';

  let n = $state(100_000);
  function make(count: number): QueryResult {
    const rows: Value[][] = new Array(count);
    for (let i = 0; i < count; i++) {
      rows[i] = [i + 1, `user_${i}@example.com`, i % 7 === 0 ? null : `Name ${i}`, i % 2 === 0, new Date(1.7e12 + i * 6e4).toISOString(), { a: i, b: [1, 2, 3] }, (i * 1.37).toFixed(2), 'https://example.com/' + i];
    }
    return {
      columns: ['id', 'email', 'name', 'active', 'created_at', 'meta', 'score', 'url'].map((name, i) => ({ name, dataType: ['bigint', 'text', 'text', 'boolean', 'timestamptz', 'jsonb', 'numeric', 'text'][i] })),
      rows, durationMs: 12, truncated: false,
    };
  }
  const result = $derived(make(n));
  /** Counts DOM nodes in the grid so you can confirm it stays small while scrolling. */
  let nodes = $state(0);
  function count() { nodes = document.querySelectorAll('.layer *').length; }
</script>

<div style="height:100vh;display:flex;flex-direction:column">
  <div style="padding:8px;display:flex;gap:8px;align-items:center">
    <label>Rows <input class="input" type="number" bind:value={n} step="50000" /></label>
    <button class="btn" onclick={count}>Count DOM nodes</button><span>{nodes}</span>
  </div>
  <div style="flex:1;min-height:0"><ResultGrid {result} /></div>
</div>
