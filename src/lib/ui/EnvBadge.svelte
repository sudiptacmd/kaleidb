<script lang="ts">
  import type { EnvTag } from '../api';
  /** `riskyOnly` hides local and dev, for dense lists where only prod / staging deserve a badge. */
  let { env, riskyOnly = false }: { env: EnvTag; riskyOnly?: boolean } = $props();
</script>

{#if !riskyOnly || env === 'prod' || env === 'staging'}
  <span class="badge badge-{env}" title={env === 'prod' ? 'Production' : undefined}>{env}</span>
{/if}
