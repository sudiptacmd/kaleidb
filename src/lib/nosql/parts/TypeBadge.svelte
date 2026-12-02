<script lang="ts">
  let { type }: { type: string } = $props();
  const color: Record<string, string> = {
    string: 'var(--syn-str)', hash: 'var(--syn-fn)', list: 'var(--info)', set: 'var(--syn-kw)',
    zset: 'var(--warning)', stream: 'var(--accent)', json: 'var(--syn-num)',
  };
</script>

<span class="tb" style:--c={color[type] ?? 'var(--muted)'}>{type}</span>

<style>
  .tb { display: inline-flex; align-items: center; height: 18px; padding: 0 6px; border-radius: var(--r-sm); font-size: var(--fs-micro); font-weight: 500; color: var(--c); background: color-mix(in srgb, var(--c) 14%, transparent); font-family: var(--font-mono); }
</style>
