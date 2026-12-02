<script lang="ts">
  let { values, width = 80, height = 24, color = 'var(--accent)', area = true }: {
    values: number[]; width?: number; height?: number; color?: string; area?: boolean;
  } = $props();

  const geom = $derived.by(() => {
    const v = values.filter((n) => Number.isFinite(n));
    if (v.length < 2) return null;
    let lo = Math.min(...v), hi = Math.max(...v);
    if (lo === hi) { lo -= 1; hi += 1; }
    const pad = 2;
    const pts = v.map((n, i) => [pad + (i / (v.length - 1)) * (width - pad * 2), pad + (1 - (n - lo) / (hi - lo)) * (height - pad * 2)]);
    const line = pts.map((p, i) => `${i ? 'L' : 'M'}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join('');
    const last = pts[pts.length - 1];
    return { line, fill: `${line}L${last[0].toFixed(1)} ${height}L${pts[0][0].toFixed(1)} ${height}Z`, last };
  });
</script>

<svg {width} {height} viewBox="0 0 {width} {height}" role="img" aria-label="Trend" style="display:block;overflow:visible">
  {#if geom}
    {#if area}<path d={geom.fill} fill={color} opacity="0.12" />{/if}
    <path d={geom.line} fill="none" stroke={color} stroke-width="1.5" stroke-linejoin="round" stroke-linecap="round" />
    <circle cx={geom.last[0]} cy={geom.last[1]} r="2" fill={color} />
  {:else}
    <line x1="2" x2={width - 2} y1={height / 2} y2={height / 2} stroke="var(--line-strong)" stroke-width="1" />
  {/if}
</svg>
