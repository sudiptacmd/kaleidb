<script lang="ts">
  let { rows = 5, height = 14, gap = 10 }: { rows?: number; height?: number; gap?: number } = $props();
  const widths = [92, 68, 80, 54, 74, 60, 86];
</script>

<div class="sk" style:gap="{gap}px" aria-hidden="true">
  {#each Array(rows) as _, i}
    <div class="bar" style:height="{height}px" style:width="{widths[i % widths.length]}%"></div>
  {/each}
</div>

<style>
  .sk { display: flex; flex-direction: column; padding: 16px; }
  .bar { border-radius: var(--r-sm); background: linear-gradient(90deg, var(--hover), var(--line), var(--hover)); background-size: 200% 100%; animation: sh 1.4s linear infinite; }
  @keyframes sh { from { background-position: 100% 0; } to { background-position: -100% 0; } }
  @media (prefers-reduced-motion: reduce) { .bar { animation: none; } }
</style>
