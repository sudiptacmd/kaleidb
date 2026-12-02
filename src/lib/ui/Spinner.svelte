<script lang="ts">
  let { size = 14, label = 'Loading' }: { size?: number; label?: string } = $props();
</script>

<svg class="spin" width={size} height={size} viewBox="0 0 16 16" fill="none" role="status" aria-label={label}>
  <circle cx="8" cy="8" r="6" stroke="var(--line-strong)" stroke-width="2" />
  <path d="M8 2a6 6 0 0 1 6 6" stroke="var(--accent)" stroke-width="2" stroke-linecap="round" />
</svg>

<style>
  .spin { animation: spin 0.8s linear infinite; flex: none; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 2.4s; } }
</style>
