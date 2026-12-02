<script lang="ts">
  let { vector, bins = 96 }: { vector: number[]; bins?: number } = $props();
  const data = $derived.by(() => {
    const n = vector.length, b = Math.min(bins, n);
    const out: number[] = [];
    for (let i = 0; i < b; i++) {
      const a = Math.floor((i * n) / b), z = Math.floor(((i + 1) * n) / b);
      let s = 0; for (let j = a; j < z; j++) s += vector[j];
      out.push(s / Math.max(1, z - a));
    }
    const m = Math.max(1e-9, ...out.map(Math.abs));
    return out.map((v) => v / m);
  });
  const min = $derived(Math.min(...vector)), max = $derived(Math.max(...vector));
</script>

<figure class="vs">
  <svg viewBox="0 0 {data.length} 32" preserveAspectRatio="none" role="img" aria-label={`Vector of ${vector.length} values, from ${min.toFixed(3)} to ${max.toFixed(3)}`}>
    <line x1="0" x2={data.length} y1="16" y2="16" class="axis" vector-effect="non-scaling-stroke" />
    {#each data as v, i}
      <rect x={i + 0.1} width="0.8" y={v >= 0 ? 16 - v * 15 : 16} height={Math.max(0.3, Math.abs(v) * 15)} class={v >= 0 ? 'pos' : 'neg'} />
    {/each}
  </svg>
  <figcaption class="mono">{vector.length} dims · min {min.toFixed(3)} · max {max.toFixed(3)}</figcaption>
</figure>

<style>
  .vs { margin: 0; }
  svg { width: 100%; height: 40px; display: block; background: var(--surface-1); border-radius: var(--r); border: 1px solid var(--line); }
  .axis { stroke: var(--line-strong); stroke-width: 1; }
  .pos { fill: var(--accent); }
  .neg { fill: var(--info); }
  figcaption { margin-top: 4px; color: var(--muted); font-size: var(--fs-micro); }
</style>
