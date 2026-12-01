<script lang="ts">
  // STUB — to be implemented. Owner: see ARCHITECTURE.md
  import type { QueryResult } from '../api';
  let { result, x = $bindable(), y = $bindable(), kind = $bindable('bar') }: { result: QueryResult; x?: string; y?: string[]; kind?: 'bar' | 'line' | 'area' | 'pie' | 'scatter' | 'metric' } = $props();
</script>

<div style="padding:24px;color:var(--muted)">Chart is not built yet.</div>
