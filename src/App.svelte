<script lang="ts">
  // STUB — replaced by the shell agent.
  import { initBackend } from './lib/api';
  let ready = $state(false);
  initBackend().then(() => (ready = true));
</script>

<main style="padding:24px">{ready ? 'Kaleidb' : 'Loading…'}</main>
